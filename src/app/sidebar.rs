//! The icon sidebar: places and drives, their icons and tooltips, drive space polling.

use quokka_domain::{tr, trf};
use super::*;

/// How a sidebar entry is drawn.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub(super) glyph: Glyph,
    pub(super) tex: Option<egui::TextureId>,
    pub(super) tint: Option<Color32>,
}

impl Look {
    pub(super) fn glyph(g: Glyph) -> Look {
        Look { glyph: g, tex: None, tint: None }
    }
}

pub(super) type IconCache = std::collections::HashMap<String, Option<egui::TextureHandle>>;

/// Texture for an icon spec, loaded once and cached (failures are cached too).
pub(super) fn icon_texture(cache: &mut IconCache, ctx: &egui::Context, spec: &str, folder: &std::path::Path, size: u32) -> Option<egui::TextureId> {
    let key = if spec == iconsrc::SHELL { format!("shell|{}|{size}", folder.display()) } else { format!("{spec}|{size}") };
    cache
        .entry(key.clone())
        .or_insert_with(|| {
            iconsrc::load(spec, folder, size).ok().map(|img| {
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.size, img.size], &img.pixels);
                ctx.load_texture(key, ci, egui::TextureOptions::LINEAR)
            })
        })
        .as_ref()
        .map(|t| t.id())
}

pub(super) fn place_look(cache: &mut IconCache, ctx: &egui::Context, pl: &Place) -> Look {
    let tex = pl.icon.as_deref().and_then(|spec| icon_texture(cache, ctx, spec, &pl.path, 64));
    Look { glyph: pl.glyph, tex, tint: pl.color.map(|[r, g, b]| Color32::from_rgb(r, g, b)) }
}

/// What the sidebar asks the app to do with its entries.
pub(super) enum PlaceOp {
    Edit(usize),
    Add,
    AddPath(PathBuf),
    Move(usize, usize),
    Up(usize),
    Down(usize),
    Remove(usize),
}

/// Whether `path` is the drive (or device) `root` or lies on it.
pub(super) fn on_drive(path: &Path, root: &Path) -> bool {
    if is_remote(root) {
        quokka_domain::remote::starts_with(path, root)
    } else {
        path.starts_with(root)
    }
}

/// What the Windows shell calls `path`: a phone's `mtp://…` item has a shell
/// parsing name, everything else is its own.
pub(super) fn shell_name(path: &Path) -> PathBuf {
    if is_device(path) {
        if let Some(p) = quokka_infra::mtp::shell_path(path) {
            return p;
        }
    }
    path.to_path_buf()
}

/// Generic name of a drive without a volume label.
pub(super) fn drive_kind_name(kind: DriveKind) -> &'static str {
    match kind {
        DriveKind::Removable => tr!("Съёмный диск", "USB Drive", "Знімний диск"),
        DriveKind::Network => tr!("Сетевой диск", "Network Drive", "Мережевий диск"),
        DriveKind::Optical => tr!("Дисковод", "Optical Drive", "Дисковод"),
        DriveKind::Ram => tr!("RAM-диск", "RAM Disk", "RAM-диск"),
        DriveKind::Device => tr!("Устройство", "Device", "Пристрій"),
        DriveKind::Fixed | DriveKind::Unknown => tr!("Локальный диск", "Local Disk", "Локальний диск"),
    }
}

/// Colour of a drive usage bar: blue, orange from 85 %, red from 95 % (as Explorer).
pub(super) fn usage_color(frac: f32) -> Color32 {
    if frac >= 0.95 { RED } else if frac >= 0.85 { ORANGE } else { BLUE() }
}

