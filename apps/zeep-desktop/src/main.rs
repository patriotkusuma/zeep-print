mod icons;
mod management;
mod theme;

use eframe::egui::{
    self, Color32, Margin, Pos2, Rect, RichText, Rounding, Sense, Shadow, Stroke, Vec2,
};
use icons::Icon;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use theme::Palette;
use zeep_agent::inventory::{self, Inventory};
use zeep_agent::relay_client::{run_relay_loop, RelayConfig, RelayStatus};
use zeep_escpos::{
    format_pair, to_hex_preview, Align, CutMode, EscPos, PaperWidth, Receipt, ReceiptItem, TextSize,
};
use zeep_profiles::ProfileCatalog;
use zeep_transport::DetectedPrinter;

const ICON_PNG: &[u8] = include_bytes!("../../../assets/zeep-icon-128.png");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Printers,
    QuickTest,
    Remote,
    ProfileExport,
}

struct LogEntry {
    ok: bool,
    title: String,
    detail: String,
    hex: String,
}

struct ZeepApp {
    dark_mode: bool,
    catalog: ProfileCatalog,
    printers: Vec<DetectedPrinter>,
    manager: management::Manager,
    selected_target: String,
    manual_tcp: String,
    tab: Tab,
    logo_texture: Option<egui::TextureHandle>,

    paper_width: PaperWidth,
    cut_mode: CutMode,
    drawer_pin: u8,
    store_name: String,
    custom_text: String,
    custom_bold: bool,
    custom_align: Align,
    qr_data: String,
    barcode_data: String,

    relay_url: String,
    pairing_token: String,
    device_alias: String,
    relay_stop: Option<Arc<AtomicBool>>,
    relay_status: Arc<Mutex<RelayStatus>>,

    profile_vendor: String,
    profile_model: String,

    logs: Vec<LogEntry>,
}

impl ZeepApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let dark_mode = false;
        theme::apply_palette(&cc.egui_ctx, &Palette::light());
        let logo_texture = load_logo_texture(&cc.egui_ctx);

        let catalog = ProfileCatalog::builtin();
        let mut manager = management::Manager::default();
        match Inventory::load() {
            Ok(cfg) => manager.config = cfg,
            Err(e) => manager.error = e,
        }
        let printers = manager.config.scan(&catalog);
        manager.selected = manager
            .config
            .default
            .clone()
            .or_else(|| printers.first().map(|p| p.id.clone()))
            .unwrap_or_default();
        let (selected_target, paper_width, vendor, model) =
            if let Some(first) = printers.iter().find(|p| p.id == manager.selected) {
                let w = if first.paper_width_mm >= 72 {
                    PaperWidth::Mm80
                } else {
                    PaperWidth::Mm58
                };
                let (v, m) = first
                    .matched_profile_id
                    .as_deref()
                    .and_then(|id| catalog.find_by_id(id))
                    .map(|p| (p.vendor.clone(), p.model.clone()))
                    .unwrap_or_else(|| ("Generic".into(), "Thermal USB".into()));
                (first.target.clone(), w, v, m)
            } else {
                (
                    String::new(),
                    PaperWidth::Mm58,
                    "Generic".into(),
                    "Thermal USB".into(),
                )
            };

        let (saved_url, saved_token, saved_alias) = load_relay_config();
        let mut app = Self {
            dark_mode,
            catalog,
            printers,
            manager,
            selected_target,
            manual_tcp: "tcp://192.168.1.50:9100".into(),
            tab: Tab::Printers,
            logo_texture,
            paper_width,
            cut_mode: CutMode::PartialFeed,
            drawer_pin: 2,
            store_name: "TOKO MAJU JAYA".into(),
            custom_text: "Halo dari zeep!\nCetak langsung tanpa dialog browser.".into(),
            custom_bold: false,
            custom_align: Align::Left,
            qr_data: "https://github.com/zeep-print/zeep-print".into(),
            barcode_data: "ZEEP-2026".into(),
            relay_url: saved_url,
            pairing_token: saved_token,
            device_alias: saved_alias,
            relay_stop: None,
            relay_status: Arc::new(Mutex::new(RelayStatus {
                connected: false,
                state_label: "Disconnected".into(),
                last_event: "Belum terhubung ke zeep-relay.".into(),
                jobs_printed: 0,
            })),
            profile_vendor: vendor,
            profile_model: model,
            logs: Vec::new(),
        };
        let count = app.printers.len();
        app.push_log(
            true,
            "Siap",
            if count > 0 {
                format!("{count} printer terdaftar")
            } else {
                "Belum ada printer USB terdeteksi — bisa pakai LAN TCP 9100".into()
            },
            String::new(),
        );
        app
    }

    fn palette(&self) -> Palette {
        if self.dark_mode {
            Palette::dark()
        } else {
            Palette::light()
        }
    }

    fn refresh_printers(&mut self) {
        self.scan();
        let n = self.printers.len();
        self.push_log(
            true,
            "Scan",
            format!("{n} printer terdeteksi"),
            String::new(),
        );
    }

    fn send_bytes(&mut self, label: &str, bytes: &[u8]) {
        let hex = to_hex_preview(bytes, 24);
        match inventory::send(&self.manager.selected, &self.selected_target, bytes) {
            Ok(n) => self.push_log(
                true,
                label,
                format!("Terkirim {n} byte ke {}", self.selected_target),
                hex,
            ),
            Err(e) => self.push_log(false, label, e, hex),
        }
    }

    fn push_log(&mut self, ok: bool, title: impl Into<String>, detail: String, hex: String) {
        self.logs.insert(
            0,
            LogEntry {
                ok,
                title: title.into(),
                detail,
                hex,
            },
        );
        self.logs.truncate(15);
    }

    fn build_toml(&self) -> String {
        let id = format!(
            "{}-{}-{}mm",
            self.profile_vendor.trim(),
            self.profile_model.trim(),
            self.paper_width.mm()
        )
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();

        EscPos::export_profile_toml(
            &id,
            self.profile_vendor.trim(),
            self.profile_model.trim(),
            self.paper_width,
            self.cut_mode,
            self.drawer_pin,
        )
    }

    fn active_printer_name(&self) -> String {
        self.printers
            .iter()
            .find(|p| p.target == self.selected_target)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| self.selected_target.clone())
    }
}

