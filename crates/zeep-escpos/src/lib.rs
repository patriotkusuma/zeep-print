//! Lightweight, zero-dependency ESC/POS command builder for 58mm & 80mm thermal printers.

pub mod raster;
pub mod receipt;

pub use receipt::{wrap_text, Receipt, ReceiptItem};

pub const PAPER_58MM_COLS_A: usize = 32;
pub const PAPER_58MM_COLS_B: usize = 42;
pub const PAPER_80MM_COLS_A: usize = 48;
pub const PAPER_80MM_COLS_B: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperWidth {
    Mm58,
    Mm80,
}

impl PaperWidth {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "80" | "80mm" | "mm80" => PaperWidth::Mm80,
            _ => PaperWidth::Mm58,
        }
    }

    pub fn mm(self) -> u16 {
        match self {
            PaperWidth::Mm58 => 58,
            PaperWidth::Mm80 => 80,
        }
    }

    pub fn cols_font_a(self) -> usize {
        match self {
            PaperWidth::Mm58 => PAPER_58MM_COLS_A,
            PaperWidth::Mm80 => PAPER_80MM_COLS_A,
        }
    }

    pub fn cols_font_b(self) -> usize {
        match self {
            PaperWidth::Mm58 => PAPER_58MM_COLS_B,
            PaperWidth::Mm80 => PAPER_80MM_COLS_B,
        }
    }

    pub fn printable_dots(self) -> u16 {
        match self {
            PaperWidth::Mm58 => 384,
            PaperWidth::Mm80 => 576,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left = 0,
    Center = 1,
    Right = 2,
}

impl Align {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "center" | "c" | "1" => Align::Center,
            "right" | "r" | "2" => Align::Right,
            _ => Align::Left,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutMode {
    PartialFeed,
    FullFeed,
    PartialDirect,
    FullDirect,
    None,
}

impl CutMode {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "full" | "full_feed" => CutMode::FullFeed,
            "partial_direct" => CutMode::PartialDirect,
            "full_direct" => CutMode::FullDirect,
            "none" | "off" => CutMode::None,
            _ => CutMode::PartialFeed,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CutMode::PartialFeed => "partial_feed",
            CutMode::FullFeed => "full_feed",
            CutMode::PartialDirect => "partial_direct",
            CutMode::FullDirect => "full_direct",
            CutMode::None => "none",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSize {
    Normal = 0x00,
    DoubleHeight = 0x01,
    DoubleWidth = 0x10,
    DoubleBoth = 0x11,
}

impl TextSize {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "double_height" | "tall" | "dh" => TextSize::DoubleHeight,
            "double_width" | "wide" | "dw" => TextSize::DoubleWidth,
            "double" | "large" | "big" | "2x" => TextSize::DoubleBoth,
            _ => TextSize::Normal,
        }
    }
}

/// Builder for ESC/POS command buffers supporting both 58mm and 80mm thermal printers.
#[derive(Default, Clone, Debug)]
pub struct EscPos {
    buf: Vec<u8>,
}

impl EscPos {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn raw(&mut self, bytes: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(bytes);
        self
    }

    /// ESC @ — Initialize printer and reset settings.
    pub fn init(&mut self) -> &mut Self {
        self.raw(&[0x1B, 0x40])
    }

    /// ESC a n — Select justification.
    pub fn align(&mut self, align: Align) -> &mut Self {
        self.raw(&[0x1B, 0x61, align as u8])
    }

    /// ESC E n — Emphasized (bold) mode.
    pub fn bold(&mut self, on: bool) -> &mut Self {
        self.raw(&[0x1B, 0x45, u8::from(on)])
    }

    /// ESC - n — Underline mode (0 off, 1 thin, 2 thick).
    pub fn underline(&mut self, level: u8) -> &mut Self {
        self.raw(&[0x1B, 0x2D, level.min(2)])
    }

    /// GS ! n — Select character size.
    pub fn size(&mut self, size: TextSize) -> &mut Self {
        self.raw(&[0x1D, 0x21, size as u8])
    }

    /// ESC M n — Select character font (0 = Font A, 1 = Font B).
    pub fn font_b(&mut self, on: bool) -> &mut Self {
        self.raw(&[0x1B, 0x4D, u8::from(on)])
    }

    /// Write text sanitized to printable ASCII/latin fallback.
    pub fn text(&mut self, s: &str) -> &mut Self {
        for ch in s.chars() {
            match ch {
                '\r' => {}
                '\n' => self.buf.push(b'\n'),
                '\t' => self.buf.extend_from_slice(b"  "),
                c if c.is_ascii() => self.buf.push(c as u8),
                '–' | '—' | '─' | '━' => self.buf.push(b'-'),
                '═' => self.buf.push(b'='),
                '×' => self.buf.push(b'x'),
                '•' | '·' => self.buf.push(b'*'),
                '“' | '”' => self.buf.push(b'"'),
                '‘' | '’' => self.buf.push(b'\''),
                _ => self.buf.push(b'?'),
            }
        }
        self
    }

    pub fn line(&mut self, s: &str) -> &mut Self {
        self.text(s).raw(b"\n")
    }

    pub fn rule(&mut self, ch: char, width: usize) -> &mut Self {
        let s: String = std::iter::repeat(ch).take(width).collect();
        self.line(&s)
    }

    pub fn row_pair(&mut self, left: &str, right: &str, width: usize) -> &mut Self {
        self.line(&format_pair(left, right, width))
    }

    /// ESC d n — Print and feed n lines.
    pub fn feed(&mut self, lines: u8) -> &mut Self {
        self.raw(&[0x1B, 0x64, lines])
    }

    /// GS V — Paper cut (no-op when CutMode::None).
    pub fn cut(&mut self, mode: CutMode, feed_dots: u8) -> &mut Self {
        match mode {
            CutMode::PartialFeed => self.raw(&[0x1D, 0x56, 0x42, feed_dots]),
            CutMode::FullFeed => self.raw(&[0x1D, 0x56, 0x41, feed_dots]),
            CutMode::PartialDirect => self.raw(&[0x1D, 0x56, 0x01]),
            CutMode::FullDirect => self.raw(&[0x1D, 0x56, 0x00]),
            CutMode::None => self,
        }
    }

    /// ESC p m t1 t2 — Pulse cash drawer pin 2 (`pin = 0` or `2`) or pin 5 (`pin = 1` or `5`).
    pub fn kick_drawer_pin(&mut self, pin: u8) -> &mut Self {
        let m = if pin == 1 || pin == 5 { 0x01 } else { 0x00 };
        self.raw(&[0x1B, 0x70, m, 0x19, 0xFA])
    }

    pub fn kick_drawer(&mut self) -> &mut Self {
        self.kick_drawer_pin(2)
    }

    /// ESC B n t — Buzzer beep (common on Xprinter/Rongta/generic thermal printers).
    pub fn beep(&mut self, times: u8, duration: u8) -> &mut Self {
        self.raw(&[0x1B, 0x42, times.clamp(1, 9), duration.clamp(1, 9)])
    }

    /// GS ( k — Native ESC/POS QR Code (Model 2).
    pub fn qr_code(&mut self, data: &str, module_size: u8) -> &mut Self {
        let size = module_size.clamp(1, 10);
        let bytes = data.as_bytes();
        let store_len = bytes.len() + 3;
        let p_l = (store_len & 0xFF) as u8;
        let p_h = ((store_len >> 8) & 0xFF) as u8;

        self.raw(&[0x1D, 0x28, 0x6B, 0x04, 0x00, 0x31, 0x41, 0x32, 0x00]);
        self.raw(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x43, size]);
        self.raw(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x45, 0x31]);
        self.raw(&[0x1D, 0x28, 0x6B, p_l, p_h, 0x31, 0x50, 0x30]);
        self.raw(bytes);
        // Print symbol data
        self.raw(&[0x1D, 0x28, 0x6B, 0x03, 0x00, 0x31, 0x51, 0x30]);
        self.raw(b"\n")
    }

    /// GS k 73 — Print 1D CODE128 barcode (Code Set B, printable ASCII).
    pub fn barcode_code128(&mut self, data: &str, height: u8) -> &mut Self {
        let mut payload = Vec::with_capacity(data.len() + 2);
        payload.extend_from_slice(b"{B");
        for b in data.bytes() {
            if (0x20..=0x7E).contains(&b) {
                payload.push(b);
            }
        }
        if payload.len() <= 2 {
            return self;
        }
        self.raw(&[0x1D, 0x68, height.clamp(24, 160)]); // GS h height
        self.raw(&[0x1D, 0x77, 2]); // GS w module width = 2
        self.raw(&[0x1D, 0x48, 2]); // GS H HRI below barcode
        self.raw(&[0x1D, 0x6B, 73, payload.len() as u8]);
        self.raw(&payload);
        self.raw(b"\n")
    }

    /// GS k 67 — Print EAN-13 barcode (12 or 13 ASCII digits).
    pub fn barcode_ean13(&mut self, data: &str, height: u8) -> &mut Self {
        let digits: String = data.chars().filter(|c| c.is_ascii_digit()).take(13).collect();
        if digits.len() < 12 {
            return self;
        }
        self.raw(&[0x1D, 0x68, height.clamp(24, 160)]);
        self.raw(&[0x1D, 0x77, 2]);
        self.raw(&[0x1D, 0x48, 2]);
        self.raw(&[0x1D, 0x6B, 67, digits.len() as u8]);
        self.raw(digits.as_bytes());
        self.raw(b"\n")
    }

    /// GS v 0 — Print a packed 1-bit monochrome raster bitmap.
    pub fn raster_bitmap(&mut self, width_px: usize, height_px: usize, pixels: &[bool]) -> &mut Self {
        let encoded = raster::encode_gs_v0(width_px, height_px, pixels, 0);
        self.raw(&encoded);
        self.raw(b"\n")
    }

    /// Build a complete test receipt formatted automatically for 58mm (32 col) or 80mm (48 col).
    pub fn build_test_receipt(
        store_name: &str,
        width: PaperWidth,
        do_cut: bool,
        cut_mode: CutMode,
    ) -> Vec<u8> {
        let w = width.cols_font_a();
        let ruler: String = (1..=w).map(|i| char::from(b'0' + (i % 10) as u8)).collect();
        let mut p = EscPos::new();
        p.init()
            .align(Align::Center)
            .size(TextSize::DoubleBoth)
            .bold(true)
            .line(if store_name.trim().is_empty() {
                "ZEEP TEST"
            } else {
                store_name.trim()
            })
            .size(TextSize::Normal)
            .bold(false)
            .line("zeep — Native ESC/POS Print")
            .line(&format!("Paper: {}mm ({} cols)", width.mm(), w))
            .rule('=', w)
            .align(Align::Left)
            .row_pair("Profile", &format!("generic-{}mm", width.mm()), w)
            .row_pair("Mode", "RAW ESC/POS", w)
            .row_pair("Auto-Cut", if do_cut { cut_mode.as_str() } else { "OFF" }, w)
            .rule('-', w)
            .row_pair("1x Kopi Susu", "18.000", w)
            .row_pair("2x Roti Bakar", "24.000", w)
            .row_pair("1x Es Teh Manis", "8.000", w)
            .rule('-', w)
            .bold(true)
            .row_pair("TOTAL", "Rp 50.000", w)
            .bold(false)
            .rule('=', w)
            .align(Align::Center)
            .line(&ruler)
            .line("Scan QR Test:")
            .qr_code("https://github.com/zeep-print/zeep-print", 5)
            .line("Powered by zeep (Rust)")
            .feed(3);

        if do_cut {
            p.cut(cut_mode, 0);
        }
        p.into_bytes()
    }

    /// Generate a TOML printer profile string from diagnostic settings.
    pub fn export_profile_toml(
        id: &str,
        vendor: &str,
        model: &str,
        width: PaperWidth,
        cut_mode: CutMode,
        drawer_pin: u8,
    ) -> String {
        format!(
            "[meta]\n\
id = \"{id}\"\n\
vendor = \"{vendor}\"\n\
model = \"{model}\"\n\
verified = true\n\
\n\
[match]\n\
usb_vid = \"0000\"\n\
usb_pid = \"0000\"\n\
\n\
[paper]\n\
width_mm = {}\n\
printable_dots = {}\n\
cols_font_a = {}\n\
cols_font_b = {}\n\
\n\
[commands]\n\
init = \"1B 40\"\n\
cut_mode = \"{}\"\n\
cut_feed_lines = 3\n\
qr_mode = \"native\"\n\
barcode_mode = \"native\"\n\
buzzer = \"1B 42 02 02\"\n\
drawer_pin = {}\n\
codepage = \"pc437\"\n",
            width.mm(),
            width.printable_dots(),
            width.cols_font_a(),
            width.cols_font_b(),
            cut_mode.as_str(),
            if drawer_pin == 5 { 5 } else { 2 },
        )
    }
}

