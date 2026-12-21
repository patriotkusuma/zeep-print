//! Structured receipt renderer that adapts cleanly between 58mm (32 cols) and 80mm (48 cols).

use crate::{Align, CutMode, EscPos, PaperWidth, TextSize};

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ReceiptItem {
    #[cfg_attr(feature = "serde", serde(default = "default_qty"))]
    pub qty: u32,
    pub name: String,
    pub price: String,
    #[cfg_attr(feature = "serde", serde(default))]
    pub note: Option<String>,
}

#[cfg(feature = "serde")]
fn default_qty() -> u32 {
    1
}

impl ReceiptItem {
    pub fn new(qty: u32, name: impl Into<String>, price: impl Into<String>) -> Self {
        Self {
            qty,
            name: name.into(),
            price: price.into(),
            note: None,
        }
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Receipt {
    #[cfg_attr(feature = "serde", serde(default))]
    pub title: String,
    #[cfg_attr(feature = "serde", serde(default))]
    pub subtitle_lines: Vec<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub meta: Vec<(String, String)>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub items: Vec<ReceiptItem>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub totals: Vec<(String, String)>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub grand_total: Option<(String, String)>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub barcode: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub qr: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub footer_lines: Vec<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub feed_lines: u8,
    #[cfg_attr(feature = "serde", serde(default))]
    pub open_drawer: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub drawer_pin: u8,
    #[cfg_attr(feature = "serde", serde(default))]
    pub beep: bool,
}

impl Receipt {
    pub fn render(&self, width: PaperWidth, cut_mode: CutMode) -> Vec<u8> {
        let w = width.cols_font_a();
        let mut p = EscPos::new();
        p.init();

        if self.beep {
            p.beep(2, 2);
        }

        // Header
        p.align(Align::Center);
        if !self.title.trim().is_empty() {
            p.size(TextSize::DoubleBoth).bold(true);
            // Double-width halves usable columns per line.
            for line in wrap_text(self.title.trim(), (w / 2).max(1)) {
                p.line(&line);
            }
            p.size(TextSize::Normal).bold(false);
        }
        for sub in &self.subtitle_lines {
            for line in wrap_text(sub.trim(), w) {
                p.line(&line);
            }
        }
        p.rule('=', w);

        // Metadata
        p.align(Align::Left);
        if !self.meta.is_empty() {
            for (k, v) in &self.meta {
                p.row_pair(k, v, w);
            }
            p.rule('-', w);
        }

        // Items with word-wrap on long names
        for item in &self.items {
            let prefix = format!("{}x ", item.qty);
            let price_w = item.price.chars().count();
            let left_max = w.saturating_sub(price_w + 1).max(8);
            let name_lines = wrap_text(&format!("{prefix}{}", item.name.trim()), left_max);

            if let Some((first, rest)) = name_lines.split_first() {
                p.row_pair(first, &item.price, w);
                let indent = " ".repeat(prefix.len().min(4));
                for line in rest {
                    p.line(&format!("{indent}{line}"));
                }
            }
            if let Some(note) = &item.note {
                let indent = " ".repeat(prefix.len().min(4));
                for line in wrap_text(note.trim(), w.saturating_sub(indent.len()).max(8)) {
                    p.line(&format!("{indent}*{line}"));
                }
            }
        }

        // Totals
        if !self.totals.is_empty() || self.grand_total.is_some() {
            p.rule('-', w);
            for (k, v) in &self.totals {
                p.row_pair(k, v, w);
            }
            if let Some((label, amount)) = &self.grand_total {
                p.bold(true).row_pair(label, amount, w).bold(false);
            }
        }

        p.rule('=', w);

        // Barcode / QR
        p.align(Align::Center);
        if let Some(code) = &self.barcode {
            if !code.trim().is_empty() {
                p.barcode_code128(code.trim(), 56);
            }
        }
        if let Some(qr) = &self.qr {
            if !qr.trim().is_empty() {
                let mod_size = match width {
                    PaperWidth::Mm58 => 5,
                    PaperWidth::Mm80 => 6,
                };
                p.qr_code(qr.trim(), mod_size);
            }
        }

        // Footer
        for f in &self.footer_lines {
            for line in wrap_text(f.trim(), w) {
                p.line(&line);
            }
        }

        p.feed(if self.feed_lines == 0 { 3 } else { self.feed_lines });
        p.cut(cut_mode, 0);

        if self.open_drawer {
            p.kick_drawer_pin(if self.drawer_pin == 5 { 5 } else { 2 });
        }

        p.into_bytes()
    }
}

/// Word-wrap text into lines of at most `max_cols` characters.
pub fn wrap_text(text: &str, max_cols: usize) -> Vec<String> {
    let max_cols = max_cols.max(1);
    let mut lines = Vec::new();

    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let word_len = word.chars().count();
            let cur_len = current.chars().count();

            if current.is_empty() {
                if word_len <= max_cols {
                    current.push_str(word);
                } else {
                    // Hard-split single words longer than max_cols
                    let chars: Vec<char> = word.chars().collect();
                    for chunk in chars.chunks(max_cols) {
                        lines.push(chunk.iter().collect());
                    }
                }
            } else if cur_len + 1 + word_len <= max_cols {
                current.push(' ');
                current.push_str(word);
            } else {
                lines.push(std::mem::take(&mut current));
                if word_len <= max_cols {
                    current.push_str(word);
                } else {
                    let chars: Vec<char> = word.chars().collect();
                    for chunk in chars.chunks(max_cols) {
                        lines.push(chunk.iter().collect());
                    }
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        } else if paragraph.trim().is_empty() {
            lines.push(String::new());
        }
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
