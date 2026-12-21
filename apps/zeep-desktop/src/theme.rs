//! Clean, crisp design system for `zeep-desktop` with Light (default) & Dark palettes,
//! bundled Inter / Inter SemiBold / JetBrains Mono fonts, and generous spacing rhythm.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, Rounding, Shadow, Stroke, TextStyle, Vec2};

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");

pub const FONT_SEMIBOLD: &str = "InterSemiBold";

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub surface: Color32,
    pub surface_subtle: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub accent_text: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub ok_border: Color32,
    pub ok_text: Color32,
    pub err_text: Color32,
    pub paper_bg: Color32,
    pub paper_ink: Color32,
    pub paper_border: Color32,
    pub shadow_color: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg_canvas: Color32::from_rgb(0xF4, 0xF6, 0xF9),
            bg_sidebar: Color32::WHITE,
            surface: Color32::WHITE,
            surface_subtle: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            surface_hover: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            border: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            border_strong: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            text: Color32::from_rgb(0x0F, 0x17, 0x2A),
            text_secondary: Color32::from_rgb(0x33, 0x41, 0x55),
            text_muted: Color32::from_rgb(0x64, 0x74, 0x8B),
            accent: Color32::from_rgb(0xEA, 0x58, 0x0C),
            accent_hover: Color32::from_rgb(0xC2, 0x41, 0x0C),
            accent_soft: Color32::from_rgb(0xFF, 0xF7, 0xED),
            accent_border: Color32::from_rgb(0xFE, 0xD7, 0xAA),
            accent_text: Color32::from_rgb(0xC2, 0x41, 0x0C),
            ok: Color32::from_rgb(0x16, 0xA3, 0x4A),
            ok_soft: Color32::from_rgb(0xF0, 0xFD, 0xF4),
            ok_border: Color32::from_rgb(0xBB, 0xF7, 0xD0),
            ok_text: Color32::from_rgb(0x15, 0x80, 0x3D),
            err_text: Color32::from_rgb(0xB9, 0x1C, 0x1C),
            paper_bg: Color32::from_rgb(0xFF, 0xFE, 0xFA),
            paper_ink: Color32::from_rgb(0x11, 0x18, 0x27),
            paper_border: Color32::from_rgb(0xD1, 0xD5, 0xDB),
            shadow_color: Color32::from_rgba_unmultiplied(0x0F, 0x17, 0x2A, 0x0E),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg_canvas: Color32::from_rgb(0x0B, 0x0F, 0x19),
            bg_sidebar: Color32::from_rgb(0x0F, 0x16, 0x24),
            surface: Color32::from_rgb(0x15, 0x1D, 0x2E),
            surface_subtle: Color32::from_rgb(0x1B, 0x25, 0x3A),
            surface_hover: Color32::from_rgb(0x23, 0x2F, 0x47),
            border: Color32::from_rgb(0x26, 0x33, 0x48),
            border_strong: Color32::from_rgb(0x33, 0x41, 0x55),
            text: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            text_secondary: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            text_muted: Color32::from_rgb(0x94, 0xA3, 0xB8),
            accent: Color32::from_rgb(0xF9, 0x73, 0x16),
            accent_hover: Color32::from_rgb(0xEA, 0x58, 0x0C),
            accent_soft: Color32::from_rgba_unmultiplied(0xF9, 0x73, 0x16, 0x26),
            accent_border: Color32::from_rgba_unmultiplied(0xF9, 0x73, 0x16, 0x5A),
            accent_text: Color32::from_rgb(0xFD, 0xBA, 0x74),
            ok: Color32::from_rgb(0x22, 0xC5, 0x5E),
            ok_soft: Color32::from_rgba_unmultiplied(0x22, 0xC5, 0x5E, 0x22),
            ok_border: Color32::from_rgba_unmultiplied(0x22, 0xC5, 0x5E, 0x55),
            ok_text: Color32::from_rgb(0x86, 0xEF, 0xAC),
            err_text: Color32::from_rgb(0xFC, 0xA5, 0xA5),
            paper_bg: Color32::from_rgb(0xFF, 0xFE, 0xFA),
            paper_ink: Color32::from_rgb(0x11, 0x18, 0x27),
            paper_border: Color32::from_rgb(0x47, 0x55, 0x69),
            shadow_color: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x45),
        }
    }

    pub fn card_frame(&self) -> egui::Frame {
        egui::Frame::none()
            .fill(self.surface)
            .stroke(Stroke::new(1.0_f32, self.border))
            .rounding(Rounding::same(12.0_f32))
            .inner_margin(Margin::same(18.0_f32))
            .shadow(Shadow {
                offset: Vec2::new(0.0_f32, 1.0_f32),
                blur: 6.0_f32,
                spread: 0.0_f32,
                color: self.shadow_color,
            })
    }

    pub fn card_selected_frame(&self) -> egui::Frame {
        egui::Frame::none()
            .fill(self.surface)
            .stroke(Stroke::new(1.5_f32, self.accent))
            .rounding(Rounding::same(12.0_f32))
            .inner_margin(Margin::same(18.0_f32))
            .shadow(Shadow {
                offset: Vec2::new(0.0_f32, 2.0_f32),
                blur: 10.0_f32,
                spread: 0.0_f32,
                color: Color32::from_rgba_unmultiplied(0xF9, 0x73, 0x16, 0x1E),
            })
    }

    pub fn subtle_box(&self) -> egui::Frame {
        egui::Frame::none()
            .fill(self.surface_subtle)
            .stroke(Stroke::new(1.0_f32, self.border))
            .rounding(Rounding::same(10.0_f32))
            .inner_margin(Margin::symmetric(14.0_f32, 10.0_f32))
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("Inter".to_owned(), FontData::from_static(INTER_REGULAR));
    fonts.font_data.insert(
        FONT_SEMIBOLD.to_owned(),
        FontData::from_static(INTER_SEMIBOLD),
    );
    fonts.font_data.insert(
        "JetBrainsMono".to_owned(),
        FontData::from_static(JETBRAINS_MONO),
    );

    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());

    fonts
        .families
        .entry(FontFamily::Name(FONT_SEMIBOLD.into()))
        .or_default()
        .push(FONT_SEMIBOLD.to_owned());

    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "JetBrainsMono".to_owned());

    ctx.set_fonts(fonts);
}

