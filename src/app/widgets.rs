//! Small shared widgets: menus, buttons, fields, segmented switches, text eliding.

use quokka_domain::tr;
use super::*;

/// `text` (a path typed in a dialog) moved to `dir`, keeping its file name.
pub(super) fn with_folder(text: &str, dir: &Path) -> String {
    let t = text.trim();
    let name = t.rsplit(['\\', '/']).next().unwrap_or(t);
    if dir.as_os_str().is_empty() { name.to_string() } else { dir.join(name).display().to_string() }
}

/// "This panel / Other panel" switch for a path typed in a dialog. Highlights the
/// panel whose folder `text` is in; returns the folder picked this frame.
pub(super) fn panel_choice(ui: &mut Ui, text: &str, here: &Path, other: Option<&Path>) -> Option<PathBuf> {
    let other = other?;
    let parent = Path::new(text.trim()).parent().map(Path::to_path_buf).unwrap_or_default();
    let sel = if parent == here { 0 } else if parent == other { 1 } else { usize::MAX };
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Куда", "Where", "Куди")).size(13.0).color(TEXT_SOFT()));
        ui.add_space(6.0);
        let items = [tr!("В эту панель", "To this panel", "У цю панель"), tr!("В другую панель", "To the other panel", "В іншу панель")];
        picked = segmented(ui, &items, sel).map(|i| if i == 0 { here.to_path_buf() } else { other.to_path_buf() });
    });
    picked
}

/// Common look for right-click menus: roomy spacing and soft hover rows.
pub(super) fn menu_style(ui: &mut Ui, min_width: f32) {
    ui.set_min_width(min_width);
    let s = ui.style_mut();
    s.spacing.item_spacing = vec2(0.0, 0.0);
    // submenu buttons (egui's menu_button) line up with the icon column of menu rows
    s.spacing.button_padding = vec2(MENU_TEXT_X, 5.0);
    s.spacing.interact_size.y = MENU_ROW_H;
    let w = &mut s.visuals.widgets;
    for wv in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        wv.corner_radius = CornerRadius::same(rad_u8(4));
        wv.bg_stroke = Stroke::NONE;
        wv.expansion = 0.0;
    }
    w.hovered.weak_bg_fill = BLUE_SOFT();
    w.hovered.bg_fill = BLUE_SOFT();
    w.active.weak_bg_fill = PRESSED();
    w.active.bg_fill = PRESSED();
    w.open.weak_bg_fill = BLUE_SOFT();
    w.open.bg_fill = BLUE_SOFT();
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_fill = Color32::TRANSPARENT;
}

/// Scrolls the menu body when it is taller than the window, so a long context menu
/// in a small window stays fully reachable instead of being cut off at the edge.
/// The menu is laid out plainly while it fits; the scroll area only appears once the
/// measured height (remembered from the previous frame) exceeds the window.
pub(super) fn menu_scroll<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let max_h = (ui.ctx().content_rect().height() - 24.0).max(120.0);
    let id = ui.scope_id().with("menu-content-h");
    let prev: Option<f32> = ui.data(|d| d.get_temp(id));
    if prev.map_or(true, |h| h <= max_h) {
        let top = ui.cursor().top();
        let r = add_contents(ui);
        let h = ui.min_rect().bottom() - top;
        ui.data_mut(|d| d.insert_temp(id, h));
        r
    } else {
        let out = egui::ScrollArea::vertical().id_salt("menu-scroll").max_height(max_h).show(ui, add_contents);
        let h = out.content_size.y;
        ui.data_mut(|d| d.insert_temp(id, h));
        out.inner
    }
}

/// Max height for a drop-down opened below `anchor`: what fits under it in the window,
/// capped at `cap`, but never so small the list becomes useless.
pub(super) fn popup_max_height(ui: &Ui, anchor: Rect, cap: f32) -> f32 {
    let below = ui.ctx().content_rect().bottom() - anchor.bottom() - 24.0;
    below.min(cap).max(120.0)
}