impl eframe::App for ZeepApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let p = self.palette();

        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if self
            .manager
            .next_scan
            .map_or(true, |due| std::time::Instant::now() >= due)
        {
            self.scan();
        }
        // Sidebar
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(228.0_f32)
            .frame(
                egui::Frame::none()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(Margin::symmetric(14.0_f32, 18.0_f32)),
            )
            .show(ctx, |ui| {
                // Brand header
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0_f32;
                    if let Some(tex) = &self.logo_texture {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::splat(36.0_f32))
                                .rounding(Rounding::same(9.0_f32)),
                        );
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0_f32;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0_f32;
                            ui.label(theme::semibold("zeep", 21.0_f32, p.text));
                            ui.label(theme::semibold(".", 21.0_f32, p.accent));
                        });
                        ui.label(
                            RichText::new("Native Print Agent")
                                .size(11.0_f32)
                                .color(p.text_muted),
                        );
                    });
                });

                ui.add_space(22.0_f32);
                theme::section_label(ui, &p, "Menu");
                ui.add_space(2.0_f32);
                nav_item(
                    ui,
                    &p,
                    &mut self.tab,
                    Tab::Printers,
                    Icon::Printer,
                    "Printers",
                );
                nav_item(
                    ui,
                    &p,
                    &mut self.tab,
                    Tab::QuickTest,
                    Icon::Sliders,
                    "Test & Preview",
                );
                nav_item(
                    ui,
                    &p,
                    &mut self.tab,
                    Tab::Remote,
                    Icon::Cloud,
                    "Remote Pairing",
                );
                nav_item(
                    ui,
                    &p,
                    &mut self.tab,
                    Tab::ProfileExport,
                    Icon::Code,
                    "Profile TOML",
                );

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    // Theme toggle button
                    let (icon, label) = if self.dark_mode {
                        (Icon::Sun, "Mode Terang")
                    } else {
                        (Icon::Moon, "Mode Gelap")
                    };
                    let resp = ui
                        .allocate_response(
                            Vec2::new(ui.available_width(), 34.0_f32),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let bg = if resp.hovered() {
                        p.surface_hover
                    } else {
                        p.surface_subtle
                    };
                    ui.painter().rect(
                        resp.rect,
                        Rounding::same(8.0_f32),
                        bg,
                        Stroke::new(1.0_f32, p.border),
                    );
                    let icon_rect = Rect::from_center_size(
                        Pos2::new(resp.rect.min.x + 18.0_f32, resp.rect.center().y),
                        Vec2::splat(16.0_f32),
                    );
                    icons::paint_in_rect(ui.painter(), icon_rect, icon, p.text_secondary);
                    ui.painter().text(
                        Pos2::new(resp.rect.min.x + 34.0_f32, resp.rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::new(
                            12.5_f32,
                            egui::FontFamily::Name(theme::FONT_SEMIBOLD.into()),
                        ),
                        p.text_secondary,
                    );
                    if resp.clicked() {
                        self.dark_mode = !self.dark_mode;
                        let new_p = self.palette();
                        theme::apply_palette(ctx, &new_p);
                    }

                    ui.add_space(10.0_f32);
                    // Active printer summary chip (render top-down inside bottom_up parent)
                    p.subtle_box().show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 4.0_f32;
                            ui.horizontal(|ui| {
                                theme::status_dot(
                                    ui,
                                    if self.selected_target.is_empty() {
                                        p.text_muted
                                    } else {
                                        p.ok
                                    },
                                    8.0_f32,
                                );
                                ui.label(theme::semibold("Target Aktif", 11.0_f32, p.text_muted));
                            });
                            ui.label(
                                RichText::new(if self.selected_target.is_empty() {
                                    "Tidak tersedia"
                                } else {
                                    &self.selected_target
                                })
                                .monospace()
                                .size(11.5_f32)
                                .color(p.text),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{}mm · {}",
                                    self.paper_width.mm(),
                                    self.cut_mode.as_str()
                                ))
                                .size(11.0_f32)
                                .color(p.text_muted),
                            );
                        });
                    });
                });
            });

        // Bottom activity bar
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(44.0_f32)
            .frame(
                egui::Frame::none()
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(Margin::symmetric(20.0_f32, 0.0_f32)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(latest) = self.logs.first() {
                        let (icon, color) = if latest.ok {
                            (Icon::Check, p.ok_text)
                        } else {
                            (Icon::Alert, p.err_text)
                        };
                        icons::paint(ui, icon, 14.0_f32, color);
                        ui.label(theme::semibold(&latest.title, 12.0_f32, color));
                        ui.label(
                            RichText::new(&latest.detail)
                                .size(12.0_f32)
                                .color(p.text_secondary),
                        );
                        if !latest.hex.is_empty() {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(&latest.hex)
                                            .monospace()
                                            .size(10.5_f32)
                                            .color(p.text_muted),
                                    );
                                },
                            );
                        }
                    }
                });
            });

        // Main content
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(p.bg_canvas)
                    .inner_margin(Margin::symmetric(28.0_f32, 24.0_f32)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                    Tab::Printers => self.view_printers(ui, &p),
                    Tab::QuickTest => self.view_quick_test(ui, &p),
                    Tab::Remote => self.view_remote(ui, &p),
                    Tab::ProfileExport => self.view_profile_export(ui, &p),
                });
            });
    }
}

