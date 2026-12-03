//! Start-up splash screen: the logo, the name and a progress bar over the
//! whole window for a moment, then a fade into the app. A click or a key
//! skips it.

use crate::t;
use crate::theme;
use egui::{Align2, Color32, FontId, Id, LayerId, Order, Rect, Sense, Shape, Stroke, pos2, vec2};

/// Seconds the splash is fully shown.
const HOLD: f64 = 2.2;
/// Seconds it then takes to fade out.
const FADE: f64 = 0.4;

const TOP: Color32 = Color32::from_rgb(0x0E, 0x4A, 0x9E);
const BOTTOM: Color32 = Color32::from_rgb(0x05, 0x15, 0x30);
const ACCENT: Color32 = Color32::from_rgb(0xFF, 0xC2, 0x47);

#[derive(Default)]
pub struct Splash {
    started: Option<f64>,
}

impl Splash {
    /// Paint one frame; `false` once the splash is over.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        let now = ctx.input(|i| i.time);
        let started = *self.started.get_or_insert(now);
        let skip = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })));
        if skip && now - started < HOLD {
            self.started = Some(now - HOLD);
        }
        let elapsed = now - self.started.unwrap_or(now);
        if elapsed >= HOLD + FADE {
            ctx.request_repaint();
            return false;
        }
        let alpha = (1.0 - ((elapsed - HOLD) / FADE).max(0.0)).clamp(0.0, 1.0) as f32;
        let screen = ctx.content_rect();
        // An invisible area over everything keeps clicks away from the app below.
        let clicked = egui::Area::new(Id::new("splash"))
            .order(Order::Tooltip)
            .fixed_pos(screen.min)
            .show(ctx, |ui| ui.allocate_exact_size(screen.size(), Sense::click()).1.clicked())
            .inner;
        if clicked && elapsed < HOLD {
            self.started = Some(now - HOLD);
        }
        let mut painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("splash-art")));
        painter.set_opacity(alpha);
        background(&painter, screen);
        let center = screen.center();
        if let Some(logo) = theme::logo(ctx) {
            let mark = Rect::from_center_size(center - vec2(0.0, 96.0), vec2(176.0, 176.0));
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(logo.id(), mark, uv, Color32::WHITE);
        }
        let text = |y: f32, text: String, font: FontId, color: Color32| {
            painter.text(center + vec2(0.0, y), Align2::CENTER_CENTER, text, font, color);
        };
        text(30.0, "Mis Planos".to_string(), FontId::new(46.0, theme::semibold()), Color32::WHITE);
        let soft = Color32::from_rgb(0xB9, 0xD4, 0xF8);
        text(72.0, t!("splash-tagline"), FontId::proportional(16.0), soft);
        let progress = (elapsed / HOLD).clamp(0.0, 1.0) as f32;
        let track = Rect::from_center_size(center + vec2(0.0, 118.0), vec2(260.0, 4.0));
        painter.rect_filled(track, 2.0, Color32::from_white_alpha(40));
        let done = Rect::from_min_size(track.min, vec2(track.width() * progress, track.height()));
        painter.rect_filled(done, 2.0, ACCENT);
        text(140.0, t!("splash-loading"), FontId::proportional(12.0), soft);
        let version = format!("{} {}", t!("about-version"), env!("CARGO_PKG_VERSION"));
        painter.text(
            screen.center_bottom() - vec2(0.0, 24.0),
            Align2::CENTER_CENTER,
            version,
            FontId::proportional(11.0),
            soft,
        );
        ctx.request_repaint();
        true
    }
}

/// A vertical blue gradient with a faint drafting grid.
fn background(painter: &egui::Painter, screen: Rect) {
    let mut mesh = egui::Mesh::default();
    for (corner, color) in [
        (screen.left_top(), TOP),
        (screen.right_top(), TOP),
        (screen.right_bottom(), BOTTOM),
        (screen.left_bottom(), BOTTOM),
    ] {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
    const STEP: f32 = 48.0;
    let line = Stroke::new(1.0, Color32::from_white_alpha(12));
    let columns = (screen.width() / STEP).ceil().clamp(0.0, 400.0) as u32;
    for i in 0..=columns {
        painter.vline(screen.left() + i as f32 * STEP, screen.y_range(), line);
    }
    let rows = (screen.height() / STEP).ceil().clamp(0.0, 400.0) as u32;
    for i in 0..=rows {
        painter.hline(screen.x_range(), screen.top() + i as f32 * STEP, line);
    }
}
