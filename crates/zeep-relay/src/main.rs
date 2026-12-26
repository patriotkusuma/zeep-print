mod queue;
use axum::response::Response;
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
use std::sync::Mutex;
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

impl Default for JobOptions {
    fn default() -> Self {
        Self {
            copies: 1,
            cut: None,
            open_drawer: false,
            drawer_pin: None,
            beep: false,
        }
    }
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
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub profile: Option<String>,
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
    #[serde(default)]
    pub sent_at: u64,
    #[serde(default)]
    pub retry_at: u64,
    #[serde(default)]
    pub retries: u8,
    #[serde(default)]
    pub reprint_of: Option<String>,
    pub status: String,
    pub message: Option<String>,
}

fn default_ttl() -> u64 {
    DEFAULT_TTL_SECS
}

impl PrintJob {
    pub fn is_expired(&self, now: u64) -> bool {
        self.ttl_seconds > 0
            && self.created_at > 0
            && now.saturating_sub(self.created_at) >= self.ttl_seconds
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
    #[serde(rename = "inventory")]
    Inventory { printers: Vec<HelloPrinter> },
    #[serde(rename = "job_ack")]
    JobAck {
        job_id: String,
        ok: bool,
        message: String,
    },
}

fn default_online() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct HelloPrinter {
    #[serde(default = "default_online")]
    online: bool,
    #[serde(default)]
    group: String,
    #[serde(default)]
    is_default: bool,
    #[serde(default)]
    profile: Option<String>,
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
    device_id: &'a str,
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

struct AppState {
    store: RwLock<Store>,
    seq: AtomicU64,
    api_key: Option<String>,
    db: Mutex<rusqlite::Connection>,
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
    let (db, loaded_store, last_seq) =
        queue::open(std::path::Path::new(&data_dir)).expect("Cannot initialize relay database");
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
        db: Mutex::new(db),
    });
    let worker = state.clone();
    tokio::spawn(async move {
        let mut timer = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            timer.tick().await;
            let mut store = worker.store.write().await;
            if let Err(e) = store.tick(&worker.db.lock().unwrap(), now_secs()) {
                eprintln!("Queue: {e}");
            }
        }
    });

    let app = Router::new()
        .route("/", get(dashboard))
        .route("/health", get(health))
        .route("/v1/agents", get(list_agents))
        .route("/v1/printers", get(list_printers))
        .route("/v1/print-jobs", get(list_jobs).post(create_job))
        .route("/v1/print-jobs/:id", get(get_job))
        .route("/v1/print-jobs/:id/cancel", axum::routing::post(cancel))
        .route("/v1/print-jobs/:id/reprint", axum::routing::post(reprint))
        .route("/v1/ws", get(ws_handler))
        // PrintNode-compatible aliases
        .route("/whoami", get(pn_whoami))
        .route("/computers", get(list_agents))
        .route("/printers", get(list_printers))
        .route("/printjobs", get(list_jobs).post(create_job))
        .with_state(state);

    let host = std::env::var("ZEEP_BIND_IP").unwrap_or_else(|_| "0.0.0.0".into());
    let addr = SocketAddr::new(host.parse().expect("Invalid ZEEP_BIND_IP"), port);
    println!("==============================================");
    println!(" zeep-relay — Remote Print Relay Hub (v0.1)");
    println!(" Dashboard : http://127.0.0.1:{port}");
    println!(" WebSocket : ws://127.0.0.1:{port}/v1/ws");
    println!(" State File: {data_dir}/relay.sqlite3");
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
    enqueue(&state, &mut store, req, None)
}

fn error(code: StatusCode, msg: &str) -> Response {
    (code, Json(serde_json::json!({"error":msg}))).into_response()
}

