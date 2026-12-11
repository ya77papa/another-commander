//! Short notifications at the bottom of the window, optionally with an undo or open button.

use quokka_domain::tr;
use super::*;

pub(super) struct Toast {
    pub(super) text: String,
    pub(super) error: bool,
    /// A button next to the text (e.g. «Отменить» that restores the last recycled
    /// items, «Открыть» for a new drive); such toasts stay longer.
    pub(super) button: Option<(String, Action)>,
    pub(super) born: Option<f64>,
}

impl Toast {
    pub(super) fn new(text: impl Into<String>, error: bool) -> Toast {
        Toast { text: text.into(), error, button: None, born: None }
    }

    pub(super) fn undo(text: impl Into<String>) -> Toast {
        Toast { button: Some((tr!("Отменить", "Undo", "Скасувати").into(), Action::UndoDelete)), ..Toast::new(text, false) }
    }
}

impl QuokkaApp {
    pub(super) fn toast_ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let mut pressed = None;
        let Some(t) = &mut self.toast else { return };
        let born = *t.born.get_or_insert(now);
        let life = if t.button.is_some() { 8.0 } else if t.error { 4.5 } else { 2.5 };
        if now - born > life {
            self.toast = None;
            return;
        }
        let age = (now - born) as f32;
        let fade_in = ease_out_cubic((age / 0.25).min(1.0));
        let fade_out = ((life as f32 - age) / 0.35).clamp(0.0, 1.0);
        let opacity = fade_in * ease_out_cubic(fade_out);
        let rise = 18.0 * (1.0 - ease_out_back((age / 0.35).min(1.0)));
        egui::Area::new(Id::unique("toast"))
            .order(egui::Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -70.0 + rise))
            .interactable(t.button.is_some())
            .fade_in(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(opacity);
                egui::Frame::NONE
                    .fill(if t.error { RED } else { TOAST_BG() })
                    .stroke(if t.error { Stroke::NONE } else { Stroke::new(1.0, TOAST_BORDER()) })
                    .corner_radius(rad(10.0))
                    .inner_margin(Margin::symmetric(16, 10))
                    .shadow(ctx.global_style().visuals.popup_shadow)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t.text.as_str()).color(if t.error { Color32::WHITE } else { TOAST_FG() }).size(14.0));
                            if let Some((label, action)) = &t.button {
                                ui.add_space(10.0);
                                let b = sized_btn(ui, label, Color32::from_white_alpha(if t.error { 40 } else { 26 }), if t.error { Color32::WHITE } else { TOAST_FG() }, Stroke::new(1.0, Color32::from_white_alpha(60)));
                                let b = if *action == Action::UndoDelete { b.on_hover_text(tr!("Отменить (Ctrl+Z)", "Undo (Ctrl+Z)", "Скасувати (Ctrl+Z)")) } else { b };
                                if b.clicked() {
                                    pressed = Some(action.clone());
                                }
                            }
                        });
                    });
            });
        if let Some(a) = pressed {
            self.toast = None;
            self.actions.push(a);
            return;
        }
        if age < 0.4 || life as f32 - age < 0.4 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(life as f32 - age - 0.35));
        }
    }
}