pub fn apply_palette(ctx: &egui::Context, p: &Palette) {
    let mut visuals = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.surface;
    visuals.extreme_bg_color = p.surface_subtle;
    visuals.faint_bg_color = p.surface_subtle;
    visuals.override_text_color = Some(p.text);
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0_f32);

    visuals.widgets.inactive.bg_fill = p.surface;
    visuals.widgets.inactive.weak_bg_fill = p.surface_subtle;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.inactive.rounding = Rounding::same(8.0_f32);

    visuals.widgets.hovered.bg_fill = p.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = p.surface_hover;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.hovered.rounding = Rounding::same(8.0_f32);

    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.weak_bg_fill = p.accent;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent_hover);
    visuals.widgets.active.rounding = Rounding::same(8.0_f32);

    visuals.widgets.open.bg_fill = p.surface;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.rounding = Rounding::same(8.0_f32);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(10.0_f32, 10.0_f32);
    style.spacing.button_padding = Vec2::new(14.0_f32, 8.0_f32);
    style.spacing.interact_size = Vec2::new(40.0_f32, 34.0_f32);
    style.spacing.window_margin = Margin::same(16.0_f32);
    style.spacing.menu_margin = Margin::same(8.0_f32);

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(22.0_f32, FontFamily::Name(FONT_SEMIBOLD.into())),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.5_f32, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(13.0_f32, FontFamily::Name(FONT_SEMIBOLD.into())));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::new(11.5_f32, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::new(12.0_f32, FontFamily::Monospace));

    ctx.set_style(style);
}

pub fn semibold(text: &str, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(FontId::new(size, FontFamily::Name(FONT_SEMIBOLD.into())))
        .color(color)
}

pub fn primary_button(ui: &mut egui::Ui, p: &Palette, label: &str) -> egui::Response {
    let btn = egui::Button::new(semibold(label, 13.0_f32, Color32::WHITE))
        .fill(p.accent)
        .stroke(Stroke::new(1.0_f32, p.accent))
        .rounding(Rounding::same(8.0_f32))
        .min_size(Vec2::new(0.0_f32, 36.0_f32));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn primary_button_full(ui: &mut egui::Ui, p: &Palette, label: &str, height: f32) -> egui::Response {
    let btn = egui::Button::new(semibold(label, 13.5_f32, Color32::WHITE))
        .fill(p.accent)
        .stroke(Stroke::new(1.0_f32, p.accent))
        .rounding(Rounding::same(9.0_f32))
        .min_size(Vec2::new(ui.available_width(), height));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn secondary_button(ui: &mut egui::Ui, p: &Palette, label: &str) -> egui::Response {
    let btn = egui::Button::new(semibold(label, 12.5_f32, p.text_secondary))
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .rounding(Rounding::same(8.0_f32))
        .min_size(Vec2::new(0.0_f32, 34.0_f32));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn pill(ui: &mut egui::Ui, text: &str, bg: Color32, border: Color32, fg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(99.0_f32))
        .inner_margin(Margin::symmetric(9.0_f32, 3.0_f32))
        .show(ui, |ui| {
            ui.label(semibold(text, 11.0_f32, fg));
        });
}

pub fn status_dot(ui: &mut egui::Ui, color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), size * 0.5_f32, color);
}

pub fn section_label(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text.to_ascii_uppercase())
            .font(FontId::new(10.5_f32, FontFamily::Name(FONT_SEMIBOLD.into())))
            .color(p.text_muted),
    );
}

pub fn field_label(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(semibold(text, 12.0_f32, p.text_secondary));
}
