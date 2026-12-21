use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse},
    routing::get,
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, RwLock};

const DASHBOARD_HTML: &str = include_str!("dashboard.html");
const DEFAULT_TTL_SECS: u64 = 300;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct JobOptions {
    #[serde(default = "default_copies")]
    pub copies: u8,
    #[serde(default)]
    pub cut: Option<String>,
    #[serde(default)]
    pub open_drawer: bool,
    #[serde(default)]
    pub drawer_pin: Option<u8>,
    #[serde(default)]
    pub beep: bool,
}

fn default_copies() -> u8 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegisteredPrinter {
    pub printer_id: String,
    pub agent_id: String,
    pub agent_alias: String,
    pub name: String,
    pub target: String,
    pub kind: String,
    pub paper_width_mm: u16,
    pub online: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentInfo {
    pub agent_id: String,
    pub alias: String,
    pub online: bool,
    pub printer_count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PrintJob {
    pub id: String,
    pub idempotency_key: Option<String>,
    pub printer_id: String,
    pub target: String,
    pub paper_width_mm: u16,
    pub content_type: String,
    pub payload: serde_json::Value,
    #[serde(default)]
    pub options: JobOptions,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default = "default_ttl")]
    pub ttl_seconds: u64,
    pub status: String,
    pub message: Option<String>,
}

fn default_ttl() -> u64 {
    DEFAULT_TTL_SECS
}

impl PrintJob {
    pub fn is_expired(&self, now: u64) -> bool {
        self.ttl_seconds > 0 && self.created_at > 0 && now.saturating_sub(self.created_at) > self.ttl_seconds
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateJobRequest {
    pub printer_id: String,
    #[serde(default)]
    pub idempotency_key: Option<String>,
    #[serde(default = "default_content_type")]
    pub content_type: String,
    pub payload: serde_json::Value,
    #[serde(default)]
    pub options: JobOptions,
    #[serde(default = "default_ttl")]
    pub ttl_seconds: u64,
}

fn default_content_type() -> String {
    "test_receipt".into()
}

#[derive(Debug, Deserialize)]
struct WsQuery {
    #[serde(default)]
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum AgentMessage {
    #[serde(rename = "hello")]
    Hello {
        agent_id: String,
        alias: String,
        printers: Vec<HelloPrinter>,
    },
    #[serde(rename = "job_ack")]
    JobAck {
        job_id: String,
        ok: bool,
        message: String,
    },
}

#[derive(Debug, Deserialize)]
struct HelloPrinter {
    id: String,
    name: String,
    target: String,
    kind: String,
    paper_width_mm: u16,
}

#[derive(Debug, Serialize)]
struct RelayPush<'a> {
    #[serde(rename = "type")]
    msg_type: &'a str,
    job_id: &'a str,
    target: &'a str,
    paper_width_mm: u16,
    content_type: &'a str,
    payload: &'a serde_json::Value,
    options: &'a JobOptions,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Store {
    agents: HashMap<String, AgentInfo>,
    #[serde(skip)]
    agent_txs: HashMap<String, mpsc::UnboundedSender<String>>,
    printers: HashMap<String, RegisteredPrinter>,
    jobs: Vec<PrintJob>,
    idempotency: HashMap<String, String>,
}

impl Store {
    /// Collect and dispatch any queued jobs belonging to `agent_id`, expiring stale ones past TTL.
    fn flush_queued_for_agent(&mut self, agent_id: &str, now: u64) -> (usize, usize) {
        let Some(tx) = self.agent_txs.get(agent_id).cloned() else {
            return (0, 0);
        };
        let mut dispatched = 0usize;
        let mut expired = 0usize;

        for job in &mut self.jobs {
            if job.status != "queued" {
                continue;
            }
            let belongs = self
                .printers
                .get(&job.printer_id)
                .map(|p| p.agent_id == agent_id)
                .unwrap_or(false);
            if !belongs {
                continue;
            }
            if job.is_expired(now) {
                job.status = "expired".into();
                job.message = Some("Expired before agent reconnected".into());
                expired += 1;
                continue;
            }
            let push = RelayPush {
                msg_type: "print_job",
                job_id: &job.id,
                target: &job.target,
                paper_width_mm: job.paper_width_mm,
                content_type: &job.content_type,
                payload: &job.payload,
                options: &job.options,
            };
            if let Ok(json) = serde_json::to_string(&push) {
                if tx.send(json).is_ok() {
                    job.status = "dispatched".into();
                    job.message = Some("Flushed to reconnected agent".into());
                    dispatched += 1;
                }
            }
        }
        (dispatched, expired)
    }
}

struct AppState {
    store: RwLock<Store>,
    seq: AtomicU64,
    api_key: Option<String>,
    state_file: std::path::PathBuf,
}

impl AppState {
    fn next_job_id(&self) -> String {
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        format!("job-{n:05}")
    }

    fn is_authorized(&self, headers: &HeaderMap, query_token: Option<&str>) -> bool {
        let Some(expected) = &self.api_key else {
            return true;
        };
        if let Some(val) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
            return val == expected;
        }
        if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
            if let Some(token) = auth.strip_prefix("Bearer ") {
                return token.trim() == expected;
            }
        }
        if let Some(tok) = query_token {
            return tok == expected;
        }
        false
    }