fn enqueue(
    state: &AppState,
    store: &mut Store,
    req: CreateJobRequest,
    parent: Option<String>,
) -> Response {
    if let Err(msg) = req.validate() {
        return error(StatusCode::UNPROCESSABLE_ENTITY, msg);
    }
    if let Some(existing) = req
        .idempotency_key
        .as_ref()
        .and_then(|k| store.idempotency.get(k))
        .and_then(|id| store.jobs.iter().find(|j| &j.id == id))
    {
        if existing.printer_id != req.printer_id
            || existing.payload != req.payload
            || existing.content_type != req.content_type
            || existing.options != req.options
            || existing.ttl_seconds != req.ttl_seconds
            || existing.reprint_of != parent
        {
            return error(
                StatusCode::CONFLICT,
                "Key already used for different request",
            );
        }
        return Json(serde_json::json!({"job":existing,"deduplicated":true})).into_response();
    }
    let Some(printer) = store.printers.get(&req.printer_id).cloned() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "printer not found" })),
        )
            .into_response();
    };

    let job_id = state.next_job_id();
    let job = PrintJob {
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
        sent_at: 0,
        retries: 0,
        retry_at: 0,
        reprint_of: parent,
        status: "queued".into(),
        message: None,
    };

    let db = state.db.lock().unwrap();
    if let Err(e) = queue::save(&db, &job) {
        eprintln!("Queue insert: {e}");
        return error(StatusCode::SERVICE_UNAVAILABLE, "Cannot persist job");
    }
    if let Some(key) = req.idempotency_key {
        store.idempotency.insert(key, job.id.clone());
    }
    store.jobs.push(job);
    if let Err(e) = store.tick(&db, now_secs()) {
        eprintln!("Dispatch: {e}");
    }
    let job = store.jobs.last().unwrap();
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
                if current_agent_id.is_some()
                    || alias.is_empty()
                    || alias.contains(':')
                    || store
                        .agents
                        .get(&agent_id)
                        .is_some_and(|a| a.alias != alias)
                    || store.agent_txs.contains_key(&agent_id)
                    || store
                        .agents
                        .values()
                        .any(|a| a.alias == alias && a.agent_id != agent_id)
                {
                    break;
                }
                store.agent_txs.insert(agent_id.clone(), tx.clone());
                store.reconcile(&agent_id, &alias, printers);
                current_agent_id = Some(agent_id);
                let db = state.db.lock().unwrap();
                if let Err(e) =
                    queue::registry(&db, &store).and_then(|_| store.tick(&db, now_secs()))
                {
                    eprintln!("Registration: {e}");
                    break;
                }
            }
            AgentMessage::Inventory { printers } => {
                let Some(agent) = current_agent_id.as_ref() else {
                    break;
                };
                let mut store = state.store.write().await;
                let alias = store.agents[agent].alias.clone();
                store.reconcile(agent, &alias, printers);
                let db = state.db.lock().unwrap();
                if let Err(e) =
                    queue::registry(&db, &store).and_then(|_| store.tick(&db, now_secs()))
                {
                    eprintln!("Inventory: {e}");
                    break;
                }
            }
            AgentMessage::JobAck {
                job_id,
                ok,
                message,
            } => {
                let mut store = state.store.write().await;
                let Some(agent) = current_agent_id.as_ref() else {
                    continue;
                };
                let Some(index) = store.jobs.iter().position(|j| {
                    j.id == job_id && matches!(j.status.as_str(), "dispatched" | "unknown")
                }) else {
                    continue;
                };
                if !store
                    .printers
                    .get(&store.jobs[index].printer_id)
                    .is_some_and(|p| &p.agent_id == agent)
                {
                    continue;
                }
                if let Err(e) = queue::change(
                    &state.db.lock().unwrap(),
                    &mut store.jobs[index],
                    if ok { "printed" } else { "failed" },
                    &message,
                ) {
                    eprintln!("ACK: {e}");
                }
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
        let Store { jobs, printers, .. } = &mut *store;
        for j in jobs.iter_mut().filter(|j| {
            j.status == "dispatched"
                && printers
                    .get(&j.printer_id)
                    .is_some_and(|p| p.agent_id == agent_id)
        }) {
            if let Err(e) = queue::change(
                &state.db.lock().unwrap(),
                j,
                "unknown",
                "Disconnected before ACK",
            ) {
                eprintln!("Disconnect: {e}");
            }
        }
        println!("Agent disconnected: {agent_id}");
    }

    writer_task.abort();
}

