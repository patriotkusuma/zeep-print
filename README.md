<p align="center">
  <img src="assets/zeep-logo-dark.svg" alt="zeep — Remote Native Thermal Printing" width="560" />
</p>

<p align="center">
  <strong>Open-source, self-hostable alternative to PrintNode</strong> — built in Rust for direct native thermal printing (58mm &amp; 80mm) from the browser without <code>window.print()</code> dialogs or vendor drivers.
</p>

<p align="center">
  <a href="https://github.com/patriotkusuma/zeep-print/actions/workflows/ci.yml"><img src="https://github.com/patriotkusuma/zeep-print/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-orange.svg" alt="License: MIT OR Apache-2.0" /></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows-0f172a.svg" alt="Platform: Linux | Windows" />
</p>

---

## Why `zeep`?

- **Pure native print from the browser** — bypass `window.print()` dialogs and browser HTML rendering completely.
- **No vendor drivers required** — direct ESC/POS over Linux `usblp`, Windows RAW Print Spooler (`winspool.drv`), Serial, and LAN TCP `9100`.
- **First-class 58mm & 80mm support** — community-driven TOML **Printer Profile Catalog** (`profiles/*.toml`) matched automatically by USB `VID:PID`.
- **Lightweight Rust stack** — zero webview in the desktop app (`egui`/`eframe` + `glow`), `rustls` TLS (`wss://`), atomic persistent relay state, and single-command Docker self-hosting.

## Workspace Structure

```text
zeep-print/
├── apps/
│   └── zeep-desktop/     # Native desktop UI (egui/eframe + glow, zero webview, Linux & Windows)
├── crates/
│   ├── zeep-escpos/      # 58mm & 80mm ESC/POS engine (receipts, barcodes, QR, GS v 0 raster)
│   ├── zeep-profiles/    # Community TOML Printer Profile Catalog & VID:PID matcher
│   ├── zeep-transport/   # Auto-discovery & transport (Linux usblp, Windows Spooler RAW, TCP 9100)
│   ├── zeep-agent/       # `zeep` CLI, local diagnostic UI (CSRF-guarded), and WS(S) relay client
│   └── zeep-relay/       # Self-hostable REST + WebSocket relay server & web dashboard
├── selfhost/             # Docker Compose, Caddy auto-HTTPS/WSS, and systemd units
├── profiles/             # Community-contributed 58mm & 80mm printer profiles (TOML)
└── assets/               # VectorCraft logos, icons, and bundled Inter / JetBrains Mono fonts
```

## Quick Start

### 1. Build & Test
```bash
cargo test --workspace
cargo build --release
```

### 2. Local CLI & Desktop App
```bash
# List detected printers and matched profiles
./target/release/zeep --list

# Launch native desktop app (Linux / Windows, zero webview)
./target/release/zeep-desktop

# Local diagnostic web UI (http://127.0.0.1:8787)
./target/release/zeep --port 8787

# Direct CLI tests
./target/release/zeep --test --width 58
./target/release/zeep --test --width 80 --device tcp://192.168.1.50:9100
./target/release/zeep --barcode "ZEEP-2026"
./target/release/zeep --beep
```

### 3. Self-Hosted Remote Printing (`zeep-relay` + Agent)

Full deployment bundle (Docker Compose, Caddy automatic HTTPS/WSS, and `systemd` units) lives in [`selfhost/`](selfhost/README.md).

```bash
# Start relay server (dashboard at http://127.0.0.1:9090)
ZEEP_API_KEY=change-me ZEEP_DATA_DIR=./data ./target/release/zeep-relay --port 9090

# Connect local printer agent (outbound ws:// or wss://, no port forwarding needed)
./target/release/zeep --connect wss://print.example.com/v1/ws --alias kasir-utama --token change-me
```

Or self-host with Docker Compose (persistent state in `./data/state.json`):
```bash
docker compose up -d --build
# Production with automatic HTTPS/WSS via Caddy:
cd selfhost && cp .env.example .env && docker compose --profile tls up -d --build
```

### 4. Send a Remote Print Job

Supported `content_type`: `escpos_receipt` (JSON), `escpos_base64`, `text_plain`, `test_receipt`.

```bash
curl -X POST http://127.0.0.1:9090/v1/print-jobs \
  -H "Content-Type: application/json" \
  -H "X-API-Key: change-me" \
  -d '{
    "printer_id": "kasir-utama:usb-0483-070b-lp1",
    "idempotency_key": "order-0001",
    "content_type": "escpos_receipt",
    "payload": {
      "title": "TOKO MAJU JAYA",
      "items": [{ "qty": 2, "name": "Kopi Susu", "price": "36.000" }],
      "grand_total": ["TOTAL", "Rp 36.000"]
    },
    "options": { "copies": 1, "cut": "partial_feed", "open_drawer": false },
    "ttl_seconds": 300
  }'
```

### API & PrintNode-Compatible Routes
- `GET /health`
- `GET /v1/agents` · `GET /v1/printers` · `GET /v1/print-jobs` · `POST /v1/print-jobs` · `GET /v1/print-jobs/:id` · `GET /v1/ws`
- Compatibility aliases: `GET /whoami` · `GET /computers` · `GET /printers` · `GET/POST /printjobs`

When `ZEEP_API_KEY` is set, all API endpoints and `/v1/ws` require authentication (`X-API-Key`, `Authorization: Bearer <key>`, or `?token=<key>` for WebSockets).

## Roadmap

- [x] 58mm & 80mm ESC/POS engine (receipts, word-wrap, barcodes, QR, `GS v 0` raster packing)
- [x] Community TOML Printer Profile Catalog (`zeep-profiles`)
- [x] Cross-platform discovery & raw transport (Linux `usblp`/serial, Windows Spooler RAW, TCP `9100`)
- [x] Native `egui`/`eframe` desktop app (`zeep-desktop`, Linux & Windows, live remote pairing)
- [x] Self-hostable `zeep-relay` (`wss://` TLS, offline queue flush, TTL, idempotency, persistent `state.json`, Docker + Caddy)
- [ ] Multi-tenant `org_id` & per-agent pairing tokens
- [ ] System tray & auto-start on boot for `zeep-desktop`
- [ ] Signed HMAC webhooks (`job.printed`, `job.failed`)
- [ ] Automatic QR raster bitmap fallback (`GS v 0`) for printers without `GS ( k`

## Contributing Printer Profiles

See [CONTRIBUTING.md](CONTRIBUTING.md) — use the **Profile TOML** tab inside `zeep-desktop` (or the local web UI), verify on real 58mm/80mm hardware, and open a PR inside [`profiles/`](profiles/).

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