/// Width of a full-width menu row. While egui measures a freshly opened popup
/// (its sizing pass), the available width is unbounded, so a row stretched to it
/// would make the whole menu as wide as the window; there the row asks only for
/// what it needs, and on later frames it fills the measured menu width.
pub(super) fn menu_row_width(ui: &Ui, want: f32) -> f32 {
    if ui.is_sizing_pass() { want } else { ui.available_width().max(want) }
}

/// Thin separator with extra breathing room between menu groups.
pub(super) fn menu_sep(ui: &mut Ui) {
    ui.add_space(2.0);
    let (r, _) = ui.allocate_exact_size(vec2(menu_row_width(ui, 0.0), 1.0), Sense::hover());
    ui.painter().line_segment([pos2(r.left() + 10.0, r.center().y), pos2(r.right() - 10.0, r.center().y)], Stroke::new(1.0, BORDER()));
    ui.add_space(2.0);
}

/// Small muted caption at the top of a menu.
pub(super) fn menu_title(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(MENU_ICON_X);
        ui.label(RichText::new(text).color(MUTED()).size(12.0));
    });
    ui.add_space(2.0);
}

/// Compact menu metrics, close to the native Windows context menu.
pub(super) const MENU_ROW_H: f32 = 28.0;

pub(super) const MENU_ICON_X: f32 = 12.0;

pub(super) const MENU_TEXT_X: f32 = 38.0;

pub(super) const MENU_PAD_R: f32 = 14.0;

/// Full-width menu row without an icon (the icon column stays reserved, as in Windows).
pub(super) fn menu_item(ui: &mut Ui, text: &str, shortcut: &str, enabled: bool, danger: bool) -> Response {
    menu_item_icon(ui, None, text, shortcut, enabled, danger)
}

/// Full-width compact menu row: icon, label, shortcut on the right,
/// soft rounded highlight on hover. `danger` paints it red.
pub(super) fn menu_item_icon(ui: &mut Ui, icon: Option<Glyph>, text: &str, shortcut: &str, enabled: bool, danger: bool) -> Response {
    let font = regular(13.5);
    let key_font = regular(12.0);
    let text_col = if !enabled { GRAY } else if danger { RED } else { TEXT() };
    let key_col = if enabled { MUTED() } else { DISABLED() };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, text_col);
    let key_galley = ui.painter().layout_no_wrap(shortcut.to_owned(), key_font, key_col);
    let gap = if shortcut.is_empty() { 0.0 } else { 28.0 };
    let want = MENU_TEXT_X + galley.size().x + gap + key_galley.size().x + MENU_PAD_R;
    let w = menu_row_width(ui, want);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, MENU_ROW_H), sense);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let t = ui.ctx().animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.08);
        if t > 0.0 {
            let base = if danger { DANGER_SOFT() } else { BLUE_SOFT() };
            let fill = if resp.is_pointer_button_down_on() {
                if danger { DANGER_PRESSED() } else { PRESSED() }
            } else {
                base
            };
            p.rect_filled(rect, rad(4.0), fill.gamma_multiply(t));
        }
        let col = if enabled && resp.hovered() && !danger { BLUE() } else { text_col };
        if let Some(g) = icon {
            let ic = Rect::from_center_size(pos2(rect.left() + MENU_ICON_X + 8.0, rect.center().y), vec2(16.0, 16.0));
            let icol = if !enabled { GRAY } else if danger { RED } else if resp.hovered() { BLUE() } else { TEXT_SOFT() };
            icons::glyph(p, ic, g, icol);
        }
        let ty = rect.center().y - galley.size().y / 2.0;
        p.galley_with_override_text_color(pos2(rect.left() + MENU_TEXT_X, ty), galley, col);
        if !shortcut.is_empty() {
            let kx = rect.right() - MENU_PAD_R - key_galley.size().x;
            let ky = rect.center().y - key_galley.size().y / 2.0;
            p.galley(pos2(kx, ky), key_galley, key_col);
        }
    }
    resp
}