impl CreateJobRequest {
    fn validate(&self) -> Result<(), &'static str> {
        use base64::Engine;
        if self
            .idempotency_key
            .as_ref()
            .is_some_and(|k| k.trim().is_empty())
        {
            return Err("Empty idempotency_key");
        }
        if !(1..=10).contains(&self.options.copies) {
            return Err("copies must be 1..10");
        }
        if !matches!(self.options.drawer_pin, None | Some(2 | 5)) {
            return Err("drawer_pin must be 2 or 5");
        }
        if let Some(cut) = &self.options.cut {
            if !matches!(
                cut.trim().to_ascii_lowercase().as_str(),
                "partial"
                    | "partial_feed"
                    | "full"
                    | "full_feed"
                    | "partial_direct"
                    | "full_direct"
                    | "none"
                    | "off"
            ) {
                return Err("Invalid cut mode");
            }
        }
        match self.content_type.as_str() {
            "text_plain" | "test_receipt" if self.payload.is_string() => Ok(()),
            "escpos_base64"
                if self.payload.as_str().is_some_and(|s| {
                    !s.is_empty() && base64::engine::general_purpose::STANDARD.decode(s).is_ok()
                }) =>
            {
                Ok(())
            }
            "escpos_receipt" if self.payload.is_object() => {
                let r: zeep_escpos::Receipt =
                    serde_json::from_value(self.payload.clone()).map_err(|_| "Invalid receipt")?;
                if r.open_drawer && !matches!(r.drawer_pin, 0 | 2 | 5) {
                    return Err("Invalid receipt drawer_pin");
                }
                Ok(())
            }
            _ => Err("Invalid content_type or payload"),
        }
    }
}

async fn cancel(
    headers: HeaderMap,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Response {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    let mut store = state.store.write().await;
    let Some(j) = store.jobs.iter_mut().find(|j| j.id == id) else {
        return error(StatusCode::NOT_FOUND, "Job not found");
    };
    if j.status != "queued" || j.is_expired(now_secs()) {
        return error(StatusCode::CONFLICT, "Only queued jobs can be cancelled");
    }
    if let Err(e) = queue::change(
        &state.db.lock().unwrap(),
        j,
        "cancelled",
        "Cancelled by operator",
    ) {
        eprintln!("Cancel: {e}");
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Cannot persist cancellation",
        );
    }
    Json(j.clone()).into_response()
}

#[derive(Deserialize)]
struct Reprint {
    idempotency_key: String,
}

