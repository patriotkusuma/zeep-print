use crate::{DetectedPrinter, TransportKind};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

pub fn discover_linux() -> Vec<DetectedPrinter> {
    let mut printers = Vec::new();

    if let Ok(entries) = fs::read_dir("/dev/usb") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("lp") {
                continue;
            }
            let target = format!("/dev/usb/{name}");
            let (vid, pid, product) = read_usbmisc_usb_info(&name);
            let display_name = match (&product, &vid, &pid) {
                (Some(prod), Some(v), Some(p)) => format!("{prod} ({v}:{p})"),
                (None, Some(v), Some(p)) => format!("USB Printer {name} ({v}:{p})"),
                _ => format!("USB Printer ({name})"),
            };
            let id = match (&vid, &pid) {
                (Some(v), Some(p)) => format!("usb-{v}-{p}-{name}"),
                _ => format!("usb-{name}"),
            };

            printers.push(DetectedPrinter {
                id,
                name: display_name,
                target,
                kind: TransportKind::UsbLp,
                usb_vid: vid,
                usb_pid: pid,
                matched_profile_id: None,
                paper_width_mm: 58,
            });
        }
    }

    if let Ok(entries) = fs::read_dir("/dev") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("ttyUSB") && !name.starts_with("ttyACM") {
                continue;
            }
            let target = format!("/dev/{name}");
            printers.push(DetectedPrinter {
                id: format!("serial-{name}"),
                name: format!("Serial Port ({name})"),
                target,
                kind: TransportKind::Serial,
                usb_vid: None,
                usb_pid: None,
                matched_profile_id: None,
                paper_width_mm: 58,
            });
        }
    }

    printers.sort_by(|a, b| a.target.cmp(&b.target));
    printers
}

fn read_usbmisc_usb_info(lp_name: &str) -> (Option<String>, Option<String>, Option<String>) {
    let base = Path::new("/sys/class/usbmisc").join(lp_name).join("device");
    let parent = base.join("..");
    let vid = read_trimmed(&parent.join("idVendor")).map(|s| s.to_ascii_lowercase());
    let pid = read_trimmed(&parent.join("idProduct")).map(|s| s.to_ascii_lowercase());
    let product = read_trimmed(&parent.join("product"));
    (vid, pid, product)
}

fn read_trimmed(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path).ok()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn write_device_file(target: &str, data: &[u8]) -> Result<usize, String> {
    if !Path::new(target).exists() {
        return Err(format!(
            "Device '{target}' not found. Check USB cable or run `ls /dev/usb/lp*`."
        ));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .open(target)
        .map_err(|e| format!("Failed to open '{target}': {e} (check lp permissions)"))?;
    file.write_all(data)
        .map_err(|e| format!("Failed to write to '{target}': {e}"))?;
    file.flush()
        .map_err(|e| format!("Failed to flush '{target}': {e}"))?;
    Ok(data.len())
}