pub fn format_pair(left: &str, right: &str, width: usize) -> String {
    let l_len = left.chars().count();
    let r_len = right.chars().count();
    if l_len + r_len + 1 >= width {
        let max_left = width.saturating_sub(r_len + 1);
        let truncated: String = left.chars().take(max_left).collect();
        format!("{truncated} {right}")
    } else {
        let spaces = width - l_len - r_len;
        format!("{left}{}{right}", " ".repeat(spaces))
    }
}

/// Parse hex bytes like `1B 40 48 69 0A` or `0x1B,0x40`.
pub fn parse_hex_bytes(input: &str) -> Result<Vec<u8>, String> {
    let cleaned = input
        .replace("0x", " ")
        .replace("0X", " ")
        .replace([',', ';', ':', '\n', '\r', '\t'], " ");
    let mut out = Vec::new();
    for token in cleaned.split_whitespace() {
        if token.len() == 2 {
            let b = u8::from_str_radix(token, 16)
                .map_err(|_| format!("Invalid hex byte: '{token}'"))?;
            out.push(b);
        } else if token.len() % 2 == 0 {
            for i in (0..token.len()).step_by(2) {
                let b = u8::from_str_radix(&token[i..i + 2], 16)
                    .map_err(|_| format!("Invalid hex byte: '{}'", &token[i..i + 2]))?;
                out.push(b);
            }
        } else {
            return Err(format!("Odd hex token length: '{token}'"));
        }
    }
    if out.is_empty() {
        return Err("No hex bytes provided.".into());
    }
    Ok(out)
}

