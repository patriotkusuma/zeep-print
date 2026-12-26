//! Cross-platform printer discovery & raw transport for Linux (`usblp` / serial),
//! Windows (`winspool.drv` RAW mode), and LAN (`tcp://host:9100`).

use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;
use zeep_profiles::ProfileCatalog;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportKind {
    UsbLp,
    Serial,
    WindowsSpooler,
    Tcp,
}

impl TransportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TransportKind::UsbLp => "usblp",
            TransportKind::Serial => "serial",
            TransportKind::WindowsSpooler => "winspool",
            TransportKind::Tcp => "tcp",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedPrinter {
    pub id: String,
    pub name: String,
    pub target: String,
    pub kind: TransportKind,
    pub usb_vid: Option<String>,
    pub usb_pid: Option<String>,
    pub matched_profile_id: Option<String>,
    pub paper_width_mm: u16,
}

impl DetectedPrinter {
    /// Enrich this printer with a matching profile from the catalog (by USB VID:PID).
    pub fn with_catalog(mut self, catalog: &ProfileCatalog) -> Self {
        if let (Some(vid), Some(pid)) = (&self.usb_vid, &self.usb_pid) {
            if let Some(profile) = catalog.match_usb(vid, pid) {
                self.matched_profile_id = Some(profile.id.clone());
                self.paper_width_mm = profile.width_mm;
            }
        }
        self
    }
}

/// Discover printers across the current operating system and match them against `catalog`.
pub fn discover_printers(catalog: &ProfileCatalog) -> Vec<DetectedPrinter> {
    #[cfg(target_os = "linux")]
    let raw = linux::discover_linux();

    #[cfg(target_os = "windows")]
    let raw = windows::discover_windows();

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    let raw: Vec<DetectedPrinter> = Vec::new();

    raw.into_iter().map(|p| p.with_catalog(catalog)).collect()
}

/// Convenience helper returning writable target strings (kept for CLI/UI compatibility).
pub fn detect_devices() -> Vec<String> {
    let catalog = ProfileCatalog::builtin();
    discover_printers(&catalog)
        .into_iter()
        .map(|p| p.target)
        .collect()
}

pub fn write_identified(printer: &DetectedPrinter, data: &[u8]) -> Result<usize, String> {
    #[cfg(target_os = "linux")]
    if matches!(printer.kind, TransportKind::UsbLp | TransportKind::Serial) {
        return linux::write_checked(&printer.target, data, Some(&printer.id));
    }
    write_to_printer(&printer.target, data)
}

/// Write raw ESC/POS bytes to a target:
/// - `tcp://host:9100` (all platforms)
/// - `spool://<printer-name>` (Windows RAW Print Spooler)
/// - `/dev/usb/lp*` or `/dev/tty*` (Linux device node)
pub fn write_to_printer(target: &str, data: &[u8]) -> Result<usize, String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("Target device is empty.".into());
    }

    if let Some(addr_str) = target.strip_prefix("tcp://") {
        return write_tcp(addr_str, data);
    }

    if let Some(printer_name) = target.strip_prefix("spool://") {
        #[cfg(target_os = "windows")]
        return windows::write_raw_spooler(printer_name, data);

        #[cfg(not(target_os = "windows"))]
        return Err(format!(
            "Target 'spool://{printer_name}' is only supported on Windows."
        ));
    }

    #[cfg(target_os = "linux")]
    return linux::write_device_file(target, data);

    #[cfg(target_os = "windows")]
    return windows::write_raw_spooler(target, data);

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    Err(format!(
        "Unsupported target '{target}' on this operating system."
    ))
}

fn write_tcp(addr_str: &str, data: &[u8]) -> Result<usize, String> {
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("Invalid TCP address '{addr_str}': {e}"))?
        .next()
        .ok_or_else(|| format!("Cannot resolve address '{addr_str}'"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| format!("Failed to connect to {addr}: {e}"))?;
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok();
    stream
        .write_all(data)
        .map_err(|e| format!("TCP write failed: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("TCP flush failed: {e}"))?;
    Ok(data.len())
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn slugify(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_with_catalog_matches_stm32() {
        let catalog = ProfileCatalog::builtin();
        let p = DetectedPrinter {
            id: "usb-lp1".into(),
            name: "USB Printer P".into(),
            target: "/dev/usb/lp1".into(),
            kind: TransportKind::UsbLp,
            usb_vid: Some("0483".into()),
            usb_pid: Some("070b".into()),
            matched_profile_id: None,
            paper_width_mm: 58,
        }
        .with_catalog(&catalog);

        assert_eq!(
            p.matched_profile_id.as_deref(),
            Some("stm32-0483-070b-58mm")
        );
        assert_eq!(p.paper_width_mm, 58);
    }

    #[test]
    fn test_slugify() {
        assert_eq!(slugify("POS-58 (USB)"), "pos-58-usb");
    }
}
