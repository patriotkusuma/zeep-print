//! Outbound WebSocket (ws:// and wss://) client connecting `zeep` to `zeep-relay`.
//! Auto-reconnects with exponential backoff and handles `test_receipt`, `text_plain`,
//! `escpos_base64`, and structured `escpos_receipt` JSON payloads.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::Duration;
use tungstenite::{connect, Message};
use zeep_escpos::{CutMode, EscPos, PaperWidth, Receipt};
use zeep_profiles::ProfileCatalog;
use zeep_transport::{discover_printers, write_to_printer};

#[derive(Clone, Debug)]
pub struct RelayConfig {
    pub ws_url: String,
    pub alias: String,
    pub token: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RelayStatus {
    pub connected: bool,
    pub state_label: String,
    pub last_event: String,
    pub jobs_printed: u64,
}

pub fn run_relay_client(ws_url: &str, alias: &str, token: Option<&str>) {
    let stop = Arc::new(AtomicBool::new(false));
    let status = Arc::new(Mutex::new(RelayStatus::default()));
    let cfg = RelayConfig {
        ws_url: ws_url.to_string(),
        alias: alias.to_string(),
        token: token.map(|s| s.to_string()),
    };
    println!("==============================================");
    println!(" zeep agent — Remote Relay Client (WS/WSS)");
    println!(" Relay  : {ws_url}");
    println!(" Alias  : {alias} (agent-{alias})");
    println!(
        " Auth   : {}",
        if cfg.token.as_deref().unwrap_or("").is_empty() {
            "none"
        } else {
            "token provided"
        }
    );
    println!(" Press Ctrl+C to stop.");
    println!("==============================================");
    run_relay_loop(cfg, stop, status);
}

pub fn run_relay_loop(
    cfg: RelayConfig,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<RelayStatus>>,
) {
    let agent_id = format!("agent-{}", cfg.alias.trim());
    let connect_url = build_ws_url(&cfg.ws_url, cfg.token.as_deref());
    let mut backoff_secs = 2u64;

    while !stop.load(Ordering::Relaxed) {
        update_status(&status, false, "Connecting...", format!("Menghubungi {}", cfg.ws_url));
        match connect_and_pump(&connect_url, &agent_id, &cfg.alias, &stop, &status) {
            Ok(()) => {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                update_status(
                    &status,
                    false,
                    "Disconnected",
                    format!("Terputus. Reconnect dalam {backoff_secs}s..."),
                );
            }
            Err(e) => {
                eprintln!("Relay error: {e}. Reconnecting in {backoff_secs}s...");
                update_status(
                    &status,
                    false,
                    "Error",
                    format!("{e} (retry {backoff_secs}s)"),
                );
            }
        }
        for _ in 0..(backoff_secs * 5) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
        backoff_secs = (backoff_secs * 2).min(30);
    }
    update_status(&status, false, "Stopped", "Koneksi relay dihentikan.".into());
}

fn build_ws_url(base: &str, token: Option<&str>) -> String {
    let base = base.trim();
    let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) else {
        return base.to_string();
    };
    if base.contains("token=") {
        return base.to_string();
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}token={tok}")
}

fn connect_and_pump(
    ws_url: &str,
    agent_id: &str,
    alias: &str,
    stop: &Arc<AtomicBool>,
    status: &Arc<Mutex<RelayStatus>>,
) -> Result<(), String> {
    let (mut socket, _response) = connect(ws_url).map_err(|e| format!("WS connect failed: {e}"))?;
    println!("Connected to relay!");

    let catalog = ProfileCatalog::builtin();
    let printers = discover_printers(&catalog);
    let printer_json: Vec<serde_json::Value> = printers
        .iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id,
                "name": p.name,
                "target": p.target,
                "kind": p.kind.as_str(),
                "paper_width_mm": p.paper_width_mm,
            })
        })
        .collect();

    let hello = serde_json::json!({
        "type": "hello",
        "agent_id": agent_id,
        "alias": alias,
        "printers": printer_json,
    });
    socket
        .send(Message::Text(hello.to_string()))
        .map_err(|e| format!("Failed sending hello: {e}"))?;

    update_status(
        status,
        true,
        "Connected",
        format!("Online ({} printer terdaftar)", printers.len()),
    );
    println!("Registered {} printer(s) with relay.", printers.len());

    while !stop.load(Ordering::Relaxed) {
        let msg = socket.read().map_err(|e| format!("WS read error: {e}"))?;
        let Message::Text(text) = msg else {
            if matches!(msg, Message::Close(_)) {
                return Ok(());
            }
            continue;
        };

        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if val.get("type").and_then(|v| v.as_str()) != Some("print_job") {
            continue;
        }

        let job_id = val.get("job_id").and_then(|v| v.as_str()).unwrap_or("");
        let target = val.get("target").and_then(|v| v.as_str()).unwrap_or("");
        let width_mm = val.get("paper_width_mm").and_then(|v| v.as_u64()).unwrap_or(58);
        let content_type = val
            .get("content_type")
            .and_then(|v| v.as_str())
            .unwrap_or("test_receipt");
        let payload = val.get("payload").unwrap_or(&serde_json::Value::Null);
        let options = val.get("options");
        let width = if width_mm >= 72 {
            PaperWidth::Mm80
        } else {
            PaperWidth::Mm58
        };

        let build = build_job_bytes(content_type, payload, width, options);
        let (ok, message) = match build {
            Ok(bytes) => {
                let copies = options
                    .and_then(|o| o.get("copies"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1)
                    .clamp(1, 10) as usize;
                let mut total_bytes = 0usize;
                let mut err_msg = None;
                for _ in 0..copies {
                    match write_to_printer(target, &bytes) {
                        Ok(n) => total_bytes += n,
                        Err(e) => {
                            err_msg = Some(e);
                            break;
                        }
                    }
                }
                match err_msg {
                    None => {
                        println!("[{job_id}] PRINTED {total_bytes} bytes ({copies}x) -> {target}");
                        if let Ok(mut s) = status.lock() {
                            s.jobs_printed += 1;
                            s.last_event = format!("{job_id} printed ({total_bytes} B)");
                        }
                        (true, format!("Printed {total_bytes} bytes ({copies}x) to {target}"))
                    }
                    Some(e) => {
                        eprintln!("[{job_id}] FAILED -> {e}");
                        (false, e)
                    }
                }
            }
            Err(e) => {
                eprintln!("[{job_id}] PAYLOAD ERROR -> {e}");
                (false, e)
            }
        };

        let ack = serde_json::json!({
            "type": "job_ack",
            "job_id": job_id,
            "ok": ok,
            "message": message,
        });
        let _ = socket.send(Message::Text(ack.to_string()));
    }
    Ok(())
}