/// Small rounded toggle button.
pub(super) fn pill(ui: &mut Ui, text: &str, on: bool) -> Response {
    let (fill, fg, stroke) = if on { (BLUE_SOFT(), BLUE(), Stroke::new(1.0, BLUE())) } else { (INPUT_BG(), TEXT(), Stroke::new(1.0, BORDER())) };
    let pad = ui.spacing().button_padding;
    paint_btn(ui, text, regular(13.5), fill, fg, stroke, rad(16.0), vec2(0.0, 30.0), pad)
}

/// Draw a favourite's icon: custom texture, or the glyph in its colour (`fallback` otherwise).
pub(super) fn draw_look(p: &egui::Painter, r: Rect, look: Look, fallback: Color32) {
    match look.tex {
        Some(t) => {
            p.image(t, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => icons::glyph(p, r, look.glyph, look.tint.unwrap_or(fallback)),
    }
}

/// Lay out `add` inside an area the caller has already allocated. Unlike `allocate_new_ui`
/// this never moves the parent's cursor, so an empty child can't pull later widgets up.
pub(super) fn place<R>(ui: &mut Ui, builder: egui::UiBuilder, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(builder);
    add(&mut child)
}

/// Compact dialog button: blue primary or bordered secondary.
pub(super) fn jb_btn(ui: &mut Ui, text: &str, primary: bool) -> Response {
    let (fill, fg, stroke) = if primary {
        (BLUE(), Color32::WHITE, Stroke::NONE)
    } else {
        (CARD(), TEXT(), Stroke::new(1.0, FIELD_BORDER()))
    };
    sized_btn(ui, text, fill, fg, stroke)
}

/// The one size for text buttons, taken from «Готово» in the settings:
/// 13.5 pt text, 30 px high, at least 76 px wide, 16 × 4 padding, 5 px corners.
pub(super) fn sized_btn(ui: &mut Ui, text: &str, fill: Color32, fg: Color32, stroke: Stroke) -> Response {
    paint_btn(ui, text, regular(13.5), fill, fg, stroke, rad(5.0), vec2(76.0, 30.0), vec2(16.0, 4.0))
}

/// A text button drawn by hand so that every fill, including the coloured ones,
/// reacts to the pointer: a tint on hover, a stronger one while pressed.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_btn(ui: &mut Ui, text: &str, font: egui::FontId, fill: Color32, fg: Color32, stroke: Stroke, radius: f32, min: egui::Vec2, pad: egui::Vec2) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let size = (galley.size() + pad * 2.0).max(min);
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    if ui.is_rect_visible(r) {
        let p = ui.painter();
        let t = ui.ctx().animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.08);
        p.rect(r, radius, fill, stroke, eframe::egui::StrokeKind::Inside);
        if t > 0.0 {
            let tint = hover_tint(enabled && resp.is_pointer_button_down_on());
            p.rect_filled(r, radius, tint.gamma_multiply(t));
        }
        if resp.has_focus() {
            p.rect_stroke(r.expand(2.0), radius + 2.0, Stroke::new(1.5, BLUE()), eframe::egui::StrokeKind::Inside);
        }
        p.galley(r.center() - galley.size() / 2.0, galley, fg);
    }
    resp
}

/// Small toolbar icon (list toolbars, field actions).
pub(super) fn jb_tool(ui: &mut Ui, g: Glyph, enabled: bool, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(r, rad(5.0), TRACK());
    }
    icons::glyph(ui.painter(), r.shrink(6.0), g, if enabled { TEXT_SOFT() } else { DISABLED() });
    resp.on_hover_text(tip)
}

/// Option toggle that lives inside a search field («Aa», «W», «.*»).
pub(super) fn field_toggle(ui: &mut Ui, label: &str, on: bool, tip: &str) -> Response {
    let font = if label == ".*" { mono(13.0) } else { semibold(12.0) };
    let col = if on { BLUE() } else { TEXT_SOFT() };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, col);
    let (r, resp) = ui.allocate_exact_size(vec2((g.size().x + 10.0).max(24.0), 22.0), Sense::click());
    let p = ui.painter();
    if on {
        p.rect(r, rad(4.0), BLUE_SOFT(), Stroke::new(1.0, BLUE()), eframe::egui::StrokeKind::Middle);
    } else if resp.hovered() {
        p.rect_filled(r, rad(4.0), TRACK());
    }
    p.galley(r.center() - g.size() / 2.0, g, col);
    resp.on_hover_text(tip)
}