/// Tooltip of a drive: name, a usage bar and used / free / total.
pub(super) fn drive_tooltip(ui: &mut Ui, title: &str, info: Option<&DriveInfo>) {
    const W: f32 = 150.0;
    ui.set_width(W);
    ui.spacing_mut().item_spacing.y = 3.0;
    ui.add(egui::Label::new(RichText::new(title).font(semibold(13.0)).color(TEXT())).truncate());
    let Some((total, free)) = info.and_then(|i| i.space) else {
        let text = if info.is_some() { tr!("Устройство не готово", "Device not ready", "Пристрій не готовий") } else { tr!("Чтение…", "Reading…", "Читання…") };
        ui.label(RichText::new(text).color(MUTED()).size(12.0));
        return;
    };
    let used = total.saturating_sub(free);
    let frac = if total > 0 { used as f32 / total as f32 } else { 0.0 };
    // used (red) and free (blue): the amounts above, the bar, the total below
    ui.horizontal(|ui| {
        ui.label(RichText::new(format_size(used)).font(semibold(12.0)).color(RED)).on_hover_text(tr!("Занято", "Used", "Зайнято"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format_size(free)).font(semibold(12.0)).color(BLUE())).on_hover_text(tr!("Свободно", "Free", "Вільно"));
        });
    });
    let (r, _) = ui.allocate_exact_size(vec2(W, 8.0), Sense::hover());
    let p = ui.painter();
    let round = rad(r.height() / 2.0);
    p.rect_filled(r, round, BLUE());
    if frac > 0.0 {
        let split = r.left() + (r.width() * frac).max(round);
        let used_r = Rect::from_min_max(r.min, pos2(split.min(r.right()), r.bottom()));
        let rounding = if frac >= 0.999 { CornerRadius::from(round) } else { CornerRadius { nw: round.round() as u8, sw: round.round() as u8, ne: 0, se: 0 } };
        p.rect_filled(used_r, rounding, RED);
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("занято", "used", "зайнято")).color(MUTED()).size(11.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(tr!("свободно", "free", "вільно")).color(MUTED()).size(11.0));
        });
    });
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(trf!("Всего {}", "Total {}", "Усього {}", format_size(total))).color(TEXT_SOFT()).size(12.0));
    });
}

/// Sidebar entry: a square icon button, or a full-width row with a caption.
pub(super) fn side_btn(ui: &mut Ui, look: Look, active: bool, label: Option<&str>, width: f32) -> Response {
    let size = match label {
        Some(_) => vec2(width, 38.0),
        None => vec2(44.0, 44.0),
    };
    let (r, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let p = ui.painter();
    if active {
        p.rect_filled(r, rad(10.0), BLUE_SOFT());
    } else if resp.hovered() {
        p.rect_filled(r, rad(10.0), HOVER());
    }
    let color = if active { BLUE() } else { SLATE() };
    match label {
        Some(text) => {
            let ir = Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(22.0, 22.0));
            draw_look(p, ir, look, color);
            p.with_clip_rect(r.shrink(2.0)).text(
                pos2(r.left() + 40.0, r.center().y),
                Align2::LEFT_CENTER,
                text,
                if active { semibold(14.0) } else { regular(14.0) },
                if active { BLUE() } else { TEXT() },
            );
        }
        None => draw_look(p, r.shrink(11.0), look, color),
    }
    resp
}

impl QuokkaApp {
    /// Re-read every drive's label and space in the background.
    pub(super) fn refresh_drive_space(&mut self) {
        for d in self.drives.clone() {
            self.refresh_drive(&d);
        }
    }

