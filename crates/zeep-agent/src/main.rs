use zeep_agent::{inventory::Inventory, relay_client};

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use zeep_escpos::{parse_hex_bytes, to_hex_preview, Align, CutMode, EscPos, PaperWidth, TextSize};
use zeep_profiles::ProfileCatalog;
use zeep_transport::{detect_devices, write_to_printer};

const UI_HTML: &str = include_str!("ui.html");
const ICON_SVG: &str = include_str!("../../../assets/zeep-icon.svg");
const DEFAULT_DEVICE: &str = "/dev/usb/lp1";
const DEFAULT_PORT: u16 = 8787;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--ui" || a == "--port") {
        let port = get_flag_value(&args, "--port")
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(DEFAULT_PORT);
        run_server(port);
        return;
    }

    if let Some(ws_url) = get_flag_value(&args, "--connect") {
        let alias = get_flag_value(&args, "--alias").unwrap_or("kasir-utama");
        let token = get_flag_value(&args, "--token")
            .map(String::from)
            .or_else(|| std::env::var("ZEEP_API_KEY").ok());
        relay_client::run_relay_client(ws_url, alias, token.as_deref());
        return;
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return;
    }

    if args.iter().any(|a| a == "--list") {
        let catalog = ProfileCatalog::builtin();
        let printers = Inventory::load().unwrap_or_default().scan(&catalog);
        if printers.is_empty() {
            println!("Tidak ada printer terdeteksi.");
        } else {
            for p in printers {
                let vid_pid = match (&p.usb_vid, &p.usb_pid) {
                    (Some(v), Some(pid)) => format!("{v}:{pid}"),
                    _ => "-".into(),
                };
                let profile = p.matched_profile_id.as_deref().unwrap_or("unmatched");
                println!(
                    "[{}] {} | id={} | target={} | usb={} | profile={} | {}mm",
                    p.kind.as_str(),
                    p.name,
                    p.id,
                    p.target,
                    vid_pid,
                    profile,
                    p.paper_width_mm
                );
            }
        }
        return;
    }

    let cfg = match Inventory::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let printers = cfg.scan(&ProfileCatalog::builtin());
    let preferred = cfg
        .default
        .as_ref()
        .or_else(|| printers.first().map(|p| &p.id));
    let device = get_flag_value(&args, "--device")
        .map(String::from)
        .or_else(|| {
            printers
                .iter()
                .find(|p| Some(&p.id) == preferred)
                .map(|p| p.target.clone())
        })
        .unwrap_or_default();
    if device.is_empty() && !args.iter().any(|a| a == "--profile-template") {
        eprintln!("Printer pilihan tidak tersedia");
        std::process::exit(1)
    }
    let active = printers.iter().find(|p| p.target == device);

    let width = get_flag_value(&args, "--width")
        .map(PaperWidth::from_str)
        .unwrap_or_else(|| {
            if active.is_some_and(|p| p.paper_width_mm == 80) {
                PaperWidth::Mm80
            } else {
                PaperWidth::Mm58
            }
        });

    let send_and_report = |device: &str, data: &[u8], label: &str| -> Result<(), String> {
        let n = if let Some(p) = active {
            zeep_agent::inventory::send(&p.id, device, data)?
        } else {
            write_to_printer(device, data)?
        };
        println!("OK [{label}] -> {n} bytes to {device}");
        println!("HEX: {}", to_hex_preview(data, 64));
        Ok(())
    };
    let result = if args.iter().any(|a| a == "--test") {
        let data = EscPos::build_test_receipt("ZEEP TEST", width, true, CutMode::PartialFeed);
        send_and_report(&device, &data, &format!("Test receipt {}mm", width.mm()))
    } else if args.iter().any(|a| a == "--cut") {
        let mut p = EscPos::new();
        p.feed(3).cut(CutMode::PartialFeed, 0);
        send_and_report(&device, p.as_bytes(), "Auto-cut")
    } else if args.iter().any(|a| a == "--beep") {
        let mut p = EscPos::new();
        p.beep(2, 2);
        send_and_report(&device, p.as_bytes(), "Buzzer beep")
    } else if args.iter().any(|a| a == "--drawer") {
        let mut p = EscPos::new();
        p.kick_drawer();
        send_and_report(&device, p.as_bytes(), "Cash drawer kick")
    } else if let Some(n_str) = get_flag_value(&args, "--feed") {
        let n = n_str.parse::<u8>().unwrap_or(3);
        let mut p = EscPos::new();
        p.feed(n);
        send_and_report(&device, p.as_bytes(), &format!("Feed {n} lines"))
    } else if let Some(text) = get_flag_value(&args, "--text") {
        let mut p = EscPos::new();
        p.init().line(text).feed(3).cut(CutMode::PartialFeed, 0);
        send_and_report(&device, p.as_bytes(), "Custom text")
    } else if let Some(code) = get_flag_value(&args, "--barcode") {
        let mut p = EscPos::new();
        p.init()
            .align(Align::Center)
            .barcode_code128(code, 60)
            .feed(3)
            .cut(CutMode::PartialFeed, 0);
        send_and_report(&device, p.as_bytes(), "Barcode CODE128")
    } else if let Some(hex) = get_flag_value(&args, "--raw") {
        match parse_hex_bytes(hex) {
            Ok(bytes) => send_and_report(&device, &bytes, "Raw hex"),
            Err(e) => Err(e),
        }
    } else if args.iter().any(|a| a == "--profile-template") {
        println!(
            "{}",
            EscPos::export_profile_toml(
                "generic-58mm",
                "Generic",
                "Thermal USB",
                width,
                CutMode::PartialFeed,
                2
            )
        );
        Ok(())
    } else {
        print_usage();
        return;
    };

    if let Err(e) = result {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}