impl ZeepApp {
    fn view_printers(&mut self, ui: &mut egui::Ui, p: &Palette) {
        // Page header
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0_f32;
                ui.label(theme::semibold("Printers", 24.0_f32, p.text));
                ui.label(
                    RichText::new("USB, serial dan spooler dipindai tiap 3 detik. Tambahkan LAN secara manual.")
                        .size(13.0_f32)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, p, Icon::Refresh, "Scan Ulang", true).clicked() {
                    self.refresh_printers();
                }
            });
        });

        ui.add_space(16.0_f32);

        // 3 compact summary stat cards
        ui.columns(3, |cols| {
            stat_card(
                &mut cols[0],
                p,
                "Printer terdaftar",
                &self.printers.len().to_string(),
                "USB / Serial / Spooler / LAN",
            );
            stat_card(
                &mut cols[1],
                p,
                "Lebar Kertas Aktif",
                &format!("{}mm", self.paper_width.mm()),
                &format!("{} kolom Font A", self.paper_width.cols_font_a()),
            );
            stat_card(
                &mut cols[2],
                p,
                "Mode Potong",
                self.cut_mode.as_str(),
                &format!("Drawer Pin {}", self.drawer_pin),
            );
        });

        ui.add_space(18.0_f32);
        theme::section_label(ui, p, "Daftar printer");
        ui.add_space(4.0_f32);

        if self.printers.is_empty() {
            p.card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(12.0_f32);
                    icons::paint(ui, Icon::Printer, 32.0_f32, p.text_muted);
                    ui.add_space(8.0_f32);
                    ui.label(theme::semibold(
                        "Belum ada printer lokal terdeteksi",
                        14.5_f32,
                        p.text,
                    ));
                    ui.label(
                        RichText::new("Colokkan kabel USB printer atau tambahkan IP LAN di bawah.")
                            .size(12.5_f32)
                            .color(p.text_muted),
                    );
                    ui.add_space(12.0_f32);
                });
            });
        } else {
            self.filter_group(ui);
            let printers = self.printers.clone();
            for pr in printers {
                if !self.group_visible(&pr.id) {
                    continue;
                }
                let selected = self.manager.selected == pr.id && self.selected_target == pr.target;
                let frame = if selected {
                    p.card_selected_frame()
                } else {
                    p.card_frame()
                };
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Icon tile
                        let (tile_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(44.0_f32), Sense::hover());
                        ui.painter().rect(
                            tile_rect,
                            Rounding::same(10.0_f32),
                            if selected {
                                p.accent_soft
                            } else {
                                p.surface_subtle
                            },
                            Stroke::new(1.0_f32, if selected { p.accent_border } else { p.border }),
                        );
                        icons::paint_in_rect(
                            ui.painter(),
                            tile_rect.shrink(10.0_f32),
                            Icon::Printer,
                            if selected { p.accent } else { p.text_secondary },
                        );

                        ui.add_space(6.0_f32);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0_f32;
                            ui.horizontal(|ui| {
                                ui.label(theme::semibold(&pr.name, 14.5_f32, p.text));
                                theme::pill(
                                    ui,
                                    &format!("{}mm", pr.paper_width_mm),
                                    p.accent_soft,
                                    p.accent_border,
                                    p.accent_text,
                                );
                                theme::pill(
                                    ui,
                                    pr.kind.as_str(),
                                    p.ok_soft,
                                    p.ok_border,
                                    p.ok_text,
                                );
                            });
                            let group = self
                                .manager
                                .config
                                .settings
                                .get(&pr.id)
                                .map(|s| s.group.trim())
                                .unwrap_or("");
                            let main = self.manager.config.default.as_ref() == Some(&pr.id);
                            if main || !group.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "{}{}",
                                        if main { "Utama  " } else { "" },
                                        group
                                    ))
                                    .size(12.)
                                    .color(p.accent_text),
                                );
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{}   ·   profile: {}",
                                    pr.target,
                                    pr.matched_profile_id.as_deref().unwrap_or("generic")
                                ))
                                .monospace()
                                .size(11.5_f32)
                                .color(p.text_muted),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if selected {
                                if theme::primary_button(ui, p, "Cetak Test").clicked() {
                                    let bytes = EscPos::build_test_receipt(
                                        &self.store_name,
                                        self.paper_width,
                                        self.cut_mode != CutMode::None,
                                        self.cut_mode,
                                    );
                                    self.send_bytes("Test Struk", &bytes);
                                }
                            } else if theme::secondary_button(ui, p, "Pilih").clicked() {
                                self.manager.selected = pr.id.clone();
                                self.selected_target = pr.target.clone();
                                self.paper_width = if pr.paper_width_mm >= 72 {
                                    PaperWidth::Mm80
                                } else {
                                    PaperWidth::Mm58
                                };
                            }
                        });
                    });
                });
                ui.add_space(6.0_f32);
            }
        }

        ui.add_space(12.0_f32);
        theme::section_label(ui, p, "Printer Jaringan (LAN / Wi-Fi)");
        ui.add_space(4.0_f32);
        p.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::semibold("Koneksi Raw TCP Port 9100", 13.5_f32, p.text));
            ui.label(
                RichText::new("Masukkan alamat IP printer thermal jaringan untuk langsung mencetak tanpa driver.")
                    .size(12.0_f32)
                    .color(p.text_muted),
            );
            ui.add_space(4.0_f32);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.manual_tcp)
                        .desired_width(300.0_f32)
                        .margin(Margin::symmetric(10.0_f32, 8.0_f32))
                        .hint_text("tcp://192.168.1.50:9100"),
                );
                if theme::secondary_button(ui,p,"Simpan & pilih").clicked(){self.add_lan();}
            });
        });
        self.management(ui, p);
    }

    fn view_quick_test(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0_f32;
                ui.label(theme::semibold("Test & Preview", 24.0_f32, p.text));
                ui.label(
                    RichText::new(format!("Target: {}", self.active_printer_name()))
                        .size(13.0_f32)
                        .color(p.text_muted),
                );
            });
        });
        ui.add_space(16.0_f32);

        ui.columns(2, |cols| {
            // Left controls
            cols[0].vertical(|ui| {
                p.card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::section_label(ui, p, "Konfigurasi Kertas");
                    ui.add_space(4.0_f32);

                    theme::field_label(ui, p, "Nama Toko");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.store_name)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10.0_f32, 8.0_f32)),
                    );

                    ui.add_space(4.0_f32);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            theme::field_label(ui, p, "Lebar Kertas");
                            ui.horizontal(|ui| {
                                seg_option(ui, p, &mut self.paper_width, PaperWidth::Mm58, "58mm");
                                seg_option(ui, p, &mut self.paper_width, PaperWidth::Mm80, "80mm");
                            });
                        });
                        ui.add_space(14.0_f32);
                        ui.vertical(|ui| {
                            theme::field_label(ui, p, "Cash Drawer");
                            ui.horizontal(|ui| {
                                seg_option(ui, p, &mut self.drawer_pin, 2, "Pin 2");
                                seg_option(ui, p, &mut self.drawer_pin, 5, "Pin 5");
                            });
                        });
                    });

                    ui.add_space(4.0_f32);
                    theme::field_label(ui, p, "Mode Auto-Cut");
                    egui::ComboBox::from_id_salt("cut_mode_combo")
                        .width(ui.available_width())
                        .selected_text(self.cut_mode.as_str())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cut_mode, CutMode::PartialFeed, "partial_feed (GS V 66)");
                            ui.selectable_value(&mut self.cut_mode, CutMode::FullFeed, "full_feed (GS V 65)");
                            ui.selectable_value(&mut self.cut_mode, CutMode::PartialDirect, "partial_direct (GS V 1)");
                            ui.selectable_value(&mut self.cut_mode, CutMode::FullDirect, "full_direct (GS V 0)");
                            ui.selectable_value(&mut self.cut_mode, CutMode::None, "none (Sobek Manual)");
                        });

                    ui.add_space(10.0_f32);
                    if theme::primary_button_full(ui, p, "Cetak Test Struk Sekarang", 40.0_f32).clicked() {
                        let r = Receipt {
                            title: self.store_name.clone(),
                            subtitle_lines: vec!["zeep - Native ESC/POS".into()],
                            items: vec![
                                ReceiptItem::new(1, "Kopi Susu", "18.000"),
                                ReceiptItem::new(2, "Roti Bakar", "24.000"),
                                ReceiptItem::new(1, "Es Teh Manis", "8.000"),
                            ],
                            grand_total: Some(("TOTAL".into(), "Rp 50.000".into())),
                            qr: Some(self.qr_data.clone()),
                            footer_lines: vec!["Powered by zeep (Rust)".into()],
                            ..Default::default()
                        };
                        let bytes = r.render(self.paper_width, self.cut_mode);
                        self.send_bytes("Test Struk", &bytes);
                    }

                    ui.add_space(6.0_f32);
                    ui.horizontal_wrapped(|ui| {
                        if icon_button(ui, p, Icon::Cut, "Auto-Cut", false).clicked() {
                            let mut buf = EscPos::new();
                            buf.feed(3).cut(self.cut_mode, 0);
                            self.send_bytes("Auto-Cut", buf.as_bytes());
                        }
                        if icon_button(ui, p, Icon::ArrowUp, "Feed 3", false).clicked() {
                            let mut buf = EscPos::new();
                            buf.feed(3);
                            self.send_bytes("Feed", buf.as_bytes());
                        }
                        if icon_button(ui, p, Icon::Bell, "Beep", false).clicked() {
                            let mut buf = EscPos::new();
                            buf.beep(2, 2);
                            self.send_bytes("Beep", buf.as_bytes());
                        }
                        if icon_button(ui, p, Icon::Drawer, "Drawer", false).clicked() {
                            let mut buf = EscPos::new();
                            buf.kick_drawer_pin(self.drawer_pin);
                            self.send_bytes("Drawer", buf.as_bytes());
                        }
                    });
                });

                ui.add_space(12.0_f32);
                p.card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::section_label(ui, p, "Teks & Kode");
                    ui.add_space(4.0_f32);
                    ui.add(
                        egui::TextEdit::multiline(&mut self.custom_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10.0_f32, 8.0_f32)),
                    );
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.custom_bold, "Bold");
                        seg_option(ui, p, &mut self.custom_align, Align::Left, "Kiri");
                        seg_option(ui, p, &mut self.custom_align, Align::Center, "Tengah");
                        seg_option(ui, p, &mut self.custom_align, Align::Right, "Kanan");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::secondary_button(ui, p, "Cetak Teks").clicked() {
                                let mut buf = EscPos::new();
                                buf.init()
                                    .align(self.custom_align)
                                    .size(TextSize::Normal)
                                    .bold(self.custom_bold)
                                    .line(&self.custom_text)
                                    .bold(false)
                                    .feed(3)
                                    .cut(self.cut_mode, 0);
                                self.send_bytes("Teks Kustom", buf.as_bytes());
                            }
                        });
                    });

                    ui.add_space(4.0_f32);
                    ui.separator();
                    ui.add_space(2.0_f32);
                    ui.horizontal(|ui| {
                        icons::paint(ui, Icon::Barcode, 16.0_f32, p.text_muted);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.barcode_data)
                                .desired_width(ui.available_width() - 110.0_f32)
                                .margin(Margin::symmetric(10.0_f32, 7.0_f32)),
                        );
                        if theme::secondary_button(ui, p, "CODE128").clicked() {
                            let mut buf = EscPos::new();
                            buf.init()
                                .align(Align::Center)
                                .barcode_code128(&self.barcode_data, 56)
                                .feed(3)
                                .cut(self.cut_mode, 0);
                            self.send_bytes("Barcode", buf.as_bytes());
                        }
                    });
                    ui.horizontal(|ui| {
                        icons::paint(ui, Icon::Qr, 16.0_f32, p.text_muted);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.qr_data)
                                .desired_width(ui.available_width() - 110.0_f32)
                                .margin(Margin::symmetric(10.0_f32, 7.0_f32)),
                        );
                        if theme::secondary_button(ui, p, "Cetak QR").clicked() {
                            let mut buf = EscPos::new();
                            buf.init()
                                .align(Align::Center)
                                .qr_code(&self.qr_data, 5)
                                .line(&self.qr_data)
                                .feed(3)
                                .cut(self.cut_mode, 0);
                            self.send_bytes("QR Code", buf.as_bytes());
                        }
                    });
                });
            });

            // Right: realistic thermal receipt preview
            cols[1].vertical(|ui| {
                p.card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::section_label(ui, p, "Preview Struk");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            theme::pill(
                                ui,
                                &format!("{}mm · {} col", self.paper_width.mm(), self.paper_width.cols_font_a()),
                                p.accent_soft,
                                p.accent_border,
                                p.accent_text,
                            );
                        });
                    });
                    ui.add_space(12.0_f32);
                    ui.vertical_centered(|ui| {
                        draw_receipt_preview(ui, p, &self.store_name, self.paper_width, self.cut_mode);
                    });
                    ui.add_space(8.0_f32);
                });
            });
        });
    }

    fn start_relay(&mut self) {
        self.stop_relay();
        save_relay_config(&self.relay_url, &self.pairing_token, &self.device_alias);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let status_clone = Arc::clone(&self.relay_status);
        let cfg = RelayConfig {
            ws_url: self.relay_url.trim().to_string(),
            alias: self.device_alias.trim().to_string(),
            token: {
                let t = self.pairing_token.trim();
                if t.is_empty() { None } else { Some(t.to_string()) }
            },
        };
        std::thread::spawn(move || run_relay_loop(cfg, stop_clone, status_clone));
        self.relay_stop = Some(stop);
        self.push_log(
            true,
            "Relay",
            format!("Menghubungkan ke {}...", self.relay_url),
            String::new(),
        );
    }

    fn stop_relay(&mut self) {
        if let Some(flag) = self.relay_stop.take() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn view_remote(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let status = self.relay_status.lock().map(|s| s.clone()).unwrap_or_default();
        let is_running = self.relay_stop.is_some();

        ui.label(theme::semibold("Remote Pairing", 24.0_f32, p.text));
        ui.label(
            RichText::new("Hubungkan desktop agent ini ke server zeep-relay (mendukung ws:// dan wss://).")
                .size(13.0_f32)
                .color(p.text_muted),
        );
        ui.add_space(16.0_f32);

        p.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(theme::semibold("Status Koneksi", 14.0_f32, p.text));
                if status.connected {
                    theme::pill(ui, "Online · Connected", p.ok_soft, p.ok_border, p.ok_text);
                } else {
                    theme::pill(ui, &status.state_label, p.surface_subtle, p.border_strong, p.text_secondary);
                }
            });
            ui.label(
                RichText::new(format!(
                    "{}   ·   Remote job tercetak: {}",
                    status.last_event, status.jobs_printed
                ))
                .size(12.0_f32)
                .color(p.text_muted),
            );
            ui.add_space(12.0_f32);

            theme::field_label(ui, p, "Relay WebSocket URL");
            ui.add(
                egui::TextEdit::singleline(&mut self.relay_url)
                    .desired_width(460.0_f32)
                    .margin(Margin::symmetric(10.0_f32, 9.0_f32))
                    .hint_text("ws://127.0.0.1:9090/v1/ws atau wss://print.example.com/v1/ws"),
            );

            ui.add_space(6.0_f32);
            theme::field_label(ui, p, "API Key / Token (opsional)");
            ui.add(
                egui::TextEdit::singleline(&mut self.pairing_token)
                    .password(true)
                    .desired_width(460.0_f32)
                    .margin(Margin::symmetric(10.0_f32, 9.0_f32))
                    .hint_text("Sesuai ZEEP_API_KEY di zeep-relay"),
            );

            ui.add_space(6.0_f32);
            theme::field_label(ui, p, "Nama / Alias Komputer Kasir");
            ui.add(
                egui::TextEdit::singleline(&mut self.device_alias)
                    .desired_width(460.0_f32)
                    .margin(Margin::symmetric(10.0_f32, 9.0_f32)),
            );

            ui.add_space(12.0_f32);
            ui.horizontal(|ui| {
                if theme::primary_button(
                    ui,
                    p,
                    if is_running { "Reconnect ke Relay" } else { "Simpan & Hubungkan" },
                )
                .clicked()
                {
                    self.start_relay();
                }
                if is_running && theme::secondary_button(ui, p, "Putuskan").clicked() {
                    self.stop_relay();
                    self.push_log(true, "Relay", "Koneksi dihentikan.".into(), String::new());
                }
            });
        });

        if is_running {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(750));
        }
    }

    fn view_profile_export(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0_f32;
                ui.label(theme::semibold("Profile TOML", 24.0_f32, p.text));
                ui.label(
                    RichText::new("Bagikan konfigurasi printer yang sudah teruji ke katalog open-source profiles/.")
                        .size(13.0_f32)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, p, Icon::Copy, "Copy TOML", true).clicked() {
                    ui.ctx().copy_text(self.build_toml());
                    self.push_log(true, "Profile", "TOML disalin ke clipboard".into(), String::new());
                }
            });
        });
        ui.add_space(16.0_f32);

        p.card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    theme::field_label(ui, p, "Vendor / Merek");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.profile_vendor)
                            .desired_width(220.0_f32)
                            .margin(Margin::symmetric(10.0_f32, 8.0_f32)),
                    );
                });
                ui.vertical(|ui| {
                    theme::field_label(ui, p, "Model Printer");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.profile_model)
                            .desired_width(280.0_f32)
                            .margin(Margin::symmetric(10.0_f32, 8.0_f32)),
                    );
                });
            });
            ui.add_space(10.0_f32);
            let toml = self.build_toml();
            p.subtle_box().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(toml)
                            .monospace()
                            .size(12.0_f32)
                            .color(p.text_secondary),
                    )
                    .selectable(true),
                );
            });
        });
    }
}

