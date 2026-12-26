use super::*;
use std::time::{Duration, Instant};
use zeep_agent::inventory::{self, Inventory, Settings};
use zeep_transport::TransportKind;

#[derive(Default)]
pub(super) struct Manager {
    pub selected: String,
    pub config: Inventory,
    pub error: String,
    pub next_scan: Option<Instant>,
    transfer: String,
    results: Arc<Mutex<std::collections::BTreeMap<String, String>>>,
    filter: String,
}

impl Manager {
    fn probe(&self, id: String, target: String, status: bool) {
        let results = self.results.clone();
        results
            .lock()
            .unwrap()
            .insert(id.clone(), "Memeriksa…".into());
        std::thread::spawn(move || {
            let output = if status {
                match inventory::status(&target) {
                    Ok((cover, paper)) => format!(
                        "Penutup {} · Kertas {}",
                        if cover { "terbuka" } else { "tertutup" },
                        if paper { "habis" } else { "tersedia" }
                    ),
                    Err(e) => format!("Status sensor tidak diketahui · {e}"),
                }
            } else {
                match inventory::connect(&target) {
                    Ok(_) => "TCP terhubung · Status sensor belum diketahui".into(),
                    Err(e) => format!("TCP gagal · {e}"),
                }
            };
            results.lock().unwrap().insert(id, output);
        });
    }
}

impl ZeepApp {
    pub(super) fn scan(&mut self) {
        self.manager.next_scan = Some(Instant::now() + Duration::from_secs(3));
        self.printers = self.manager.config.scan(&self.catalog);
        if self.manager.selected.is_empty() {
            self.manager.selected = self
                .manager
                .config
                .default
                .clone()
                .or_else(|| self.printers.first().map(|p| p.id.clone()))
                .unwrap_or_default();
        }
        let active = self.printers.iter().find(|p| p.id == self.manager.selected);
        let target = active.map(|p| p.target.clone()).unwrap_or_default();
        if target != self.selected_target {
            if let Some(p) = active {
                self.paper_width = if p.paper_width_mm == 80 {
                    PaperWidth::Mm80
                } else {
                    PaperWidth::Mm58
                };
            }
            self.selected_target = target;
        }
    }

    fn commit_inventory(&mut self, cfg: Inventory, selected: String) {
        match cfg.save() {
            Ok(()) => {
                self.manager.config = cfg;
                self.manager.selected = selected;
                self.selected_target.clear();
                self.scan();
                self.manager.error = "Pengaturan tersimpan".into();
            }
            Err(e) => self.manager.error = e,
        }
    }

    pub(super) fn add_lan(&mut self) {
        match inventory::address(&self.manual_tcp) {
            Err(e) => self.manager.error = e,
            Ok(a) => {
                let mut cfg = self.manager.config.clone();
                if !cfg.lan.contains(&a) {
                    cfg.lan.push(a);
                }
                self.commit_inventory(cfg, format!("lan-{a}"));
            }
        }
    }