fn print_usage() {
    println!(
        "zeep — Remote Native Thermal Printing Agent & Tester (58mm & 80mm)\n\
         \n\
         Usage:\n\
           zeep [--port 8787]                              Jalankan local diagnostic UI\n\
           zeep --connect wss://HOST/v1/ws [--alias A] [--token KEY] Hubungkan ke zeep-relay\n\
           zeep --list                                     Daftar printer terdeteksi + profil\n\
           zeep --test [--width 58|80] [--device PATH]     Cetak test struk + auto-cut\n\
           zeep --text \"Halo\" [--device PATH]              Cetak teks kustom + auto-cut\n\
           zeep --feed 3                                   Feed N baris\n\
           zeep --cut                                      Feed & auto-cut\n\
           zeep --beep                                     Test buzzer beep\n\
           zeep --drawer                                   Buka cash drawer (RJ11)\n\
           zeep --barcode \"ZEEP123\"                        Cetak barcode CODE128\n\
           zeep --raw \"1B 40 48 49 0A\"                     Kirim raw hex bytes\n\
           zeep --profile-template [--width 58|80]         Cetak template TOML profile"
    );
}

fn get_flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn run_server(port: u16) {
    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| {
        eprintln!("Failed to bind to {addr}: {e}");
        std::process::exit(1);
    });

    let devices = detect_devices();
    println!("==============================================");
    println!(" zeep — Remote Native Thermal Printing (v0.1)");
    println!(" UI URL : http://{addr}");
    println!(
        " Device : {}",
        if devices.is_empty() {
            format!("{DEFAULT_DEVICE} (manual)")
        } else {
            devices.join(", ")
        }
    );
    println!(" Press Ctrl+C to stop.");
    println!("==============================================");

    for stream in listener.incoming().flatten() {
        thread::spawn(move || handle_client(stream));
    }
}

