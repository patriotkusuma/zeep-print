# Contributing to `zeep-print`

Thank you for helping make open-source remote native thermal printing better for everyone!

## Adding a 58mm or 80mm Printer Profile (No Rust required!)

1. Run `zeep` locally and open `http://127.0.0.1:8787`.
2. Test your printer:
   - Paper width (`58mm` / `80mm`) and column ruler (`32` / `48`)
   - Auto-cut mode (`partial_feed`, `full_feed`, `partial_direct`, `full_direct`, or `none`)
   - QR code (`native` vs fallback note)
   - Buzzer beep & cash drawer pin (`2` or `5`)
3. Find your printer's USB `VID:PID`:
   - **Linux:** `lsusb` (e.g., `ID 0483:070b`)
   - **Windows:** Device Manager → Printer / USB Printing Support → Details → Hardware Ids
4. Copy the generated TOML from the **Export Printer Profile (TOML)** card into `profiles/<vendor>-<model>-<width>mm.toml`.
5. Set `verified = true` only after confirming on real paper, then open a Pull Request!

## Running Checks Locally

```bash
cargo test --workspace
cargo build --release
```

## License

By contributing, you agree that your contributions will be dual-licensed under **MIT OR Apache-2.0**.
