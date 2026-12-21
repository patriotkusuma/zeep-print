//! Crisp minimal vector icons painted directly via `egui::Painter`
//! (zero emoji, pixel-sharp at any DPI, themed to the active `Palette`).

use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Stroke, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Printer,
    Sliders,
    Cloud,
    Code,
    Sun,
    Moon,
    Refresh,
    Cut,
    Bell,
    Drawer,
    Qr,
    Barcode,
    Check,
    Alert,
    Copy,
    ArrowUp,
}

pub fn paint(ui: &mut Ui, icon: Icon, size: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    paint_in_rect(ui.painter(), rect, icon, color);
}

pub fn paint_in_rect(painter: &eframe::egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.09_f32).clamp(1.3_f32, 2.2_f32), color);
    let thin = Stroke::new((s * 0.075_f32).clamp(1.1_f32, 1.8_f32), color);
    let p = |x: f32, y: f32| Pos2::new(rect.min.x + x * s, rect.min.y + y * s);

    match icon {
        Icon::Printer => {
            // Top paper
            painter.rect_stroke(
                Rect::from_min_max(p(0.28, 0.12), p(0.72, 0.36)),
                Rounding::same(1.5_f32),
                stroke,
            );
            // Printer body
            painter.rect_stroke(
                Rect::from_min_max(p(0.12, 0.36), p(0.88, 0.72)),
                Rounding::same(2.5_f32),
                stroke,
            );
            // Output receipt slip
            painter.rect_stroke(
                Rect::from_min_max(p(0.28, 0.58), p(0.72, 0.88)),
                Rounding::same(1.0_f32),
                thin,
            );
            // Status dot
            painter.circle_filled(p(0.73, 0.49), s * 0.055_f32, color);
        }
        Icon::Sliders => {
            for (y, kx) in [(0.26, 0.36), (0.50, 0.66), (0.74, 0.42)] {
                painter.line_segment([p(0.14, y), p(0.86, y)], stroke);
                painter.circle_filled(p(kx, y), s * 0.09_f32, color);
            }
        }
        Icon::Cloud => {
            painter.line_segment([p(0.26, 0.72), p(0.76, 0.72)], stroke);
            painter.circle_stroke(p(0.32, 0.56), s * 0.16_f32, stroke);
            painter.circle_stroke(p(0.52, 0.44), s * 0.21_f32, stroke);
            painter.circle_stroke(p(0.72, 0.58), s * 0.14_f32, stroke);
        }
        Icon::Code => {
            painter.line_segment([p(0.34, 0.28), p(0.14, 0.50)], stroke);
            painter.line_segment([p(0.14, 0.50), p(0.34, 0.72)], stroke);
            painter.line_segment([p(0.66, 0.28), p(0.86, 0.50)], stroke);
            painter.line_segment([p(0.86, 0.50), p(0.66, 0.72)], stroke);
            painter.line_segment([p(0.55, 0.22), p(0.45, 0.78)], thin);
        }
        Icon::Sun => {
            painter.circle_stroke(p(0.50, 0.50), s * 0.20_f32, stroke);
            for angle in 0..8 {
                let a = (angle as f32) * std::f32::consts::FRAC_PI_4;
                let (c, si) = (a.cos(), a.sin());
                painter.line_segment(
                    [p(0.50 + c * 0.30, 0.50 + si * 0.30), p(0.50 + c * 0.41, 0.50 + si * 0.41)],
                    thin,
                );
            }
        }
        Icon::Moon => {
            painter.circle_stroke(p(0.50, 0.50), s * 0.30_f32, stroke);
            painter.circle_filled(p(0.62, 0.40), s * 0.16_f32, color);
        }
        Icon::Refresh => {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = -0.3_f32 + (i as f32) * (std::f32::consts::TAU * 0.78 / 16.0_f32);
                    p(0.50 + a.cos() * 0.31, 0.50 + a.sin() * 0.31)
                })
                .collect();
            for pair in pts.windows(2) {
                painter.line_segment([pair[0], pair[1]], stroke);
            }
            painter.line_segment([p(0.79, 0.18), p(0.79, 0.42)], stroke);
            painter.line_segment([p(0.58, 0.40), p(0.79, 0.42)], stroke);
        }
        Icon::Cut => {
            painter.circle_stroke(p(0.26, 0.30), s * 0.12_f32, stroke);
            painter.circle_stroke(p(0.26, 0.70), s * 0.12_f32, stroke);
            painter.line_segment([p(0.36, 0.36), p(0.86, 0.74)], stroke);
            painter.line_segment([p(0.36, 0.64), p(0.86, 0.26)], stroke);
        }
        Icon::Bell => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.26, 0.22), p(0.74, 0.68)),
                Rounding {
                    nw: s * 0.24,
                    ne: s * 0.24,
                    sw: 2.0_f32,
                    se: 2.0_f32,
                },
                stroke,
            );
            painter.line_segment([p(0.16, 0.68), p(0.84, 0.68)], stroke);
            painter.circle_filled(p(0.50, 0.80), s * 0.06_f32, color);
        }
        Icon::Drawer => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.12, 0.24), p(0.88, 0.80)),
                Rounding::same(2.0_f32),
                stroke,
            );
            painter.line_segment([p(0.12, 0.52), p(0.88, 0.52)], thin);
            painter.line_segment([p(0.38, 0.66), p(0.62, 0.66)], stroke);
        }
        Icon::Qr => {
            for (x0, y0) in [(0.14, 0.14), (0.56, 0.14), (0.14, 0.56)] {
                painter.rect_stroke(
                    Rect::from_min_max(p(x0, y0), p(x0 + 0.30, y0 + 0.30)),
                    Rounding::same(1.5_f32),
                    stroke,
                );
            }
            for (x, y) in [(0.58, 0.58), (0.76, 0.58), (0.58, 0.76), (0.76, 0.76)] {
                painter.rect_filled(
                    Rect::from_center_size(p(x + 0.05, y + 0.05), Vec2::splat(s * 0.11_f32)),
                    Rounding::same(1.0_f32),
                    color,
                );
            }
        }
        Icon::Barcode => {
            for (x, w) in [(0.16, 0.08), (0.31, 0.05), (0.43, 0.10), (0.60, 0.05), (0.73, 0.09)] {
                painter.rect_filled(
                    Rect::from_min_max(p(x, 0.20), p(x + w, 0.80)),
                    Rounding::same(0.5_f32),
                    color,
                );
            }
        }
        Icon::Check => {
            painter.line_segment([p(0.18, 0.52), p(0.40, 0.74)], stroke);
            painter.line_segment([p(0.40, 0.74), p(0.84, 0.28)], stroke);
        }
        Icon::Alert => {
            painter.circle_stroke(p(0.50, 0.50), s * 0.36_f32, stroke);
            painter.line_segment([p(0.50, 0.30), p(0.50, 0.56)], stroke);
            painter.circle_filled(p(0.50, 0.70), s * 0.055_f32, color);
        }
        Icon::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(p(0.32, 0.26), p(0.82, 0.82)),
                Rounding::same(2.0_f32),
                stroke,
            );
            painter.line_segment([p(0.18, 0.66), p(0.18, 0.16)], thin);
            painter.line_segment([p(0.18, 0.16), p(0.68, 0.16)], thin);
        }
        Icon::ArrowUp => {
            painter.line_segment([p(0.50, 0.80), p(0.50, 0.22)], stroke);
            painter.line_segment([p(0.28, 0.44), p(0.50, 0.22)], stroke);
            painter.line_segment([p(0.72, 0.44), p(0.50, 0.22)], stroke);
        }
    }
}