    /// Re-read one drive's label and space on a background thread, unless a read of
    /// it is still running (a dead network drive must not pile up threads).
    pub(super) fn refresh_drive(&mut self, d: &Path) {
        if !self.drive_busy.lock().unwrap_or_else(|e| e.into_inner()).insert(d.to_path_buf()) {
            return;
        }
        self.drive_read_at.insert(d.to_path_buf(), std::time::Instant::now());
        let (d, out, busy, waker) = (d.to_path_buf(), self.drive_info.clone(), self.drive_busy.clone(), self.services.waker.clone());
        std::thread::spawn(move || {
            let info = quokka_infra::drives::info(&d);
            let changed = {
                let mut map = out.lock().unwrap_or_else(|e| e.into_inner());
                map.insert(d.clone(), info.clone()) != Some(info)
            };
            busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&d);
            if changed {
                waker.wake();
            }
        });
    }

    pub(super) fn drive(&self, d: &Path) -> Option<DriveInfo> {
        self.drive_info.lock().unwrap_or_else(|e| e.into_inner()).get(d).cloned()
    }

    /// Sidebar / notification name of a drive: «KINGSTON (E:)», «Локальный диск (C:)».
    pub(super) fn drive_title(&self, d: &Path) -> String {
        let letter = root_label(d);
        if is_device(d) {
            // a phone or camera: Windows' name for it is the whole title
            return letter;
        }
        match self.drive(d) {
            Some(i) if !i.label.is_empty() => format!("{} ({letter})", i.label),
            Some(i) => format!("{} ({letter})", drive_kind_name(i.kind)),
            None => format!("{} ({letter})", drive_kind_name(quokka_infra::drives::kind(d))),
        }
    }

    /// Pick up drives plugged in or removed since the last frame.
    pub(super) fn poll_drives(&mut self) {
        let Some(change) = self.drive_watch.as_ref().and_then(|w| w.poll()) else { return };
        self.drives = self.services.fs.drives();
        {
            let mut map = self.drive_info.lock().unwrap_or_else(|e| e.into_inner());
            for d in &change.removed {
                map.remove(d);
            }
        }
        for d in &change.added {
            self.refresh_drive(d);
        }
        // tabs on a drive that is gone fall back to «This PC»
        for si in 0..2 {
            for p in &mut self.sides[si].tabs {
                if !p.is_pc() && change.removed.iter().any(|r| on_drive(&p.path, r)) {
                    let _ = p.navigate(PathBuf::new());
                }
            }
        }
        self.reload_dirs(&[]);
        if change.initial {
            // devices that were already there when Another Commander started
        } else if let Some(d) = change.added.first() {
            // the label is not known yet: name the device by its kind and letter
            let text = if is_device(d) {
                trf!("Подключено устройство: {}", "Device connected: {}", "Підключено пристрій: {}", root_label(d))
            } else {
                let kind = drive_kind_name(quokka_infra::drives::kind(d));
                trf!("Подключено устройство: {} ({})", "Device connected: {} ({})", "Підключено пристрій: {} ({})", kind, root_label(d))
            };
            self.toast = Some(Toast { button: Some((tr!("Открыть", "Open", "Відкрити").into(), Action::GoTo(d.clone()))), ..Toast::new(text, false) });
        } else if let Some(d) = change.removed.first() {
            self.toast(trf!("Устройство {} отключено", "Device {} removed", "Пристрій {} відключено", root_label(d)), false);
        }
    }

    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        egui::Panel::left("sidebar")
            .exact_size(if self.settings.sidebar_labels { 220.0 } else { 68.0 })
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(CARD())
                    .stroke(Stroke::new(1.0, BORDER()))
                    .inner_margin(Margin::symmetric(12, 14)),
            )
            .show(ui, |ui| {
                // vertical divider: one physical pixel on the panel's own right edge, so the file
                // panes drawn next to it cannot cover it (the frame stroke sits half outside)
                let px = 1.0 / ctx.pixels_per_point();
                let edge = ui.max_rect().expand2(vec2(12.0, 14.0));
                ui.painter().vline(edge.right() - px / 2.0, edge.y_range(), Stroke::new(px, BORDER()));
                let cur = self.sides[self.active].panel().path.clone();
                let labels = self.settings.sidebar_labels;
                let looks: Vec<Look> = self.settings.places.iter().map(|pl| place_look(&mut self.icon_cache, ctx, pl)).collect();
                let w = ui.available_width();
                let mut op = None;
                let mut side_actions = Vec::new();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = if labels { 4.0 } else { 8.0 };
                    let n = self.settings.places.len();
                    let mut rects = Vec::with_capacity(n);
                    for (i, place) in self.settings.places.iter().enumerate() {
                        let dragging_me = self.side_drag == Some(i);
                        let resp = side_btn(ui, looks[i], cur == place.path || dragging_me, labels.then_some(place.name.as_str()), w);
                        rects.push(resp.rect);
                        if resp.drag_started_by(egui::PointerButton::Primary) {
                            self.side_drag = Some(i);
                        }
                        let resp = if labels || self.side_drag.is_some() {
                            resp
                        } else {
                            resp.on_hover_text(trf!("{}\nПеретащите, чтобы изменить порядок", "{}\nDrag to reorder", "{}\nПеретягніть, щоб змінити порядок", place.name))
                        };
                        if resp.clicked() {
                            self.actions.push(Action::GoTo(place.path.clone()));
                        }
                        resp.context_menu(|ui| {
                            menu_style(ui, 240.0);
                            menu_title(ui, &place.name);
                            if menu_item_icon(ui, Some(Glyph::Pencil), tr!("Изменить название и значок…", "Edit name and icon…", "Змінити назву й піктограму…"), "", true, false).clicked() {
                                op = Some(PlaceOp::Edit(i));
                                ui.close();
                            }
                            if menu_item_icon(ui, Some(Glyph::ArrowUp), tr!("Переместить выше", "Move up", "Перемістити вище"), "", i > 0, false).clicked() {
                                op = Some(PlaceOp::Up(i));
                                ui.close();
                            }
                            if menu_item_icon(ui, Some(Glyph::ArrowDown), tr!("Переместить ниже", "Move down", "Перемістити нижче"), "", i + 1 < n, false).clicked() {
                                op = Some(PlaceOp::Down(i));
                                ui.close();
                            }
                            let local = !place.path.as_os_str().is_empty() && (!is_remote(&place.path) || is_device(&place.path));
                            if cfg!(windows) && local {
                                menu_sep(ui);
                                if menu_item_icon(ui, Some(Glyph::Windows), tr!("Показать меню Windows", "Show Windows menu", "Показати меню Windows"), "", true, false).clicked() {
                                    side_actions.push(Action::WindowsMenuOf(place.path.clone()));
                                    ui.close();
                                }
                                if menu_item_icon(ui, Some(Glyph::Info), tr!("Свойства", "Properties", "Властивості"), "", true, false).clicked() {
                                    side_actions.push(Action::PropertiesOf(place.path.clone()));
                                    ui.close();
                                }
                            }
                            menu_sep(ui);
                            if menu_item_icon(ui, Some(Glyph::Trash), tr!("Убрать из избранного", "Remove from favorites", "Прибрати з вибраного"), "", true, true).clicked() {
                                op = Some(PlaceOp::Remove(i));
                                ui.close();
                            }
                        });
                    }
                    // drop indicator and floating copy of the dragged entry
                    if let Some(from) = self.side_drag.filter(|&f| f < n) {
                        let (down, pos) = ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
                        let target = pos.map_or(from, |p| rects.iter().position(|r| p.y < r.center().y).unwrap_or(n));
                        if down {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            if target != from && target != from + 1 {
                                let y = if target < n { rects[target].top() - 3.0 } else { rects[n - 1].bottom() + 3.0 };
                                let (x0, x1) = (rects[0].left() - 2.0, rects[0].left() + w + 2.0);
                                ui.painter().line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(3.0, BLUE()));
                            }
                            if let Some(p) = pos {
                                let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("side-ghost"));
                                let gp = ui.ctx().layer_painter(layer);
                                let place = &self.settings.places[from];
                                let galley = gp.layout_no_wrap(place.name.clone(), regular(13.5), TEXT());
                                let gr = Rect::from_min_size(p + vec2(14.0, -16.0), vec2(galley.size().x + 46.0, 32.0));
                                gp.rect(gr, rad(8.0), CARD(), Stroke::new(1.0, BLUE()), eframe::egui::StrokeKind::Middle);
                                draw_look(&gp, Rect::from_center_size(pos2(gr.left() + 18.0, gr.center().y), vec2(18.0, 18.0)), looks[from], BLUE());
                                gp.galley(pos2(gr.left() + 34.0, gr.center().y - galley.size().y / 2.0), galley, TEXT());
                            }
                        } else {
                            if target != from && target != from + 1 {
                                op = Some(PlaceOp::Move(from, target));
                            }
                            self.side_drag = None;
                        }
                    } else {
                        self.side_drag = None;
                    }
                    let add = side_btn(ui, Look::glyph(Glyph::Plus), false, labels.then_some(tr!("Добавить в избранное", "Add to favorites", "Додати до вибраного")), w);
                    let add = if labels { add } else { add.on_hover_text(tr!("Добавить текущую папку в избранное", "Add current folder to favorites", "Додати поточну папку до вибраного")) };
                    if add.clicked() {
                        op = Some(PlaceOp::Add);
                    }
                    if self.settings.show_drives {
                        let (r, _) = ui.allocate_exact_size(vec2(w, 10.0), Sense::hover());
                        ui.painter().line_segment([pos2(r.left() + 6.0, r.center().y), pos2(r.right() - 6.0, r.center().y)], Stroke::new(1.0, BORDER()));
                        let mut hovered = None;
                        for d in self.drives.clone() {
                            let info = self.drive(&d);
                            let title = self.drive_title(&d);
                            let kind = info.as_ref().map_or_else(|| quokka_infra::drives::kind(&d), |i| i.kind);
                            let removable = matches!(kind, DriveKind::Removable | DriveKind::Optical);
                            let glyph = match kind {
                                DriveKind::Removable => Glyph::Usb,
                                DriveKind::Device => Glyph::Phone,
                                _ => Glyph::Drive,
                            };
                            let resp = side_btn(ui, Look::glyph(glyph), cur == d, labels.then_some(title.as_str()), w);
                            // a thin usage line along the bottom of the button, as in Explorer's «This PC»
                            if let Some(frac) = info.as_ref().and_then(|i| i.used_fraction()) {
                                let r = resp.rect;
                                let line = if labels {
                                    Rect::from_min_max(pos2(r.left() + 40.0, r.bottom() - 5.0), pos2(r.right() - 10.0, r.bottom() - 2.5))
                                } else {
                                    Rect::from_min_max(pos2(r.left() + 9.0, r.bottom() - 4.5), pos2(r.right() - 9.0, r.bottom() - 2.0))
                                };
                                icons::bar(ui.painter(), line, frac, usage_color(frac));
                            }
                            if !labels && kind != DriveKind::Device {
                                ui.painter().text(
                                    resp.rect.right_bottom() - vec2(5.0, 6.0),
                                    Align2::RIGHT_BOTTOM,
                                    root_label(&d).trim_end_matches(':'),
                                    semibold(10.0),
                                    if cur == d { BLUE() } else { TEXT_SOFT() },
                                );
                            }
                            if resp.hovered() {
                                hovered = Some(d.clone());
                            }
                            let resp = resp.on_hover_ui(|ui| drive_tooltip(ui, &title, info.as_ref()));
                            if resp.clicked() {
                                self.actions.push(Action::GoTo(d.clone()));
                            }
                            let mut picked = None;
                            resp.context_menu(|ui| {
                                menu_style(ui, 250.0);
                                menu_title(ui, &title);
                                let mut item = |ui: &mut Ui, g: Glyph, text: &str, a: Action| {
                                    if menu_item_icon(ui, Some(g), text, "", true, false).clicked() {
                                        picked = Some(a);
                                        ui.close();
                                    }
                                };
                                item(ui, Glyph::ArrowRight, tr!("Открыть", "Open", "Відкрити"), Action::GoTo(d.clone()));
                                item(ui, Glyph::Plus, tr!("Открыть в новой вкладке", "Open in new tab", "Відкрити в новій вкладці"), Action::OpenInNewTab(d.clone()));
                                item(ui, Glyph::Star, tr!("Добавить в избранное…", "Add to favorites…", "Додати до вибраного…"), Action::AddFavoritePath(d.clone()));
                                if cfg!(windows) {
                                    menu_sep(ui);
                                    if removable {
                                        item(ui, Glyph::Unpack, tr!("Извлечь", "Eject", "Вийняти"), Action::Eject(d.clone()));
                                    }
                                    item(ui, Glyph::Windows, tr!("Показать меню Windows", "Show Windows menu", "Показати меню Windows"), Action::WindowsMenuOf(d.clone()));
                                    item(ui, Glyph::Info, tr!("Свойства", "Properties", "Властивості"), Action::PropertiesOf(d.clone()));
                                }
                            });
                            if let Some(a) = picked {
                                self.actions.push(a);
                            }
                        }
                        // while a drive is hovered its numbers are re-read every second
                        if let Some(d) = hovered {
                            let due = self.drive_read_at.get(&d).is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1));
                            if due {
                                self.refresh_drive(&d);
                            }
                            ctx.request_repaint_after(std::time::Duration::from_millis(250));
                        }
                    }
                });
                self.actions.extend(side_actions);
                if let Some(op) = op {
                    self.place_op(op, false);
                }
            });
    }
}