/// Bordered single-line field with a leading icon (a history menu when `history` isn't empty)
/// and trailing controls. `trailing` runs right-to-left: add the rightmost control first.
/// Returns the text edit output and whether a history entry was picked.
#[allow(clippy::too_many_arguments)]
pub(super) fn jb_field(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    hint: &str,
    glyph: Glyph,
    font: egui::FontId,
    history: &[String],
    trailing: impl FnOnce(&mut Ui),
) -> (egui::text_edit::TextEditOutput, bool) {
    let focused = ui.memory(|m| m.has_focus(id));
    let mut picked = false;
    let enabled = ui.is_enabled();
    let out = egui::Frame::NONE
        .fill(CARD())
        .stroke(if focused { Stroke::new(1.5, BLUE()) } else { Stroke::new(1.0, FIELD_BORDER()) })
        .corner_radius(rad(5.0))
        .inner_margin(Margin { left: 8, right: 6, top: 3, bottom: 3 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let has_hist = !history.is_empty();
                let sense = if has_hist { Sense::click() } else { Sense::hover() };
                let (r, resp) = ui.allocate_exact_size(vec2(if has_hist { 30.0 } else { 22.0 }, 26.0), sense);
                if has_hist && resp.hovered() {
                    ui.painter().rect_filled(r, rad(4.0), TRACK());
                }
                let gr = Rect::from_center_size(pos2(r.left() + 11.0, r.center().y), vec2(15.0, 15.0));
                icons::glyph(ui.painter(), gr, glyph, if focused { BLUE() } else { SLATE() });
                if has_hist {
                    let cr = Rect::from_center_size(pos2(r.right() - 6.0, r.center().y + 1.0), vec2(9.0, 9.0));
                    icons::glyph(ui.painter(), cr, Glyph::ChevronDown, SLATE());
                    let popup = id.with("history");
                    let resp = resp.on_hover_text(tr!("Недавние", "Recent", "Нещодавні"));
                    if resp.clicked() {
                        egui::Popup::toggle_id(ui.ctx(), popup);
                    }
                    egui::Popup::from_response(&resp).id(popup).open_memory(None).close_behavior(egui::PopupCloseBehavior::CloseOnClick).show(|ui| {
                        menu_style(ui, 320.0);
                        menu_title(ui, tr!("Недавние", "Recent", "Нещодавні"));
                        egui::ScrollArea::vertical().max_height(popup_max_height(ui, resp.rect, 320.0)).show(ui, |ui| {
                            for h in history {
                                if menu_item(ui, h, "", true, false).clicked() {
                                    *text = h.clone();
                                    picked = true;
                                }
                            }
                        });
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    trailing(ui);
                    ui.add_space(4.0);
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .desired_width(ui.available_width())
                        // the hint uses the field's font and both are centred vertically,
                        // so neither drifts up with fonts that have tall line metrics
                        .margin(vec2(4.0, 2.0))
                        .min_size(vec2(0.0, 26.0))
                        .align(Align2::LEFT_CENTER)
                        .hint_text(RichText::new(hint).font(font.clone()).color(MUTED()))
                        .font(font)
                        .text_color(if enabled { TEXT() } else { TEXT_SOFT() })
                        .show(ui)
                })
                .inner
            })
            .inner
        })
        .inner;
    (out, picked)
}