fn nav_item(ui: &mut egui::Ui, p: &Palette, current: &mut Tab, target: Tab, icon: Icon, label: &str) {
    let active = *current == target;
    let resp = ui
        .allocate_response(Vec2::new(ui.available_width(), 38.0_f32), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    let bg = if active {
        p.accent_soft
    } else if resp.hovered() {
        p.surface_hover
    } else {
        Color32::TRANSPARENT
    };
    let fg = if active { p.accent_text } else { p.text_secondary };

    ui.painter().rect_filled(resp.rect, Rounding::same(8.0_f32), bg);
    if active {
        let bar = Rect::from_min_max(
            Pos2::new(resp.rect.min.x, resp.rect.min.y + 8.0_f32),
            Pos2::new(resp.rect.min.x + 3.0_f32, resp.rect.max.y - 8.0_f32),
        );
        ui.painter().rect_filled(bar, Rounding::same(2.0_f32), p.accent);
    }

    let icon_rect = Rect::from_center_size(
        Pos2::new(resp.rect.min.x + 22.0_f32, resp.rect.center().y),
        Vec2::splat(16.0_f32),
    );
    icons::paint_in_rect(ui.painter(), icon_rect, icon, fg);
    ui.painter().text(
        Pos2::new(resp.rect.min.x + 40.0_f32, resp.rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(13.5_f32, egui::FontFamily::Name(theme::FONT_SEMIBOLD.into())),
        fg,
    );

    if resp.clicked() {
        *current = target;
    }
}

fn icon_button(ui: &mut egui::Ui, p: &Palette, icon: Icon, label: &str, primary: bool) -> egui::Response {
    let text_width = label.chars().count() as f32 * 7.2_f32;
    let w = (44.0_f32 + text_width).max(86.0_f32);
    let resp = ui
        .allocate_response(Vec2::new(w, 34.0_f32), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    let (bg, border, fg) = if primary {
        (
            if resp.hovered() { p.accent_hover } else { p.accent },
            p.accent,
            Color32::WHITE,
        )
    } else {
        (
            if resp.hovered() { p.surface_hover } else { p.surface },
            if resp.hovered() { p.accent } else { p.border_strong },
            p.text_secondary,
        )
    };
    ui.painter()
        .rect(resp.rect, Rounding::same(8.0_f32), bg, Stroke::new(1.0_f32, border));

    let icon_rect = Rect::from_center_size(
        Pos2::new(resp.rect.min.x + 19.0_f32, resp.rect.center().y),
        Vec2::splat(14.0_f32),
    );
    icons::paint_in_rect(ui.painter(), icon_rect, icon, fg);
    ui.painter().text(
        Pos2::new(resp.rect.min.x + 33.0_f32, resp.rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(12.5_f32, egui::FontFamily::Name(theme::FONT_SEMIBOLD.into())),
        fg,
    );
    resp
}

fn stat_card(ui: &mut egui::Ui, p: &Palette, title: &str, value: &str, sub: &str) {
    p.card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0_f32;
        ui.label(RichText::new(title).size(11.5_f32).color(p.text_muted));
        ui.label(theme::semibold(value, 20.0_f32, p.text));
        ui.label(RichText::new(sub).size(11.0_f32).color(p.text_muted));
    });
}

fn seg_option<T: PartialEq>(ui: &mut egui::Ui, p: &Palette, val: &mut T, target: T, label: &str) {
    let active = *val == target;
    let btn = egui::Button::new(theme::semibold(
        label,
        12.0_f32,
        if active { p.accent_text } else { p.text_secondary },
    ))
    .fill(if active { p.accent_soft } else { p.surface_subtle })
    .stroke(Stroke::new(1.0_f32, if active { p.accent_border } else { p.border }))
    .rounding(Rounding::same(7.0_f32))
    .min_size(Vec2::new(0.0_f32, 30.0_f32));
    if ui
        .add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *val = target;
    }
}

fn draw_receipt_preview(
    ui: &mut egui::Ui,
    p: &Palette,
    store_name: &str,
    width: PaperWidth,
    cut_mode: CutMode,
) {
    let cols = width.cols_font_a();
    let paper_w = match width {
        PaperWidth::Mm58 => 260.0_f32,
        PaperWidth::Mm80 => 352.0_f32,
    };
    let title = if store_name.trim().is_empty() {
        "ZEEP TEST"
    } else {
        store_name.trim()
    };

    let frame_resp = egui::Frame::none()
        .fill(p.paper_bg)
        .stroke(Stroke::new(1.0_f32, p.paper_border))
        .rounding(Rounding {
            nw: 4.0_f32,
            ne: 4.0_f32,
            sw: 0.0_f32,
            se: 0.0_f32,
        })
        .inner_margin(Margin::symmetric(16.0_f32, 18.0_f32))
        .shadow(Shadow {
            offset: Vec2::new(0.0_f32, 6.0_f32),
            blur: 18.0_f32,
            spread: 0.0_f32,
            color: Color32::from_rgba_unmultiplied(0x0F, 0x17, 0x2A, 0x18),
        })
        .show(ui, |ui| {
            ui.set_width(paper_w - 32.0_f32);
            ui.vertical_centered(|ui| {
                ui.label(theme::semibold(&title.to_ascii_uppercase(), 15.0_f32, p.paper_ink));
                ui.label(
                    RichText::new("zeep — Native ESC/POS")
                        .monospace()
                        .size(10.5_f32)
                        .color(Color32::from_rgb(0x47, 0x55, 0x69)),
                );
                ui.label(
                    RichText::new(format!("{}mm ({cols} col)", width.mm()))
                        .monospace()
                        .size(10.0_f32)
                        .color(Color32::from_rgb(0x64, 0x74, 0x8B)),
                );
            });
            ui.add_space(6.0_f32);
            ui.label(RichText::new("=".repeat(cols)).monospace().size(10.5_f32).color(p.paper_ink));
            for (l, r) in [
                ("1x Kopi Susu", "18.000"),
                ("2x Roti Bakar", "24.000"),
                ("1x Es Teh Manis", "8.000"),
            ] {
                ui.label(RichText::new(format_pair(l, r, cols)).monospace().size(10.5_f32).color(p.paper_ink));
            }
            ui.label(RichText::new("-".repeat(cols)).monospace().size(10.5_f32).color(p.paper_ink));
            ui.label(
                RichText::new(format_pair("TOTAL", "Rp 50.000", cols))
                    .monospace()
                    .strong()
                    .size(11.0_f32)
                    .color(p.paper_ink),
            );
            ui.label(RichText::new("=".repeat(cols)).monospace().size(10.5_f32).color(p.paper_ink));
            ui.add_space(6.0_f32);
            // Faux mini QR block drawn with crisp vector squares
            ui.vertical_centered(|ui| {
                let qr_size = 56.0_f32;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(qr_size), Sense::hover());
                let pattern = [
                    0b1110111, 0b1010101, 0b1110111, 0b0001000, 0b1110101, 0b1011010, 0b1110111,
                ];
                let cell = qr_size / 7.0_f32;
                for (r, row) in pattern.iter().enumerate() {
                    for c in 0..7 {
                        if (row >> (6 - c)) & 1 == 1 {
                            let cr = Rect::from_min_size(
                                Pos2::new(rect.min.x + c as f32 * cell, rect.min.y + r as f32 * cell),
                                Vec2::splat(cell),
                            );
                            ui.painter().rect_filled(cr, Rounding::ZERO, p.paper_ink);
                        }
                    }
                }
                ui.add_space(6.0_f32);
                ui.label(
                    RichText::new(format!("auto-cut: {}", cut_mode.as_str()))
                        .monospace()
                        .size(9.5_f32)
                        .color(Color32::from_rgb(0x64, 0x74, 0x8B)),
                );
            });
        });

    // Serrated zig-zag auto-cut bottom edge
    let r = frame_resp.response.rect;
    let teeth = 16usize;
    let tw = r.width() / teeth as f32;
    for i in 0..teeth {
        let x0 = r.min.x + i as f32 * tw;
        let p0 = Pos2::new(x0, r.max.y - 0.5_f32);
        let tip = Pos2::new(x0 + tw * 0.5_f32, r.max.y + 6.5_f32);
        let p1 = Pos2::new(x0 + tw, r.max.y - 0.5_f32);
        ui.painter().add(egui::Shape::convex_polygon(vec![p0, tip, p1], p.paper_bg, Stroke::NONE));
        ui.painter().line_segment([p0, tip], Stroke::new(1.0_f32, p.paper_border));
        ui.painter().line_segment([tip, p1], Stroke::new(1.0_f32, p.paper_border));
    }
    ui.add_space(10.0_f32);
}

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("zeep-logo", color_image, egui::TextureOptions::LINEAR))
}