    async fn persist(&self) {
        let snapshot = {
            let store = self.store.read().await;
            serde_json::to_string_pretty(&*store).ok()
        };
        if let Some(json) = snapshot {
            if let Some(parent) = self.state_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = self.state_file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.state_file);
            }
        }
    }
}

fn load_store(path: &std::path::Path) -> (Store, u64) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (Store::default(), 0);
    };
    let mut store: Store = serde_json::from_str(&raw).unwrap_or_default();
    for a in store.agents.values_mut() {
        a.online = false;
    }
    for p in store.printers.values_mut() {
        p.online = false;
    }
    let last_seq = store
        .jobs
        .iter()
        .filter_map(|j| j.id.strip_prefix("job-")?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    (store, last_seq)
}

fn unauthorized() -> axum::response::Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "unauthorized" })),
    )
        .into_response()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(9090);

    let data_dir = std::env::var("ZEEP_DATA_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "./data".into());
    let state_file = std::path::PathBuf::from(&data_dir).join("state.json");
    let (loaded_store, last_seq) = load_store(&state_file);

    let api_key = std::env::var("ZEEP_API_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let auth_label = if api_key.is_some() {
        "ENABLED (ZEEP_API_KEY)"
    } else {
        "OPEN (set ZEEP_API_KEY for auth)"
    };

    let state = Arc::new(AppState {
        store: RwLock::new(loaded_store),
        seq: AtomicU64::new(last_seq),
        api_key,
        state_file: state_file.clone(),
    });

    let app = Router::new()
        .route("/", get(dashboard))
        .route("/health", get(health))
        .route("/v1/agents", get(list_agents))
        .route("/v1/printers", get(list_printers))
        .route("/v1/print-jobs", get(list_jobs).post(create_job))
        .route("/v1/print-jobs/:id", get(get_job))
        .route("/v1/ws", get(ws_handler))
        // PrintNode-compatible aliases
        .route("/whoami", get(pn_whoami))
        .route("/computers", get(list_agents))
        .route("/printers", get(list_printers))
        .route("/printjobs", get(list_jobs).post(create_job))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("==============================================");
    println!(" zeep-relay — Remote Print Relay Hub (v0.1)");
    println!(" Dashboard : http://127.0.0.1:{port}");
    println!(" WebSocket : ws://127.0.0.1:{port}/v1/ws");
    println!(" State File: {}", state_file.display());
    println!(" API Auth  : {auth_label}");
    println!("==============================================");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind zeep-relay port");
    axum::serve(listener, app).await.expect("server error");
}

async fn dashboard() -> Html<&'static str> {
    Html(DASHBOARD_HTML)
}

async fn health(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let store = state.store.read().await;
    let online = store.agents.values().filter(|a| a.online).count();
    Json(serde_json::json!({
        "status": "ok",
        "auth_enabled": state.api_key.is_some(),
        "agents_online": online,
        "printers": store.printers.len(),
        "jobs": store.jobs.len()
    }))
}

async fn pn_whoami(headers: HeaderMap, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    Json(serde_json::json!({
        "service": "zeep-relay",
        "version": env!("CARGO_PKG_VERSION"),
        "printnode_compat": true
    }))
    .into_response()
}