/// Joined toggle buttons; returns the clicked index.
pub(super) fn segmented(ui: &mut Ui, items: &[&str], sel: usize) -> Option<usize> {
    let mut clicked = None;
    egui::Frame::NONE.stroke(Stroke::new(1.0, FIELD_BORDER())).corner_radius(rad(5.0)).inner_margin(Margin::same(2)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, it) in items.iter().enumerate() {
                let on = i == sel;
                let col = if on { BLUE() } else { TEXT() };
                let g = ui.painter().layout_no_wrap(it.to_string(), regular(13.0), col);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 24.0), Sense::click());
                if on {
                    ui.painter().rect(r, rad(4.0), BLUE_SOFT(), Stroke::new(1.0, BLUE().gamma_multiply(0.5)), eframe::egui::StrokeKind::Middle);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, rad(4.0), TRACK());
                }
                ui.painter().galley(r.center() - g.size() / 2.0, g, col);
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// Shorten from the left («…\папка\файл») so the end of a path stays visible.
pub(super) fn elide_left(p: &egui::Painter, s: &str, font: &egui::FontId, max_w: f32) -> String {
    let w = |t: &str| p.layout_no_wrap(t.to_string(), font.clone(), TEXT()).size().x;
    if w(s) <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        let t: String = std::iter::once('…').chain(chars[mid..].iter().copied()).collect();
        if w(&t) <= max_w {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    std::iter::once('…').chain(chars[lo..].iter().copied()).collect()
}

/// Shorten from the right («длинное назв…») so the text fits into `max_w`.
pub(super) fn elide_right(p: &egui::Painter, s: &str, font: &egui::FontId, max_w: f32) -> String {
    elide_with_suffix(p, s, font, max_w, "…")
}

pub(super) fn elide_with_suffix(p: &egui::Painter, s: &str, font: &egui::FontId, max_w: f32, suffix: &str) -> String {
    let w = |t: &str| p.layout_no_wrap(t.to_string(), font.clone(), TEXT()).size().x;
    if s.is_empty() || w(s) <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    if w(suffix) > max_w { return String::new(); }
    let cut = |n: usize| -> String { chars[..n].iter().collect::<String>() + suffix };
    // longest prefix that still fits together with the ellipsis
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        if w(&cut(mid)) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    cut(lo)
}

pub(super) fn kbd(ui: &mut Ui, k: &str) {
    let g = ui.painter().layout_no_wrap(k.to_string(), semibold(12.5), BLUE());
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 24.0), Sense::hover());
    ui.painter().rect_filled(r, rad(6.0), BLUE_SOFT());
    ui.painter().galley(r.center() - g.size() / 2.0, g, BLUE());
}

pub(super) fn btn(ui: &mut Ui, text: &str, fill: Color32, fg: Color32) -> Response {
    sized_btn(ui, text, fill, fg, Stroke::NONE)
}

pub(super) fn buttons_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 44.0), Layout::right_to_left(Align::Center), add);
}

pub(super) fn dialog_header(ui: &mut Ui, g: Glyph, color: Color32, title: &str, subtitle: Option<&str>) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        ui.painter().rect_filled(r, rad(12.0), mix(color, CARD(), 0.86));
        icons::glyph(ui.painter(), r.shrink(11.0), g, color);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(semibold(18.0)).color(TEXT()));
            if let Some(s) = subtitle {
                ui.label(RichText::new(s).size(13.0).color(MUTED()));
            }
        });
    });
    ui.add_space(14.0);
}

pub(super) fn icon_btn(ui: &mut Ui, g: Glyph, color: Color32, tip: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, rad(6.0), INPUT_BG());
    }
    icons::glyph(ui.painter(), r.shrink(6.0), g, color);
    resp.on_hover_text(tip)
}

pub(super) fn small_btn(ui: &mut Ui, text: &str, fg: Color32) -> Response {
    sized_btn(ui, text, INPUT_BG(), fg, Stroke::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_a_typed_path_keeps_the_file_name() {
        let dir = Path::new("/b");
        assert_eq!(with_folder("/a/x.zip", dir), dir.join("x.zip").display().to_string());
        assert_eq!(with_folder(r" C:\a\x.zip ", dir), dir.join("x.zip").display().to_string());
        assert_eq!(with_folder("x.zip", dir), dir.join("x.zip").display().to_string());
        assert_eq!(with_folder("/a/x.zip", Path::new("")), "x.zip", "This PC — just the name");
    }
}
