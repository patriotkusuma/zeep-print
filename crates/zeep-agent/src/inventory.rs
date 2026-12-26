//! Shared desktop and agent printer settings. No relay credentials belong here.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    time::Duration,
};
use zeep_profiles::ProfileCatalog;
use zeep_transport::{discover_printers, write_identified, DetectedPrinter, TransportKind};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub alias: String,
    pub group: String,
    pub width: Option<u16>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub lan: Vec<SocketAddr>,
    pub default: Option<String>,
    pub settings: BTreeMap<String, Settings>,
}

pub fn config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("ZEEP_PRINTERS_FILE") {
        return path.into();
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_else(|| PathBuf::from("."))
        .join("zeep/printers.json")
}

pub fn address(input: &str) -> Result<SocketAddr, String> {
    let input = input.trim();
    input
        .strip_prefix("tcp://")
        .unwrap_or(input)
        .parse::<SocketAddr>()
        .ok()
        .filter(|a| a.port() != 0 && !a.ip().is_unspecified() && !a.ip().is_multicast())
        .ok_or_else(|| "Gunakan IP dan port, misalnya 192.168.1.50:9100".into())
}

impl Inventory {
    pub fn parse(text: &str) -> Result<Self, String> {
        let cfg: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for (i, addr) in cfg.lan.iter().enumerate() {
            address(&addr.to_string())?;
            if cfg.lan[..i].contains(addr) {
                return Err("Alamat LAN duplikat".into());
            }
        }
        if cfg
            .settings
            .values()
            .any(|s| !matches!(s.width, None | Some(58 | 80)))
        {
            return Err("Lebar harus 58 atau 80 mm".into());
        }
        Ok(cfg)
    }
    pub fn load() -> Result<Self, String> {
        match fs::read_to_string(config_path()) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn export(&self) -> String {
        serde_json::to_string_pretty(self).expect("printer settings")
    }
    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        let text = self.export();
        Self::parse(&text)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, text)
            .and_then(|_| fs::rename(tmp, path))
            .map_err(|e| e.to_string())
    }
    pub fn scan(&self, catalog: &ProfileCatalog) -> Vec<DetectedPrinter> {
        let mut devices = discover_printers(catalog);
        for a in &self.lan {
            devices.push(DetectedPrinter {
                id: format!("lan-{a}"),
                target: format!("tcp://{a}"),
                name: format!("LAN {a}"),
                kind: TransportKind::Tcp,
                usb_vid: None,
                usb_pid: None,
                matched_profile_id: None,
                paper_width_mm: 58,
            });
        }
        for p in &mut devices {
            if let Some(cfg) = self.settings.get(&p.id) {
                if !cfg.alias.trim().is_empty() {
                    p.name = cfg.alias.trim().to_owned()
                }
                if let Some(w) = cfg.width {
                    p.paper_width_mm = w
                }
            }
        }
        devices.sort_by_key(|p| Some(&p.id) != self.default.as_ref());
        devices
    }
}

pub fn resolve<'a>(
    devices: &'a [DetectedPrinter],
    id: &str,
    target: &str,
) -> Result<&'a DetectedPrinter, String> {
    let mut matching = devices.iter().filter(|p| p.id == id);
    let p = matching.next().ok_or("Printer tidak lagi terdaftar")?;
    if matching.next().is_some() || p.target != target {
        return Err("Identitas printer berubah atau ganda".into());
    }
    Ok(p)
}

pub fn send(id: &str, target: &str, bytes: &[u8]) -> Result<usize, String> {
    let devices = Inventory::load()?.scan(&ProfileCatalog::builtin());
    write_identified(resolve(&devices, id, target)?, bytes)
}

pub fn connect(target: &str) -> Result<TcpStream, String> {
    TcpStream::connect_timeout(&address(target)?, Duration::from_millis(700))
        .map_err(|e| e.to_string())
}

// Explicit operator probe only. Many printers do not implement DLE EOT.
pub fn status(target: &str) -> Result<(bool, bool), String> {
    let mut socket = connect(target)?;
    let timeout = Some(Duration::from_millis(750));
    socket
        .set_read_timeout(timeout)
        .map_err(|e| e.to_string())?;
    socket
        .set_write_timeout(timeout)
        .map_err(|e| e.to_string())?;
    let mut query = |n| {
        let mut b = [0];
        socket
            .write_all(&[0x10, 4, n])
            .and_then(|_| socket.read_exact(&mut b))
            .map_err(|e| e.to_string())?;
        if b[0] & 0x93 != 0x12 {
            return Err("Respons DLE EOT tidak dikenal".to_string());
        }
        Ok(b[0])
    };
    let cover = query(2)? & 4 != 0;
    let paper = query(4)? & 0x60;
    if !matches!(paper, 0 | 0x60) {
        return Err("Sensor kertas tidak diketahui".into());
    }
    Ok((cover, paper == 0x60))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_export_preserves_identity_and_excludes_credentials() {
        let json = r#"{"lan":["127.0.0.1:9100"],"settings":{"lan-127.0.0.1:9100":{"alias":"Bar","width":80,"group":"Minuman"}},"default":"lan-127.0.0.1:9100"}"#;
        let cfg = Inventory::parse(json).unwrap();
        let cfg = Inventory::parse(&cfg.export()).unwrap();
        let devices = cfg.scan(&ProfileCatalog::builtin());
        let p = &devices[0];
        assert_eq!(p.name, "Bar");
        assert_eq!(p.paper_width_mm, 80);
        assert_eq!(cfg.settings[&p.id].group, "Minuman");
        assert!(
            Inventory::parse(&json.replace("\"lan\":", "\"token\":\"ignored\",\"lan\":")).is_err()
        );
        assert!(Inventory::parse(&json.replace(":80", ":100")).is_err());
        assert!(address("tcp://127.0.0.1:0").is_err());
    }
    #[test]
    fn stale_or_duplicate_id_is_blocked() {
        let cfg = Inventory {
            lan: vec!["127.0.0.1:9100".parse().unwrap()],
            ..Inventory::default()
        };
        let p = cfg
            .scan(&ProfileCatalog::builtin())
            .into_iter()
            .find(|p| p.kind == TransportKind::Tcp)
            .unwrap();
        assert!(resolve(&[p.clone(), p.clone()], &p.id, &p.target).is_err());
        assert!(resolve(std::slice::from_ref(&p), "old-id", &p.target).is_err());
        assert!(resolve(std::slice::from_ref(&p), &p.id, "another-target").is_err());
    }
    #[test]
    fn tcp_sensor_codes_and_invalid_replies() {
        for (cover, paper, expected) in [
            (0x16, 0x72, Some((true, true))),
            (0x12, 0x12, Some((false, false))),
            (0x12, 0, None),
        ] {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let target = server.local_addr().unwrap().to_string();
            let peer = std::thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                for (n, reply) in [(2, cover), (4, paper)] {
                    let mut bytes = [0; 3];
                    stream.read_exact(&mut bytes).unwrap();
                    assert_eq!(bytes, [16, 4, n]);
                    stream.write_all(&[reply]).unwrap();
                }
            });
            assert_eq!(status(&target).ok(), expected);
            peer.join().unwrap();
        }
    }
}