fn handle_client(mut stream: TcpStream) {
    let Some((method, path, origin, body)) = read_http_request(&mut stream) else {
        return;
    };

    // Guard local POST endpoints against cross-site browser requests (CSRF).
    if method == "POST" && !is_allowed_origin(origin.as_deref()) {
        respond(
            &mut stream,
            "403 Forbidden",
            "application/json",
            "{\"ok\":false,\"message\":\"Cross-origin request blocked by zeep CSRF guard\"}",
        );
        return;
    }

    if method == "GET" && (path == "/" || path == "/index.html") {
        respond(&mut stream, "200 OK", "text/html; charset=utf-8", UI_HTML);
        return;
    }

    if method == "GET" && path == "/assets/zeep-icon.svg" {
        respond(&mut stream, "200 OK", "image/svg+xml", ICON_SVG);
        return;
    }

    if method == "GET" && path == "/api/printers" {
        let catalog = ProfileCatalog::builtin();
        let printers = Inventory::load().unwrap_or_default().scan(&catalog);
        let items: Vec<String> = printers
            .iter()
            .map(|p| {
                let vid = p
                    .usb_vid
                    .as_deref()
                    .map(|s| format!("\"{}\"", json_escape(s)))
                    .unwrap_or_else(|| "null".into());
                let pid = p
                    .usb_pid
                    .as_deref()
                    .map(|s| format!("\"{}\"", json_escape(s)))
                    .unwrap_or_else(|| "null".into());
                let prof = p
                    .matched_profile_id
                    .as_deref()
                    .map(|s| format!("\"{}\"", json_escape(s)))
                    .unwrap_or_else(|| "null".into());
                format!(
                    "{{\"id\":\"{}\",\"name\":\"{}\",\"target\":\"{}\",\"kind\":\"{}\",\"usb_vid\":{vid},\"usb_pid\":{pid},\"matched_profile_id\":{prof},\"paper_width_mm\":{}}}",
                    json_escape(&p.id),
                    json_escape(&p.name),
                    json_escape(&p.target),
                    p.kind.as_str(),
                    p.paper_width_mm
                )
            })
            .collect();
        let body = format!("{{\"printers\":[{}]}}", items.join(","));
        respond(&mut stream, "200 OK", "application/json", &body);
        return;
    }

    if method == "GET" && path == "/api/devices" {
        let devices = detect_devices();
        let json_items: Vec<String> = devices
            .iter()
            .map(|d| format!("\"{}\"", json_escape(d)))
            .collect();
        let body = format!("{{\"devices\":[{}]}}", json_items.join(","));
        respond(&mut stream, "200 OK", "application/json", &body);
        return;
    }

    if method == "POST" && path.starts_with("/api/") {
        let form = parse_form(&body);
        let device = form
            .get("device")
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_DEVICE);

        let width = form
            .get("width")
            .map(|s| PaperWidth::from_str(s))
            .unwrap_or(PaperWidth::Mm58);

        let cut_mode = form
            .get("cut_mode")
            .map(|s| CutMode::from_str(s))
            .unwrap_or(CutMode::PartialFeed);

        let build_result: Result<Vec<u8>, String> = match path.as_str() {
            "/api/init" => {
                let mut p = EscPos::new();
                p.init();
                Ok(p.into_bytes())
            }
            "/api/feed" => {
                let lines = form
                    .get("lines")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(3)
                    .clamp(1, 20);
                let mut p = EscPos::new();
                p.feed(lines);
                Ok(p.into_bytes())
            }
            "/api/cut" => {
                let feed = form
                    .get("feed")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(3)
                    .min(15);
                let mut p = EscPos::new();
                if feed > 0 {
                    p.feed(feed);
                }
                p.cut(cut_mode, 0);
                Ok(p.into_bytes())
            }
            "/api/beep" => {
                let mut p = EscPos::new();
                p.beep(2, 2);
                Ok(p.into_bytes())
            }
            "/api/drawer" => {
                let pin = form
                    .get("pin")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(2);
                let mut p = EscPos::new();
                p.kick_drawer_pin(pin);
                Ok(p.into_bytes())
            }
            "/api/test" => {
                let store = form
                    .get("store_name")
                    .map(String::as_str)
                    .unwrap_or("ZEEP TEST");
                let do_cut = form.get("cut").map(|s| s == "1").unwrap_or(true);
                Ok(EscPos::build_test_receipt(store, width, do_cut, cut_mode))
            }
            "/api/text" => {
                let text = form.get("text").map(String::as_str).unwrap_or("");
                let align =
                    Align::from_str(form.get("align").map(String::as_str).unwrap_or("left"));
                let size =
                    TextSize::from_str(form.get("size").map(String::as_str).unwrap_or("normal"));
                let bold = form.get("bold").map(|s| s == "1").unwrap_or(false);
                let underline = form.get("underline").map(|s| s == "1").unwrap_or(false);
                let font_b = form.get("font_b").map(|s| s == "1").unwrap_or(false);
                let do_cut = form.get("cut").map(|s| s == "1").unwrap_or(false);

                let mut p = EscPos::new();
                p.init()
                    .font_b(font_b)
                    .align(align)
                    .size(size)
                    .bold(bold)
                    .underline(u8::from(underline))
                    .line(text)
                    .bold(false)
                    .underline(0)
                    .size(TextSize::Normal)
                    .font_b(false)
                    .feed(3);
                if do_cut {
                    p.cut(cut_mode, 0);
                }
                Ok(p.into_bytes())
            }
            "/api/qr" => {
                let data = form
                    .get("data")
                    .map(String::as_str)
                    .unwrap_or("https://github.com/zeep-print/zeep-print");
                if data.trim().is_empty() {
                    Err("QR data cannot be empty.".into())
                } else {
                    let size = form
                        .get("size")
                        .and_then(|s| s.parse::<u8>().ok())
                        .unwrap_or(5);
                    let do_cut = form.get("cut").map(|s| s == "1").unwrap_or(true);
                    let mut p = EscPos::new();
                    p.init()
                        .align(Align::Center)
                        .qr_code(data.trim(), size)
                        .line(data.trim())
                        .feed(3);
                    if do_cut {
                        p.cut(cut_mode, 0);
                    }
                    Ok(p.into_bytes())
                }
            }
            "/api/raw" => {
                let hex = form.get("hex").map(String::as_str).unwrap_or("");
                parse_hex_bytes(hex)
            }
            _ => Err(format!("Unknown endpoint: {path}")),
        };

        let resp_json = match build_result {
            Ok(bytes) => {
                let hex = to_hex_preview(&bytes, 48);
                let result = match form.get("device_id").filter(|id| !id.is_empty()) {
                    Some(id) => zeep_agent::inventory::send(id, device, &bytes),
                    None => write_to_printer(device, &bytes),
                };
                match result {
                    Ok(n) => format!(
                        "{{\"ok\":true,\"message\":\"Terkirim {} byte ke {}\",\"hex\":\"{}\"}}",
                        n,
                        json_escape(device),
                        json_escape(&hex)
                    ),
                    Err(e) => format!(
                        "{{\"ok\":false,\"message\":\"{}\",\"hex\":\"{}\"}}",
                        json_escape(&e),
                        json_escape(&hex)
                    ),
                }
            }
            Err(e) => format!(
                "{{\"ok\":false,\"message\":\"{}\",\"hex\":\"\"}}",
                json_escape(&e)
            ),
        };

        respond(&mut stream, "200 OK", "application/json", &resp_json);
        return;
    }

    respond(&mut stream, "404 Not Found", "text/plain", "Not Found");
}