fn config_file_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(target_os = "windows"))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("zeep").join("config.json")
}

fn load_relay_config() -> (String, String, String) {
    let default = (
        "ws://127.0.0.1:9090/v1/ws".to_string(),
        String::new(),
        "kasir-utama".to_string(),
    );
    let Ok(raw) = std::fs::read_to_string(config_file_path()) else {
        return default;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return default;
    };
    (
        v.get("relay_url")
            .and_then(|s| s.as_str())
            .unwrap_or(&default.0)
            .to_string(),
        v.get("pairing_token")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        v.get("device_alias")
            .and_then(|s| s.as_str())
            .unwrap_or(&default.2)
            .to_string(),
    )
}

fn save_relay_config(url: &str, token: &str, alias: &str) {
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::json!({
        "relay_url": url.trim(),
        "pairing_token": token.trim(),
        "device_alias": alias.trim(),
    });
    let _ = std::fs::write(path, serde_json::to_string_pretty(&json).unwrap_or_default());
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("zeep — Remote Native Thermal Printing")
        .with_inner_size([1060.0_f32, 700.0_f32])
        .with_min_inner_size([880.0_f32, 580.0_f32]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "zeep",
        options,
        Box::new(|cc| Ok(Box::new(ZeepApp::new(cc)))),
    )
}
