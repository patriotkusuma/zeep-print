<p align="center">
  <img src="assets/zeep-logo-dark.svg" alt="zeep — Remote Native Thermal Printing" width="560" />
</p>

<p align="center">
  <strong>Open-source, self-hostable alternative to PrintNode</strong> — built in Rust for direct native thermal printing (58mm &amp; 80mm) from the browser without <code>window.print()</code> dialogs or vendor drivers.
</p>

<p align="center">
  <a href="LICENSE-MIT">MIT</a> OR <a href="LICENSE-APACHE">Apache-2.0</a>
</p>

---

## Workspace Structure

```text
zeep-print/
├── apps/
│   └── zeep-desktop/     # Native desktop UI (egui/eframe + glow, zero webview, Linux & Windows)
├── crates/
│   ├── zeep-escpos/      # 58mm & 80mm ESC/POS engine (receipts, barcodes, QR, GS v 0 raster)
│   ├── zeep-profiles/    # Community TOML Printer Profile Catalog & VID:PID matcher
│   ├── zeep-transport/   # Auto-discovery & transport (Linux usblp, Windows Spooler RAW, TCP 9100)
│   ├── zeep-agent/       # `zeep` CLI, local diagnostic UI, and outbound WS relay client
│   └── zeep-relay/       # Self-hostable REST + WebSocket relay server & web dashboard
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
Full deployment bundle (Docker Compose, Caddy HTTPS/WSS, and `systemd` units) lives in [`selfhost/`](selfhost/README.md).

```bash
# Quick local run
ZEEP_API_KEY=change-me ZEEP_DATA_DIR=./data ./target/release/zeep-relay --port 9090

# Connect local printer agent (outbound WS, no port forwarding needed)
./target/release/zeep --connect ws://127.0.0.1:9090/v1/ws --alias kasir-utama
```

Or self-host with Docker Compose (persistent state in `./data/state.json`):
```bash
docker compose up -d --build
# Or production with automatic HTTPS/WSS via Caddy:
cd selfhost && cp .env.example .env && docker compose --profile tls up -d --build
```

### PrintNode-Compatible Endpoints
- `GET /whoami`
- `GET /computers`
- `GET /printers`
- `GET /printjobs` / `POST /printjobs`

(Set `ZEEP_API_KEY` to require `X-API-Key` or `Authorization: Bearer <key>` on protected endpoints.)

## Contributing Printer Profiles

See [CONTRIBUTING.md](CONTRIBUTING.md) — use the **Profile TOML** tab inside `zeep-desktop` (or the local web UI), verify on real 58mm/80mm hardware, and open a PR inside [`profiles/`](profiles/).

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