pub fn to_hex_preview(bytes: &[u8], max_bytes: usize) -> String {
    let shown = bytes.len().min(max_bytes);
    let mut s = bytes[..shown]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > max_bytes {
        s.push_str(&format!(" ... (+{} bytes)", bytes.len() - max_bytes));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_commands() {
        let mut p = EscPos::new();
        p.init()
            .align(Align::Center)
            .bold(true)
            .line("OK")
            .cut(CutMode::PartialFeed, 0);
        assert_eq!(
            p.as_bytes(),
            &[
                0x1B, 0x40, 0x1B, 0x61, 0x01, 0x1B, 0x45, 0x01, b'O', b'K', b'\n', 0x1D, 0x56,
                0x42, 0x00
            ]
        );
    }

    #[test]
    fn test_paper_width_cols() {
        assert_eq!(PaperWidth::Mm58.cols_font_a(), 32);
        assert_eq!(PaperWidth::Mm58.cols_font_b(), 42);
        assert_eq!(PaperWidth::Mm80.cols_font_a(), 48);
        assert_eq!(PaperWidth::Mm80.cols_font_b(), 64);
    }

    #[test]
    fn test_format_pair_58_and_80() {
        assert_eq!(format_pair("TOTAL", "50.000", 32).len(), 32);
        assert_eq!(format_pair("TOTAL", "50.000", 48).len(), 48);
    }

    #[test]
    fn test_parse_hex() {
        let bytes = parse_hex_bytes("1B 40, 0x1D 0x56 4200").unwrap();
        assert_eq!(bytes, vec![0x1B, 0x40, 0x1D, 0x56, 0x42, 0x00]);
    }

    #[test]
    fn test_wrap_text() {
        let lines = wrap_text("Kopi Susu Gula Aren Spesial Dingin", 16);
        assert!(lines.iter().all(|l| l.chars().count() <= 16));
        assert!(lines.len() >= 2);
    }

    #[test]
    fn test_barcode_code128_header() {
        let mut p = EscPos::new();
        p.barcode_code128("ZEEP123", 60);
        let b = p.as_bytes();
        assert!(b.windows(5).any(|w| w == [0x1D, 0x6B, 73, 9, b'{']));
    }

    #[test]
    fn test_raster_gs_v0_packing() {
        // 8x1 row: 10100000 => 0xA0
        let pixels = vec![true, false, true, false, false, false, false, false];
        let encoded = raster::encode_gs_v0(8, 1, &pixels, 0);
        assert_eq!(encoded, vec![0x1D, 0x76, 0x30, 0x00, 1, 0, 1, 0, 0xA0]);
    }

    #[test]
    fn test_receipt_render_58_and_80() {
        let r = Receipt {
            title: "ZEEP CAFE".into(),
            subtitle_lines: vec!["Jl. Merdeka No. 1".into()],
            meta: vec![("No".into(), "INV-001".into())],
            items: vec![ReceiptItem::new(
                2,
                "Nasi Goreng Kampung Spesial Pedas",
                "44.000",
            )
            .with_note("less ice")],
            totals: vec![("Subtotal".into(), "44.000".into())],
            grand_total: Some(("TOTAL".into(), "Rp 44.000".into())),
            barcode: Some("INV-001".into()),
            qr: Some("https://github.com/zeep-print/zeep-print".into()),
            footer_lines: vec!["Terima kasih!".into()],
            ..Default::default()
        };
        let b58 = r.render(PaperWidth::Mm58, CutMode::PartialFeed);
        let b80 = r.render(PaperWidth::Mm80, CutMode::FullFeed);
        assert!(b58.windows(32).any(|w| w == [b'='; 32]));
        assert!(b80.windows(48).any(|w| w == [b'='; 48]));
        assert!(b58.ends_with(&[0x1D, 0x56, 0x42, 0x00]));
        assert!(b80.ends_with(&[0x1D, 0x56, 0x41, 0x00]));
    }
}