async fn list_agents(headers: HeaderMap, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    let store = state.store.read().await;
    let agents: Vec<_> = store.agents.values().cloned().collect();
    Json(serde_json::json!({ "agents": agents })).into_response()
}

async fn list_printers(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    let store = state.store.read().await;
    let mut printers: Vec<_> = store.printers.values().cloned().collect();
    printers.sort_by(|a, b| a.printer_id.cmp(&b.printer_id));
    Json(serde_json::json!({ "printers": printers })).into_response()
}

async fn list_jobs(headers: HeaderMap, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    let store = state.store.read().await;
    let jobs: Vec<_> = store.jobs.iter().rev().take(50).cloned().collect();
    Json(serde_json::json!({ "jobs": jobs })).into_response()
}

async fn get_job(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    let store = state.store.read().await;
    match store.jobs.iter().find(|j| j.id == id) {
        Some(job) => (StatusCode::OK, Json(serde_json::json!(job))).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "job not found" })),
        )
            .into_response(),
    }
}

async fn create_job(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateJobRequest>,
) -> impl IntoResponse {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    let mut store = state.store.write().await;

    if let Some(key) = &req.idempotency_key {
        if let Some(existing_id) = store.idempotency.get(key) {
            if let Some(existing) = store.jobs.iter().find(|j| &j.id == existing_id) {
                return (
                    StatusCode::OK,
                    Json(serde_json::json!({ "job": existing, "deduplicated": true })),
                )
                    .into_response();
            }
        }
    }

    let Some(printer) = store.printers.get(&req.printer_id).cloned() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "printer not found" })),
        )
            .into_response();
    };

    let job_id = state.next_job_id();
    let mut job = PrintJob {
        id: job_id,
        idempotency_key: req.idempotency_key.clone(),
        printer_id: printer.printer_id.clone(),
        target: printer.target.clone(),
        paper_width_mm: printer.paper_width_mm,
        content_type: req.content_type,
        payload: req.payload,
        options: req.options,
        created_at: now_secs(),
        ttl_seconds: req.ttl_seconds,
        status: "queued".into(),
        message: None,
    };

    if let Some(tx) = store.agent_txs.get(&printer.agent_id) {
        let push = RelayPush {
            msg_type: "print_job",
            job_id: &job.id,
            target: &job.target,
            paper_width_mm: job.paper_width_mm,
            content_type: &job.content_type,
            payload: &job.payload,
            options: &job.options,
        };
        if let Ok(json) = serde_json::to_string(&push) {
            if tx.send(json).is_ok() {
                job.status = "dispatched".into();
                job.message = Some("Sent to online agent".into());
            } else {
                job.status = "failed".into();
                job.message = Some("Agent disconnected".into());
            }
        }
    } else {
        job.message = Some("Agent offline (queued)".into());
    }

    if let Some(key) = req.idempotency_key {
        store.idempotency.insert(key, job.id.clone());
    }
    store.jobs.push(job.clone());
    drop(store);
    state.persist().await;

    (
        StatusCode::CREATED,
        Json(serde_json::json!({ "job": job, "deduplicated": false })),
    )
        .into_response()
}

async fn ws_handler(
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if !state.is_authorized(&headers, query.token.as_deref()) {
        return unauthorized();
    }
    ws.on_upgrade(move |socket| handle_agent_socket(socket, state))
        .into_response()
}

