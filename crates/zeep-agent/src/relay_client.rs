//! Outbound WebSocket client connecting `zeep` agent to a `zeep-relay` server.
//! Auto-reconnects with backoff so no port forwarding or public IP is ever needed.

use std::thread;
use std::time::Duration;
use tungstenite::{connect, Message};
use zeep_escpos::{CutMode, EscPos, PaperWidth};
use zeep_profiles::ProfileCatalog;
use zeep_transport::{discover_printers, write_to_printer};

pub fn run_relay_client(ws_url: &str, alias: &str) {
    let agent_id = format!("agent-{alias}");
    println!("==============================================");
    println!(" zeep agent — Remote Relay Client");
    println!(" Relay  : {ws_url}");
    println!(" Alias  : {alias} ({agent_id})");
    println!(" Press Ctrl+C to stop.");
    println!("==============================================");

    let mut backoff_secs = 2u64;
    loop {
        match connect_and_loop(ws_url, &agent_id, alias) {
            Ok(()) => {
                println!("Disconnected cleanly from relay. Reconnecting in {backoff_secs}s...");
            }
            Err(e) => {
                eprintln!("Relay error: {e}. Reconnecting in {backoff_secs}s...");
            }
        }
        thread::sleep(Duration::from_secs(backoff_secs));
        backoff_secs = (backoff_secs * 2).min(30);
    }
}

fn connect_and_loop(ws_url: &str, agent_id: &str, alias: &str) -> Result<(), String> {
    let (mut socket, _response) = connect(ws_url).map_err(|e| format!("WS connect failed: {e}"))?;
    println!("Connected to {ws_url}!");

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
    println!("Registered {} printer(s) with relay.", printers.len());

    loop {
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
        let content_type = val.get("content_type").and_then(|v| v.as_str()).unwrap_or("test_receipt");
        let payload = val.get("payload").and_then(|v| v.as_str()).unwrap_or("");
        let width = if width_mm >= 72 {
            PaperWidth::Mm80
        } else {
            PaperWidth::Mm58
        };

        let bytes = match content_type {
            "text_plain" => {
                let mut p = EscPos::new();
                p.init()
                    .line(payload)
                    .feed(3)
                    .cut(CutMode::PartialFeed, 0);
                p.into_bytes()
            }
            _ => EscPos::build_test_receipt(payload, width, true, CutMode::PartialFeed),
        };

        let (ok, message) = match write_to_printer(target, &bytes) {
            Ok(n) => {
                println!("[{job_id}] PRINTED {n} bytes -> {target}");
                (true, format!("Printed {n} bytes to {target}"))
            }
            Err(e) => {
                eprintln!("[{job_id}] FAILED -> {e}");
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
}
