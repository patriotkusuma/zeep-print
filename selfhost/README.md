# Self-Hosting `zeep-relay`

`zeep-relay` is designed to be dead-simple to self-host on any VPS, mini PC, or home server — with **persistent state** (SQLite in `relay.sqlite3`), optional **`ZEEP_API_KEY` auth**, and **PrintNode-compatible endpoints**.

## Option 1 — Docker Compose (Recommended)

```bash
cd selfhost
cp .env.example .env
# Edit .env and set ZEEP_API_KEY (and ZEEP_DOMAIN if using TLS)
nano .env

# Plain HTTP/WS (local network or behind your own reverse proxy)
docker compose up -d --build

# Or with automatic HTTPS/WSS via Caddy (Let's Encrypt)
docker compose --profile tls up -d --build
```

Verify it's running:
```bash
curl https://print.example.com/health
```

## Option 2 — Bare-Metal Linux (`systemd`)

1. Copy binaries to `/usr/local/bin/`:
   ```bash
   sudo cp target/release/zeep-relay /usr/local/bin/
   sudo cp target/release/zeep /usr/local/bin/
   ```
2. Create user & data dir:
   ```bash
   sudo useradd --system --home /var/lib/zeep-relay --create-home zeep
   ```
3. Install & start the relay unit:
   ```bash
   sudo cp selfhost/zeep-relay.service /etc/systemd/system/
   # Edit ZEEP_API_KEY in /etc/systemd/system/zeep-relay.service
   sudo systemctl daemon-reload
   sudo systemctl enable --now zeep-relay
   ```

## Connecting Cash-Register Agents (Linux / Windows)

On each store PC / Raspberry Pi (no port forwarding required — outbound WS/WSS!):

```bash
# Linux (or install selfhost/zeep-agent.service)
zeep --connect wss://print.example.com/v1/ws --alias cabang-1

# Windows
zeep.exe --connect wss://print.example.com/v1/ws --alias cabang-1
```

## Sending a Remote Native Print Job

```bash
curl -X POST https://print.example.com/v1/print-jobs \
  -H "Content-Type: application/json" \
  -H "X-API-Key: $ZEEP_API_KEY" \
  -d '{
    "printer_id": "cabang-1:usb-0483-070b-lp1",
    "idempotency_key": "order-0001",
    "content_type": "test_receipt",
    "payload": "TOKO MAJU JAYA"
  }'
```

PrintNode-compatible routes are also active: `/whoami`, `/computers`, `/printers`, and `/printjobs`.

## Batch 7 storage upgrade

Stop the old relay and back up the entire data volume before upgrading. Keep the same mount at `ZEEP_DATA_DIR`. Use one relay process per database. On first initialization the relay imports the old `state.json` transactionally. Invalid JSON stops startup. Restore a valid backup before trying again. After migration the old JSON is left untouched and becomes stale.

For a consistent backup, stop the relay and copy the data directory including SQLite sidecar files. Restore the directory while stopped. Avoid deleting the database or starting an older binary against stale JSON. Old queued jobs could print again. Reconcile outstanding orders before resuming after a restore.