pub fn build_job_bytes(
    content_type: &str,
    payload: &serde_json::Value,
    width: PaperWidth,
    options: Option<&serde_json::Value>,
) -> Result<Vec<u8>, String> {
    let cut_mode = options
        .and_then(|o| o.get("cut"))
        .and_then(|v| v.as_str())
        .map(CutMode::from_str)
        .unwrap_or(CutMode::PartialFeed);
    let open_drawer = options
        .and_then(|o| o.get("open_drawer"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let drawer_pin = options
        .and_then(|o| o.get("drawer_pin"))
        .and_then(|v| v.as_u64())
        .unwrap_or(2) as u8;
    let beep = options
        .and_then(|o| o.get("beep"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut out = match content_type {
        "escpos_base64" => {
            let b64 = payload
                .as_str()
                .ok_or_else(|| "escpos_base64 payload must be a string".to_string())?;
            BASE64
                .decode(b64.trim())
                .map_err(|e| format!("Invalid base64 payload: {e}"))?
        }
        "escpos_receipt" => {
            let receipt: Receipt = serde_json::from_value(payload.clone())
                .map_err(|e| format!("Invalid escpos_receipt JSON: {e}"))?;
            receipt.render(width, cut_mode)
        }
        "text_plain" => {
            let text = payload.as_str().unwrap_or("");
            let mut p = EscPos::new();
            p.init();
            if beep {
                p.beep(2, 2);
            }
            p.line(text).feed(3).cut(cut_mode, 0);
            if open_drawer {
                p.kick_drawer_pin(drawer_pin);
            }
            p.into_bytes()
        }
        _ => {
            let title = payload.as_str().unwrap_or("ZEEP TEST");
            let mut bytes =
                EscPos::build_test_receipt(title, width, cut_mode != CutMode::None, cut_mode);
            if open_drawer {
                let mut tail = EscPos::new();
                tail.kick_drawer_pin(drawer_pin);
                bytes.extend_from_slice(tail.as_bytes());
            }
            bytes
        }
    };

    if content_type == "escpos_base64" && (open_drawer || beep) {
        let mut tail = EscPos::new();
        if beep {
            tail.beep(2, 2);
        }
        if open_drawer {
            tail.kick_drawer_pin(drawer_pin);
        }
        out.extend_from_slice(tail.as_bytes());
    }

    Ok(out)
}

fn update_status(status: &Arc<Mutex<RelayStatus>>, connected: bool, label: &str, event: String) {
    if let Ok(mut s) = status.lock() {
        s.connected = connected;
        s.state_label = label.to_string();
        s.last_event = event;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_ws_url_appends_token() {
        assert_eq!(
            build_ws_url("wss://print.example.com/v1/ws", Some("abc")),
            "wss://print.example.com/v1/ws?token=abc"
        );
        assert_eq!(
            build_ws_url("ws://127.0.0.1:9090/v1/ws?a=1", Some("abc")),
            "ws://127.0.0.1:9090/v1/ws?a=1&token=abc"
        );
    }

    #[test]
    fn test_build_escpos_base64_and_receipt() {
        let b64 = serde_json::json!(BASE64.encode([0x1B, 0x40, b'O', b'K']));
        let bytes = build_job_bytes("escpos_base64", &b64, PaperWidth::Mm58, None).unwrap();
        assert_eq!(bytes, vec![0x1B, 0x40, b'O', b'K']);

        let receipt = serde_json::json!({
            "title": "WARUNG ZEEP",
            "items": [{ "qty": 1, "name": "Kopi", "price": "15.000" }],
            "grand_total": ["TOTAL", "Rp 15.000"]
        });
        let rbytes = build_job_bytes("escpos_receipt", &receipt, PaperWidth::Mm80, None).unwrap();
        assert!(rbytes.windows(48).any(|w| w == [b'='; 48]));
    }
}