    pub(super) fn management(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.add_space(14.);
        theme::section_label(ui, p, "Pengaturan & diagnosis printer aktif");
        p.card_frame().show(ui,|ui|{
            ui.set_width(ui.available_width());
            if let Some(pr)=self.printers.iter().find(|pr|pr.id==self.manager.selected).cloned(){
                let id=pr.id.clone();
                ui.label(theme::semibold(&pr.name,15.,p.text));
                ui.add(egui::Label::new(RichText::new(&id).monospace().size(11.5)).wrap());
                if id.contains("-attachment-"){ui.label("Tanpa nomor seri. Pilih ulang setelah cabut atau pasang.");}
                if inventory::resolve(&self.printers,&id,&pr.target).is_err(){ui.colored_label(p.text,"ID ganda. Pencetakan diblokir.");}
                let cfg=&mut self.manager.config;
                let row=cfg.settings.entry(id.clone()).or_insert_with(Settings::default);
                ui.horizontal_wrapped(|ui|{
                    ui.label("Alias");
                    ui.add(egui::TextEdit::singleline(&mut row.alias).desired_width(155.));
                    ui.label("Grup");
                    ui.add(egui::TextEdit::singleline(&mut row.group).desired_width(125.));
                });
                ui.horizontal_wrapped(|ui|{
                    ui.label("Kertas");
                    ui.selectable_value(&mut row.width,None,"Otomatis");
                    ui.selectable_value(&mut row.width,Some(58),"58 mm");
                    ui.selectable_value(&mut row.width,Some(80),"80 mm");
                    let mut preferred=cfg.default.as_ref()==Some(&id);
                    if ui.checkbox(&mut preferred,"Printer utama").changed(){cfg.default=preferred.then(||id.clone())}
                });
                ui.horizontal_wrapped(|ui|{
                    if theme::primary_button(ui,p,"Simpan pengaturan").clicked(){
                        self.commit_inventory(self.manager.config.clone(),id.clone());
                    }
                    if pr.kind==TransportKind::Tcp{
                        if theme::secondary_button(ui,p,"Tes TCP").clicked(){self.manager.probe(id.clone(),pr.target.clone(),false);}
                        if theme::secondary_button(ui,p,"Cek sensor ESC/POS").on_hover_text("Mengirim DLE EOT 2 dan 4 ke printer yang mendukung").clicked(){self.manager.probe(id.clone(),pr.target.clone(),true);}
                        if ui.button("Hapus LAN").clicked(){
                            let mut cfg=self.manager.config.clone();
                            cfg.lan.retain(|a|format!("lan-{a}")!=id);
                            cfg.settings.remove(&id);
                            if cfg.default.as_ref()==Some(&id){cfg.default=None}
                            self.commit_inventory(cfg,id.clone());
                        }
                    }
                });
                if let Some(profile)=pr.matched_profile_id.as_ref().and_then(|s|self.catalog.find_by_id(s)){
                    ui.label(format!("Profil {} · {} dot · QR {} · Barcode {} · Potong {} · {}",profile.id,profile.printable_dots,profile.qr_mode,profile.barcode_mode,profile.cut_mode.as_str(),if profile.verified{"terverifikasi"}else{"belum terverifikasi"}));
                }else{ui.label("Profil generik · Kemampuan perangkat belum terverifikasi");}
                let results=self.manager.results.lock().unwrap();
                ui.label(results.get(&id).map(String::as_str).unwrap_or("Penutup dan kertas belum diketahui"));
            }else{
                ui.label("Printer aktif tidak tersedia. Pilih printer dari daftar atau tambahkan LAN.");
            }
            ui.collapsing("Impor / ekspor JSON printer",|ui|{
                ui.label("Ekspor lalu salin JSON. Impor mengganti daftar LAN, alias, grup dan pilihan utama.");
                ui.add(egui::TextEdit::multiline(&mut self.manager.transfer).desired_width(f32::INFINITY).desired_rows(7).code_editor());
                ui.horizontal(|ui|{
                    if ui.button("Ekspor & salin").clicked(){
                        self.manager.transfer=self.manager.config.export();
                        ui.ctx().copy_text(self.manager.transfer.clone());
                    }
                    if ui.button("Impor & ganti konfigurasi").clicked(){
                        match Inventory::parse(&self.manager.transfer){
                            Ok(cfg)=>self.commit_inventory(cfg,String::new()),
                            Err(e)=>self.manager.error=e
                        }
                    }
                });
            });
            if !self.manager.error.is_empty(){ui.label(&self.manager.error);}
        });
    }

    pub(super) fn filter_group(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Filter grup");
            ui.text_edit_singleline(&mut self.manager.filter);
            if ui.button("Semua").clicked() {
                self.manager.filter.clear()
            }
        });
    }
    pub(super) fn group_visible(&self, id: &str) -> bool {
        self.manager
            .config
            .settings
            .get(id)
            .map(|s| s.group.to_lowercase())
            .unwrap_or_default()
            .contains(&self.manager.filter.trim().to_lowercase())
    }
}
