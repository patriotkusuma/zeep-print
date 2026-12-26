use crate::{DetectedPrinter, TransportKind};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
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
            let Some(id) = device_id("usbmisc", &name, &target) else {
                continue;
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
            let Some(id) = device_id("tty", &name, &target) else {
                continue;
            };
            printers.push(DetectedPrinter {
                id,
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

fn usable_serial(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_alphanumeric() && c != '0')
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            "none" | "unknown" | "default" | "123456" | "12345678" | "123456789" | "0123456789"
        )
        && !s.chars().all(|c| matches!(c, 'F' | 'f'))
}

// A device node number can be reused immediately after unplug. Without a
// serial, bind jobs to this attachment only, even across agent restarts.
fn device_id(class: &str, name: &str, target: &str) -> Option<String> {
    let path = Path::new("/sys/class")
        .join(class)
        .join(name)
        .join("device");
    if let Ok(device) = path.canonicalize() {
        for dir in device.ancestors() {
            if let (Some(v), Some(p)) = (
                read_trimmed(&dir.join("idVendor")),
                read_trimmed(&dir.join("idProduct")),
            ) {
                if let Some(sn) = read_trimmed(&dir.join("serial")).filter(|s| usable_serial(s)) {
                    let encoded: String = sn.bytes().map(|b| format!("{b:02x}")).collect();
                    return Some(format!("{class}-{v}-{p}-sn-{encoded}"));
                }
                break;
            }
        }
    }
    let m = fs::metadata(target).ok()?;
    let boot = read_trimmed(Path::new("/proc/sys/kernel/random/boot_id"))?;
    Some(format!(
        "{class}-attachment-{boot}-{}-{}-{}",
        m.ino(),
        m.ctime(),
        m.ctime_nsec()
    ))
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
    write_checked(target, data, None)
}

pub fn write_checked(target: &str, data: &[u8], expected: Option<&str>) -> Result<usize, String> {
    if !Path::new(target).exists() {
        return Err(format!(
            "Device '{target}' not found. Check USB cable or run `ls /dev/usb/lp*`."
        ));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .open(target)
        .map_err(|e| format!("Failed to open '{target}': {e} (check lp permissions)"))?;
    if let Some(id) = expected {
        let opened = file.metadata().map_err(|e| e.to_string())?;
        let devices = discover_linux();
        let mut matches = devices.iter().filter(|p| p.id == id);
        let current = fs::metadata(target).map_err(|e| e.to_string())?;
        if !matches.next().is_some_and(|p| p.target == target)
            || matches.next().is_some()
            || opened.ino() != current.ino()
            || opened.dev() != current.dev()
        {
            return Err("Printer identity changed or ambiguous".into());
        }
    }
    file.write_all(data)
        .map_err(|e| format!("Failed to write to '{target}': {e}"))?;
    file.flush()
        .map_err(|e| format!("Failed to flush '{target}': {e}"))?;
    Ok(data.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn placeholder_serial_is_not_a_device_identity() {
        for s in ["ÿ", "0", "0000", "FFFFFFFF", "unknown", "12345678"] {
            assert!(!super::usable_serial(s));
        }
        assert!(super::usable_serial("XP-2031"));
    }
}
