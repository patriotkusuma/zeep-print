use super::*;
use rusqlite::Connection;
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub fn save(db: &Connection, job: &PrintJob) -> Result<()> {
    db.execute(
        "INSERT INTO jobs(id,data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        [&job.id, &serde_json::to_string(job)?],
    )?;
    Ok(())
}

pub fn registry(db: &Connection, store: &Store) -> Result<()> {
    let json = serde_json::to_string(&(&store.agents, &store.printers))?;
    db.execute("INSERT OR REPLACE INTO registry VALUES(1,?1)", [json])?;
    Ok(())
}

pub fn open(dir: &Path) -> Result<(Connection, Store, u64)> {
    std::fs::create_dir_all(dir)?;
    let mut db = Connection::open(dir.join("relay.sqlite3"))?;
    db.execute_batch(
        "PRAGMA locking_mode=EXCLUSIVE; PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS registry(id INTEGER PRIMARY KEY,data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY,data TEXT NOT NULL);",
    )?;
    let tx = db.transaction()?;
    let mut store = Store::default();
    use rusqlite::OptionalExtension;
    let registry_json: Option<String> = tx
        .query_row("SELECT data FROM registry WHERE id=1", [], |r| r.get(0))
        .optional()?;
    if let Some(json) = registry_json {
        (store.agents, store.printers) = serde_json::from_str(&json)?;
        let mut query = tx.prepare("SELECT data FROM jobs ORDER BY rowid")?;
        for row in query.query_map([], |r| r.get::<_, String>(0))? {
            store.jobs.push(serde_json::from_str(&row?)?);
        }
    } else {
        let legacy = dir.join("state.json");
        if legacy.try_exists()? {
            store = serde_json::from_slice(&std::fs::read(legacy)?)?;
            for job in &store.jobs {
                tx.execute(
                    "INSERT INTO jobs VALUES(?1,?2)",
                    [&job.id, &serde_json::to_string(job)?],
                )?;
            }
        }
        registry(&tx, &store)?;
    }
    for a in store.agents.values_mut() {
        a.online = false;
    }
    for p in store.printers.values_mut() {
        p.online = false;
    }
    let mut seq = 0;
    for j in &mut store.jobs {
        if let Some(n) = j.id.strip_prefix("job-") {
            seq = seq.max(n.parse::<u64>()?);
        }
        if let Some(k) = &j.idempotency_key {
            store.idempotency.insert(k.clone(), j.id.clone());
        }
        if j.options.copies == 0 {
            j.options.copies = 1;
        }
        if j.status == "dispatched" {
            j.status = "unknown".into();
            j.message = Some("Relay restarted before ACK".into());
            save(&tx, j)?;
        }
    }
    tx.commit()?;
    Ok((db, store, seq))
}

pub fn change(db: &Connection, job: &mut PrintJob, status: &str, message: &str) -> Result<()> {
    let mut next = job.clone();
    next.status = status.into();
    next.message = Some(message.into());
    save(db, &next)?;
    *job = next;
    Ok(())
}

impl Store {
    pub(super) fn reconcile(&mut self, agent: &str, alias: &str, printers: Vec<HelloPrinter>) {
        for p in self.printers.values_mut().filter(|p| p.agent_id == agent) {
            p.online = false;
            p.is_default = false;
        }
        let mut ids = std::collections::HashSet::new();
        let mut duplicates = std::collections::HashSet::new();
        for p in &printers {
            if !ids.insert(p.id.clone()) {
                duplicates.insert(p.id.clone());
            }
        }
        let mut count = 0;
        for p in printers {
            if p.id.is_empty() || duplicates.contains(&p.id) {
                continue;
            }
            let id = format!("{alias}:{}", p.id);
            if self
                .printers
                .get(&id)
                .is_some_and(|old| old.agent_id != agent)
            {
                continue;
            }
            self.printers.insert(
                id.clone(),
                RegisteredPrinter {
                    printer_id: id,
                    agent_id: agent.into(),
                    agent_alias: alias.into(),
                    name: p.name,
                    target: p.target,
                    kind: p.kind,
                    paper_width_mm: p.paper_width_mm,
                    online: p.online,
                    group: p.group,
                    is_default: p.is_default,
                    profile: p.profile,
                },
            );
            count += 1;
        }
        self.agents.insert(
            agent.into(),
            AgentInfo {
                agent_id: agent.into(),
                alias: alias.into(),
                online: true,
                printer_count: count,
            },
        );
    }

    pub fn tick(&mut self, db: &Connection, now: u64) -> Result<()> {
        for job in &mut self.jobs {
            if job.status == "dispatched" && now.saturating_sub(job.sent_at) >= 60 {
                change(
                    db,
                    job,
                    "unknown",
                    "ACK timeout. Check printer before reprinting.",
                )?;
            }
            if job.status != "queued" {
                continue;
            }
            if job.is_expired(now) {
                change(db, job, "expired", "Queue TTL exceeded")?;
                continue;
            }
            if now < job.retry_at {
                continue;
            }
            let Some(p) = self.printers.get(&job.printer_id) else {
                continue;
            };
            let Some((_, device_id)) = p.printer_id.split_once(':') else {
                continue;
            };
            if !p.online
                || (p.target != job.target
                    && !device_id.starts_with("usbmisc-")
                    && !device_id.starts_with("tty-"))
            {
                continue;
            }
            let Some(tx) = self.agent_txs.get(&p.agent_id) else {
                continue;
            };
            job.target = p.target.clone();
            let json = serde_json::to_string(&RelayPush {
                device_id,
                msg_type: "print_job",
                job_id: &job.id,
                target: &job.target,
                paper_width_mm: job.paper_width_mm,
                content_type: &job.content_type,
                payload: &job.payload,
                options: &job.options,
            })?;
            // Persist the uncertain boundary before handing bytes to the writer.
            job.sent_at = now;
            change(db, job, "dispatched", "Awaiting ACK")?;
            if tx.send(json).is_err() {
                // The channel returned the unsent message. Socket errors are ambiguous.
                job.retry_at = now + (1u64 << job.retries.min(6)).min(60);
                job.retries = job.retries.saturating_add(1);
                change(db, job, "queued", "Writer unavailable. Retry scheduled.")?;
            }
        }
        Ok(())
    }
}