fn is_allowed_origin(origin: Option<&str>) -> bool {
    let Some(o) = origin.map(str::trim).filter(|s| !s.is_empty()) else {
        // CLI / curl / native apps omit Origin header.
        return true;
    };
    o.starts_with("http://127.0.0.1")
        || o.starts_with("http://localhost")
        || o.starts_with("https://127.0.0.1")
        || o.starts_with("https://localhost")
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Option<String>, String)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;

    while header_end.is_none() {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_subsequence(&buffer, b"\r\n\r\n") {
            header_end = Some(pos);
        }
        if buffer.len() > 1_048_576 {
            return None;
        }
    }

    let hdr_end = header_end?;
    let header_str = String::from_utf8_lossy(&buffer[..hdr_end]).to_string();
    let mut lines = header_str.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.split('?').next()?.to_string();

    let mut content_length: usize = 0;
    let mut origin: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("origin") {
                origin = Some(v.trim().to_string());
            }
        }
    }
    let content_length = content_length.min(512_000);

    let body_start = hdr_end + 4;
    while buffer.len() < body_start + content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..n]);
    }

    let body_end = (body_start + content_length).min(buffer.len());
    let body = String::from_utf8_lossy(&buffer[body_start..body_end]).to_string();
    Some((method, path, origin, body))
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn respond(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

fn parse_form(body: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in body.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(url_decode(k), url_decode(v));
    }
    map
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = &s[i + 1..i + 3];
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}
