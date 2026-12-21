//! Community TOML Printer Profile Catalog loader and VID:PID matcher.
//! Zero external dependencies so builds stay instant and deterministic on Linux & Windows.

use std::fs;
use std::path::Path;
use zeep_escpos::{CutMode, PaperWidth};

pub const BUILTIN_PROFILES: &[(&str, &str)] = &[
    (
        "stm32-0483-070b-58mm.toml",
        include_str!("../../../profiles/stm32-0483-070b-58mm.toml"),
    ),
    (
        "generic-58mm.toml",
        include_str!("../../../profiles/generic-58mm.toml"),
    ),
    (
        "generic-80mm.toml",
        include_str!("../../../profiles/generic-80mm.toml"),
    ),
    (
        "xprinter-80mm.toml",
        include_str!("../../../profiles/xprinter-80mm.toml"),
    ),
    (
        "epson-tm-t82-80mm.toml",
        include_str!("../../../profiles/epson-tm-t82-80mm.toml"),
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrinterProfile {
    pub id: String,
    pub vendor: String,
    pub model: String,
    pub verified: bool,
    pub usb_vid: String,
    pub usb_pid: String,
    pub width_mm: u16,
    pub printable_dots: u16,
    pub cols_font_a: usize,
    pub cols_font_b: usize,
    pub init_hex: String,
    pub cut_mode: CutMode,
    pub cut_feed_lines: u8,
    pub qr_mode: String,
    pub barcode_mode: String,
    pub buzzer_hex: String,
    pub drawer_pin: u8,
    pub codepage: String,
}

impl PrinterProfile {
    pub fn paper_width(&self) -> PaperWidth {
        if self.width_mm >= 72 {
            PaperWidth::Mm80
        } else {
            PaperWidth::Mm58
        }
    }

    /// Parse a profile from our clean TOML schema (`[meta]`, `[match]`, `[paper]`, `[commands]`).
    pub fn parse_toml(src: &str) -> Result<Self, String> {
        let mut section = "";
        let mut p = PrinterProfile {
            id: String::new(),
            vendor: "Generic".into(),
            model: "Thermal Printer".into(),
            verified: false,
            usb_vid: "0000".into(),
            usb_pid: "0000".into(),
            width_mm: 58,
            printable_dots: 384,
            cols_font_a: 32,
            cols_font_b: 42,
            init_hex: "1B 40".into(),
            cut_mode: CutMode::PartialFeed,
            cut_feed_lines: 3,
            qr_mode: "native".into(),
            barcode_mode: "native".into(),
            buzzer_hex: "1B 42 02 02".into(),
            drawer_pin: 2,
            codepage: "pc437".into(),
        };

        for raw_line in src.lines() {
            let line = raw_line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = unquote(v.trim());

            match (section, key) {
                ("meta", "id") => p.id = val,
                ("meta", "vendor") => p.vendor = val,
                ("meta", "model") => p.model = val,
                ("meta", "verified") => p.verified = val.eq_ignore_ascii_case("true"),

                ("match", "usb_vid") => p.usb_vid = normalize_hex_id(&val),
                ("match", "usb_pid") => p.usb_pid = normalize_hex_id(&val),

                ("paper", "width_mm") => {
                    p.width_mm = val.parse().map_err(|_| format!("Invalid width_mm: {val}"))?;
                }
                ("paper", "printable_dots") => {
                    p.printable_dots = val
                        .parse()
                        .map_err(|_| format!("Invalid printable_dots: {val}"))?;
                }
                ("paper", "cols_font_a") => {
                    p.cols_font_a = val
                        .parse()
                        .map_err(|_| format!("Invalid cols_font_a: {val}"))?;
                }
                ("paper", "cols_font_b") => {
                    p.cols_font_b = val
                        .parse()
                        .map_err(|_| format!("Invalid cols_font_b: {val}"))?;
                }

                ("commands", "init") => p.init_hex = val,
                ("commands", "cut_mode") => p.cut_mode = CutMode::from_str(&val),
                ("commands", "cut_feed_lines") => {
                    p.cut_feed_lines = val.parse().unwrap_or(3);
                }
                ("commands", "qr_mode") => p.qr_mode = val,
                ("commands", "barcode_mode") => p.barcode_mode = val,
                ("commands", "buzzer") => p.buzzer_hex = val,
                ("commands", "drawer_pin") => {
                    p.drawer_pin = val.parse().unwrap_or(2);
                }
                ("commands", "codepage") => p.codepage = val,
                _ => {}
            }
        }

        if p.id.is_empty() {
            return Err("Profile missing [meta].id".into());
        }
        Ok(p)
    }
}

#[derive(Clone, Debug, Default)]
pub struct ProfileCatalog {
    profiles: Vec<PrinterProfile>,
}

impl ProfileCatalog {
    /// Load all built-in profiles embedded in the binary.
    pub fn builtin() -> Self {
        let mut profiles = Vec::new();
        for (_, content) in BUILTIN_PROFILES {
            if let Ok(p) = PrinterProfile::parse_toml(content) {
                profiles.push(p);
            }
        }
        Self { profiles }
    }

    /// Load profiles from a directory of `*.toml` files (overlaying/extending built-in ones).
    pub fn load_with_dir(dir: &Path) -> Result<Self, String> {
        let mut catalog = Self::builtin();
        if !dir.exists() {
            return Ok(catalog);
        }
        let entries = fs::read_dir(dir).map_err(|e| format!("Failed reading {dir:?}: {e}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("Failed reading {path:?}: {e}"))?;
            let profile = PrinterProfile::parse_toml(&content)
                .map_err(|e| format!("Invalid profile {path:?}: {e}"))?;
            catalog.upsert(profile);
        }
        Ok(catalog)
    }

    pub fn upsert(&mut self, profile: PrinterProfile) {
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
    }

    pub fn all(&self) -> &[PrinterProfile] {
        &self.profiles
    }

    pub fn find_by_id(&self, id: &str) -> Option<&PrinterProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// Match a printer by USB Vendor ID and Product ID (case-insensitive, skips `0000:0000`).
    pub fn match_usb(&self, vid: &str, pid: &str) -> Option<&PrinterProfile> {
        let v = normalize_hex_id(vid);
        let p = normalize_hex_id(pid);
        if v == "0000" && p == "0000" {
            return None;
        }
        self.profiles
            .iter()
            .find(|prof| prof.usb_vid == v && prof.usb_pid == p)
    }

    pub fn default_for_width(&self, width: PaperWidth) -> Option<&PrinterProfile> {
        let id = match width {
            PaperWidth::Mm58 => "generic-58mm",
            PaperWidth::Mm80 => "generic-80mm",
        };
        self.find_by_id(id)
    }
}

fn unquote(s: &str) -> String {
    if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
        if s.len() >= 2 {
            return s[1..s.len() - 1].to_string();
        }
    }
    s.to_string()
}

fn normalize_hex_id(s: &str) -> String {
    s.trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_profiles_all_parse() {
        let catalog = ProfileCatalog::builtin();
        assert_eq!(catalog.all().len(), BUILTIN_PROFILES.len());
        assert!(catalog.find_by_id("generic-58mm").is_some());
        assert!(catalog.find_by_id("generic-80mm").is_some());
    }

    #[test]
    fn test_match_usb_case_insensitive() {
        let catalog = ProfileCatalog::builtin();
        let matched = catalog.match_usb("0x0483", "070B").expect("should match stm32 58mm");
        assert_eq!(matched.id, "stm32-0483-070b-58mm");
        assert_eq!(matched.width_mm, 58);
        assert_eq!(matched.cols_font_a, 32);
    }

    #[test]
    fn test_generic_zero_vid_pid_does_not_match() {
        let catalog = ProfileCatalog::builtin();
        assert!(catalog.match_usb("0000", "0000").is_none());
    }
}