async fn handle_agent_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(Message::Text(msg)).await.is_err() {
                break;
            }
        }
    });

    let mut current_agent_id: Option<String> = None;

    while let Some(Ok(Message::Text(text))) = receiver.next().await {
        let Ok(parsed) = serde_json::from_str::<AgentMessage>(&text) else {
            continue;
        };

        match parsed {
            AgentMessage::Hello {
                agent_id,
                alias,
                printers,
            } => {
                let mut store = state.store.write().await;
                store.agents.insert(
                    agent_id.clone(),
                    AgentInfo {
                        agent_id: agent_id.clone(),
                        alias: alias.clone(),
                        online: true,
                        printer_count: printers.len(),
                    },
                );
                store.agent_txs.insert(agent_id.clone(), tx.clone());
                for p in printers {
                    let full_id = format!("{alias}:{}", p.id);
                    store.printers.insert(
                        full_id.clone(),
                        RegisteredPrinter {
                            printer_id: full_id,
                            agent_id: agent_id.clone(),
                            agent_alias: alias.clone(),
                            name: p.name,
                            target: p.target,
                            kind: p.kind,
                            paper_width_mm: p.paper_width_mm,
                            online: true,
                        },
                    );
                }
                let (flushed, expired) = store.flush_queued_for_agent(&agent_id, now_secs());
                println!(
                    "Agent connected: {alias} ({agent_id}) | flushed={flushed} expired={expired}"
                );
                current_agent_id = Some(agent_id);
                drop(store);
                state.persist().await;
            }
            AgentMessage::JobAck {
                job_id,
                ok,
                message,
            } => {
                let mut store = state.store.write().await;
                if let Some(job) = store.jobs.iter_mut().find(|j| j.id == job_id) {
                    job.status = if ok { "printed".into() } else { "failed".into() };
                    job.message = Some(message);
                }
                drop(store);
                state.persist().await;
            }
        }
    }

    if let Some(agent_id) = current_agent_id {
        let mut store = state.store.write().await;
        store.agent_txs.remove(&agent_id);
        if let Some(info) = store.agents.get_mut(&agent_id) {
            info.online = false;
        }
        for p in store.printers.values_mut() {
            if p.agent_id == agent_id {
                p.online = false;
            }
        }
        println!("Agent disconnected: {agent_id}");
    }

    writer_task.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auth_checks_header_bearer_and_query() {
        let state = AppState {
            store: RwLock::new(Store::default()),
            seq: AtomicU64::new(0),
            api_key: Some("secret123".into()),
            state_file: std::path::PathBuf::from("/tmp/zeep-test-unused.json"),
        };

        let empty = HeaderMap::new();
        assert!(!state.is_authorized(&empty, None));
        assert!(state.is_authorized(&empty, Some("secret123")));
        assert!(!state.is_authorized(&empty, Some("wrong")));

        let mut h = HeaderMap::new();
        h.insert("x-api-key", "secret123".parse().unwrap());
        assert!(state.is_authorized(&h, None));

        let mut b = HeaderMap::new();
        b.insert("authorization", "Bearer secret123".parse().unwrap());
        assert!(state.is_authorized(&b, None));
    }

    #[test]
    fn test_flush_queued_dispatches_and_expires_stale() {
        let mut store = Store::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        store.agent_txs.insert("agent-a".into(), tx);
        store.printers.insert(
            "a:p1".into(),
            RegisteredPrinter {
                printer_id: "a:p1".into(),
                agent_id: "agent-a".into(),
                agent_alias: "a".into(),
                name: "POS 58".into(),
                target: "/dev/usb/lp1".into(),
                kind: "usblp".into(),
                paper_width_mm: 58,
                online: true,
            },
        );

        let now = 1_000_000;
        store.jobs.push(PrintJob {
            id: "job-00001".into(),
            idempotency_key: None,
            printer_id: "a:p1".into(),
            target: "/dev/usb/lp1".into(),
            paper_width_mm: 58,
            content_type: "text_plain".into(),
            payload: serde_json::json!("fresh"),
            options: JobOptions::default(),
            created_at: now - 10,
            ttl_seconds: 300,
            status: "queued".into(),
            message: None,
        });
        store.jobs.push(PrintJob {
            id: "job-00002".into(),
            idempotency_key: None,
            printer_id: "a:p1".into(),
            target: "/dev/usb/lp1".into(),
            paper_width_mm: 58,
            content_type: "text_plain".into(),
            payload: serde_json::json!("stale"),
            options: JobOptions::default(),
            created_at: now - 500,
            ttl_seconds: 300,
            status: "queued".into(),
            message: None,
        });

        let (dispatched, expired) = store.flush_queued_for_agent("agent-a", now);
        assert_eq!(dispatched, 1);
        assert_eq!(expired, 1);
        assert_eq!(store.jobs[0].status, "dispatched");
        assert_eq!(store.jobs[1].status, "expired");
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
    }
}