async fn reprint(
    headers: HeaderMap,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(body): Json<Reprint>,
) -> Response {
    if !state.is_authorized(&headers, None) {
        return unauthorized();
    }
    let mut store = state.store.write().await;
    let Some(j) = store.jobs.iter().find(|j| j.id == id) else {
        return error(StatusCode::NOT_FOUND, "Job not found");
    };
    if !matches!(
        j.status.as_str(),
        "printed" | "failed" | "unknown" | "expired" | "cancelled"
    ) || j.content_type == "escpos_base64"
    {
        return error(StatusCode::CONFLICT, "Cannot reprint active or raw job");
    }
    let mut payload = j.payload.clone();
    if j.content_type == "escpos_receipt" && payload.is_object() {
        payload["open_drawer"] = false.into();
    }
    let req = CreateJobRequest {
        printer_id: j.printer_id.clone(),
        content_type: j.content_type.clone(),
        payload,
        options: JobOptions {
            copies: 1,
            open_drawer: false,
            ..j.options.clone()
        },
        ttl_seconds: j.ttl_seconds,
        idempotency_key: Some(body.idempotency_key),
    };
    enqueue(&state, &mut store, req, Some(id))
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
            db: Mutex::new(rusqlite::Connection::open_in_memory().unwrap()),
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

    fn fixture() -> (
        Store,
        rusqlite::Connection,
        mpsc::UnboundedReceiver<String>,
        u64,
    ) {
        let mut store = Store::default();
        let (tx, rx) = mpsc::unbounded_channel();
        store.agent_txs.insert("agent-a".into(), tx);
        store.printers.insert(
            "a:p1".into(),
            RegisteredPrinter {
                printer_id: "a:p1".into(),
                agent_id: "agent-a".into(),
                agent_alias: "a".into(),
                name: "POS 58".into(),
                group: String::new(),
                profile: None,
                is_default: false,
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
            sent_at: 0,
            retries: 0,
            retry_at: 0,
            reprint_of: None,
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
            sent_at: 0,
            retries: 0,
            retry_at: 0,
            reprint_of: None,
            status: "queued".into(),
            message: None,
        });

        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE jobs(id TEXT PRIMARY KEY,data TEXT NOT NULL)")
            .unwrap();
        (store, db, rx, now)
    }

    #[test]
    fn test_flush_queued_dispatches_and_expires_stale() {
        let (mut store, db, mut rx, now) = fixture();
        store.tick(&db, now).unwrap();
        assert_eq!(store.jobs[0].status, "dispatched");
        assert_eq!(store.jobs[1].status, "expired");
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn replacement_on_same_usb_path_never_receives_queued_work() {
        let (mut store, db, mut rx, now) = fixture();
        let device = |id: &str, target: &str| {
            serde_json::from_value(serde_json::json!({
                "id":id,"name":"same model","target":target,"kind":"usblp","paper_width_mm":58
            }))
            .unwrap()
        };
        let a = "usbmisc-1234-1234-sn-61";
        let b = "usbmisc-1234-1234-sn-62";
        let old = "/dev/usb/lp1";
        store.jobs[0].printer_id = format!("a:{a}");
        store.reconcile("agent-a", "a", vec![device(a, old)]);
        store.reconcile("agent-a", "a", vec![]);
        store.reconcile("agent-a", "a", vec![device(b, old)]);
        store.tick(&db, now).unwrap();
        assert_eq!(store.jobs[0].status, "queued");
        assert!(rx.try_recv().is_err());
        store.reconcile(
            "agent-a",
            "a",
            vec![device(b, old), device(a, "/dev/usb/lp2")],
        );
        store.tick(&db, now + 1).unwrap();
        let push: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
        assert_eq!(push["target"], "/dev/usb/lp2");
        assert_eq!(push["device_id"], a);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn timeout_does_not_redeliver() {
        let (mut store, db, mut rx, now) = fixture();
        store.tick(&db, now).unwrap();
        store.tick(&db, now + 59).unwrap();
        assert_eq!(store.jobs[0].status, "dispatched");
        store.tick(&db, now + 60).unwrap();
        store.tick(&db, now + 600).unwrap();
        assert_eq!(store.jobs[0].status, "unknown");
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn closed_writer_backs_off_before_safe_retry() {
        let (mut store, db, rx, now) = fixture();
        drop(rx);
        store.tick(&db, now).unwrap();
        assert_eq!(store.jobs[0].retry_at, now + 1);
        store.tick(&db, now + 1).unwrap();
        assert_eq!(store.jobs[0].retry_at, now + 3);
        let (tx, mut next) = mpsc::unbounded_channel();
        store.agent_txs.insert("agent-a".into(), tx);
        store.tick(&db, now + 2).unwrap();
        assert!(next.try_recv().is_err());
        store.tick(&db, now + 3).unwrap();
        assert!(next.try_recv().is_ok());
    }

    #[test]
    fn storage_error_prevents_delivery() {
        let (mut store, db, mut rx, now) = fixture();
        db.execute_batch("PRAGMA query_only=ON").unwrap();
        assert!(store.tick(&db, now).is_err());
        assert_eq!(store.jobs[0].status, "queued");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn legacy_import_is_atomic_and_runs_once() {
        let (mut store, _, _, _) = fixture();
        let dir = std::env::temp_dir().join(format!(
            "zeep-migration-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("state.json");
        std::fs::write(&path, b"{").unwrap();
        assert!(queue::open(&dir).is_err());
        store.jobs[0].idempotency_key = Some("legacy".into());
        store.jobs[0].status = "dispatched".into();
        std::fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();
        let (db, loaded, seq) = queue::open(&dir).unwrap();
        assert_eq!(seq, 2);
        assert!(!loaded.printers["a:p1"].online);
        assert_eq!(loaded.jobs[0].status, "unknown");
        drop(db);
        std::fs::write(&path, b"{").unwrap();
        let (db, reopened, _) = queue::open(&dir).unwrap();
        assert_eq!(reopened.jobs.len(), 2);
        assert_eq!(reopened.idempotency["legacy"], "job-00001");
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
