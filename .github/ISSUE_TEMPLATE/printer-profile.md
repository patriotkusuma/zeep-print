---
name: Printer Profile Report
about: Submit a verified 58mm or 80mm thermal printer profile for zeep-print
title: "[profile] <Vendor> <Model> (<58mm/80mm>)"
labels: ["printer-profile"]
---

### Printer Details
- **Vendor / Brand:**
- **Model:**
- **Paper Width:** `58mm` / `80mm`
- **USB VID:PID** (if USB): `XXXX:XXXX`
- **Connection tested:** USB / LAN (TCP 9100) / Serial / Windows Spooler
- **OS tested:** Linux / Windows

### Verified Capabilities
- [ ] Column ruler (`32` / `48`) fits cleanly
- [ ] Auto-cut works (specify mode: `partial_feed` / `full_feed` / `partial_direct` / `full_direct` / `none`)
- [ ] Native QR code (`GS ( k`) prints and scans cleanly
- [ ] Buzzer beep works
- [ ] Cash drawer opens (pin `2` / `5`)

### Exported TOML Profile
```toml
# Paste output from zeep UI -> Export Printer Profile (TOML)
```
