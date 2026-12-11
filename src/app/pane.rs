//! One pane: tab strip, toolbar with the path field, footer; the central area with both panes.

use quokka_domain::{tr, trf};
use super::*;

pub(super) fn path_edit_id(idx: usize) -> Id {
    Id::unique(("path-edit", idx))
}

pub(super) fn pane_ui(ui: &mut Ui, side: &mut Side, active: bool, idx: usize, col_widths: &mut [f32; config::COLUMN_COUNT - 1], layout: &mut config::ColumnLayout, file_icons: Option<&mut crate::file_icons::FileIcons>) -> PaneOut {
    let mut out = PaneOut::default();
    let full = ui.max_rect();
    if ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(full) {
        out.clicked = true;
    }
    let tabs_r = Rect::from_min_size(full.min, vec2(full.width(), TABS_H));
    let tool_r = Rect::from_min_size(pos2(full.left(), tabs_r.bottom()), vec2(full.width(), TOOL_H));
    let foot_r = Rect::from_min_max(pos2(full.left(), full.bottom() - FOOT_H), full.max);
    let table_r = Rect::from_min_max(pos2(full.left() + 8.0, tool_r.bottom()), pos2(full.right() - 8.0, foot_r.top()));

    tab_strip(ui, side, active, idx, tabs_r, &mut out);
    let panel = side.panel_mut();
    toolbar(ui, panel, idx, tool_r, &mut out);
    table(ui, panel, active, idx, table_r, col_widths, layout, &mut out, file_icons);
    out.zone.area = full;
    footer(ui, panel, foot_r);
    out
}

pub(super) fn tab_strip(ui: &mut Ui, side: &mut Side, active: bool, idx: usize, rect: Rect, out: &mut PaneOut) {
    const GAP: f32 = 4.0;
    const MIN_W: f32 = 100.0;
    const MAX_W: f32 = 200.0;
    const TOP: f32 = 5.0;
    let p = ui.painter().clone();
    p.line_segment([pos2(rect.left(), rect.bottom() - 0.5), pos2(rect.right(), rect.bottom() - 0.5)], Stroke::new(1.0, BORDER()));
    let n = side.tabs.len();
    let cy = rect.top() + TOP + (rect.height() - TOP) / 2.0;

    // Tabs shrink to fit; below MIN_W the strip scrolls instead of spilling
    // into the neighbouring pane. The "+" (and the tab list) stay pinned on the right.
    let full = rect.width() - 10.0 - 36.0;
    let fit_w = full / n as f32 - GAP;
    let overflow = fit_w < MIN_W;
    let tab_w = fit_w.clamp(MIN_W, MAX_W);
    let buttons_w = if overflow { 62.0 } else { 36.0 };
    let strip = Rect::from_min_max(pos2(rect.left() + 10.0, rect.top()), pos2(rect.right() - buttons_w, rect.bottom()));
    let content_w = n as f32 * (tab_w + GAP);
    let max_scroll = (content_w - strip.width()).max(0.0);

    // mouse wheel over the strip scrolls it (vertical wheel works too)
    let strip_resp = ui.interact(strip, Id::unique(("tab-strip", idx)), Sense::hover());
    if overflow && strip_resp.hovered() {
        let d = ui.input(|i| i.smooth_scroll_delta);
        let delta = if d.x.abs() > d.y.abs() { d.x } else { d.y };
        side.tab_scroll -= delta;
    }
    if side.cur != side.last_cur {
        let x0 = side.cur as f32 * (tab_w + GAP);
        if x0 < side.tab_scroll {
            side.tab_scroll = x0;
        } else if x0 + tab_w > side.tab_scroll + strip.width() {
            side.tab_scroll = x0 + tab_w - strip.width();
        }
        side.last_cur = side.cur;
    }
    side.tab_scroll = side.tab_scroll.clamp(0.0, max_scroll);

    let pc = p.with_clip_rect(strip);
    let (mut select, mut close, mut duplicate) = (None, None, None);
    let mut x = strip.left() - side.tab_scroll;
    for i in 0..n {
        let tr = Rect::from_min_max(pos2(x, rect.top() + TOP), pos2(x + tab_w, rect.bottom()));
        x += tab_w + GAP;
        let vis = tr.intersect(strip);
        if vis.width() <= 0.0 {
            continue;
        }
        let resp = ui.interact(vis, Id::unique(("tab", idx, i)), Sense::click());
        let is_cur = i == side.cur;
        let fill = if is_cur {
            if active {
                TAB_ACTIVE()
            } else {
                SEL_INACTIVE()
            }
        } else if resp.hovered() {
            HOVER()
        } else {
            Color32::TRANSPARENT
        };
        pc.rect_filled(tr, CornerRadius { nw: rad_u8(7), ne: rad_u8(7), sw: 0, se: 0 }, fill);
        icons::folder(&pc, Rect::from_center_size(pos2(tr.left() + 16.0, tr.center().y), vec2(16.0, 14.0)));
        let text_clip = Rect::from_min_max(tr.min, pos2(tr.right() - if n > 1 { 26.0 } else { 6.0 }, tr.bottom())).intersect(strip);
        p.with_clip_rect(text_clip).text(
            pos2(tr.left() + 30.0, tr.center().y),
            Align2::LEFT_CENTER,
            side.tabs[i].title(),
            if is_cur { semibold(13.0) } else { regular(13.0) },
            if is_cur { TEXT() } else { TEXT_SOFT() },
        );
        let resp = resp.on_hover_text(remote::shown(&side.tabs[i].path));
        if n > 1 {
            let cr = Rect::from_center_size(pos2(tr.right() - 14.0, tr.center().y), vec2(18.0, 18.0));
            if strip.contains_rect(cr) {
                let cresp = ui.interact(cr, Id::unique(("tab-x", idx, i)), Sense::click());
                if cresp.hovered() {
                    pc.rect_filled(cr, rad(5.0), Color32::from_black_alpha(14));
                }
                icons::glyph(&pc, cr.shrink(4.0), Glyph::Close, TEXT_SOFT());
                if cresp.clicked() {
                    close = Some(i);
                }
            }
        }
        if resp.clicked() {
            select = Some(i);
        }
        if resp.middle_clicked() {
            close = Some(i);
        }
        let path = side.tabs[i].path.clone();
        resp.context_menu(|ui| {
            menu_style(ui, 260.0);
            menu_title(ui, &side.tabs[i].title());
            let other = if idx == 0 { tr!("Открыть в правой панели", "Open in right pane", "Відкрити в правій панелі") } else { tr!("Открыть в левой панели", "Open in left pane", "Відкрити в лівій панелі") };
            if menu_item_icon(ui, Some(Glyph::Columns), other, "", true, false).clicked() {
                out.actions.push(Action::OpenInOtherPane(idx, path.clone()));
                ui.close();
            }
            if menu_item_icon(ui, Some(Glyph::Plus), tr!("Дублировать вкладку", "Duplicate tab", "Дублювати вкладку"), "", true, false).clicked() {
                select = Some(i);
                duplicate = Some(i);
                ui.close();
            }
            if let Some((site, _)) = quokka_domain::remote::split(&path) {
                menu_sep(ui);
                let text = if is_device(&path) {
                    trf!("Отключить {}", "Disconnect {}", "Відключити {}", site.host)
                } else {
                    trf!("Отключиться от {}", "Disconnect from {}", "Відключитися від {}", site.host)
                };
                if menu_item_icon(ui, Some(Glyph::Unpack), &text, "", true, true).clicked() {
                    out.actions.push(Action::DisconnectFrom(path.clone()));
                    ui.close();
                }
            }
            menu_sep(ui);
            if menu_item_icon(ui, Some(Glyph::Close), tr!("Закрыть вкладку", "Close tab", "Закрити вкладку"), "Ctrl+W", n > 1, false).clicked() {
                close = Some(i);
                ui.close();
            }
        });
    }

    // soft fade at clipped edges so it is clear there are more tabs
    if overflow {
        let fade = |x0: f32, x1: f32, left: bool| {
            let steps = 12;
            for k in 0..steps {
                let t = k as f32 / steps as f32;
                let a = if left { 1.0 - t } else { t };
                let r = Rect::from_min_max(
                    pos2(x0 + (x1 - x0) * t, rect.top() + TOP),
                    pos2(x0 + (x1 - x0) * (t + 1.0 / steps as f32), rect.bottom() - 1.0),
                );
                p.rect_filled(r, 0.0, CARD().gamma_multiply(a * 0.9));
            }
        };
        if side.tab_scroll > 0.5 {
            fade(strip.left(), strip.left() + 24.0, true);
        }
        if side.tab_scroll < max_scroll - 0.5 {
            fade(strip.right() - 24.0, strip.right(), false);
        }
    }

    let plus_x = if overflow { rect.right() - 46.0 } else { (x + 14.0).min(rect.right() - 18.0) };
    let pr = Rect::from_center_size(pos2(plus_x, cy), vec2(24.0, 24.0));
    let presp = ui.interact(pr, Id::unique(("tab-plus", idx)), Sense::click());
    if presp.hovered() {
        p.rect_filled(pr, rad(6.0), HOVER());
    }
    icons::glyph(&p, pr.shrink(5.0), Glyph::Plus, TEXT_SOFT());
    if presp.on_hover_text(tr!("Новая вкладка (Ctrl+T)", "New tab (Ctrl+T)", "Нова вкладка (Ctrl+T)")).clicked() {
        out.actions.push(Action::NewTab);
    }

    // with many tabs: a drop-down listing all of them
    if overflow {
        let lr = Rect::from_center_size(pos2(rect.right() - 18.0, cy), vec2(24.0, 24.0));
        let lresp = ui.interact(lr, Id::unique(("tab-list", idx)), Sense::click());
        if lresp.hovered() {
            p.rect_filled(lr, rad(6.0), HOVER());
        }
        icons::glyph(&p, lr.shrink(6.0), Glyph::ChevronDown, TEXT_SOFT());
        let popup = Id::unique(("tab-list-popup", idx));
        if lresp.clone().on_hover_text(trf!("Все вкладки ({n})", "All tabs ({n})", "Усі вкладки ({n})")).clicked() {
            egui::Popup::toggle_id(ui.ctx(), popup);
        }
        egui::Popup::from_response(&lresp).id(popup).open_memory(None).close_behavior(egui::PopupCloseBehavior::CloseOnClick).show(|ui| {
            ui.set_min_width(260.0);
            egui::ScrollArea::vertical().max_height(popup_max_height(ui, lresp.rect, 420.0)).show(ui, |ui| {
                for i in 0..n {
                    if ui.selectable_label(i == side.cur, side.tabs[i].title()).clicked() {
                        select = Some(i);
                    }
                }
            });
        });
    }

    if let Some(i) = select {
        side.cur = i;
    }
    if let Some(i) = duplicate {
        let dup = side.tabs[i].duplicate();
        side.tabs.insert(i + 1, dup);
        side.cur = i + 1;
    }
    if let Some(i) = close {
        if side.tabs.len() > 1 {
            let closed = side.tabs.remove(i);
            out.actions.push(Action::TabClosed(closed.path));
            if side.cur > i || side.cur >= side.tabs.len() {
                side.cur = side.cur.saturating_sub(1);
            }
        }
    }
}

pub(super) fn tool_btn(ui: &Ui, rect: Rect, id: Id, g: Glyph, enabled: bool) -> Response {
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    p.rect(rect, rad(8.0), if resp.hovered() && enabled { HOVER() } else { CARD() }, Stroke::new(1.0, BORDER()), eframe::egui::StrokeKind::Middle);
    icons::glyph(p, rect.shrink(8.0), g, if enabled { TEXT_SOFT() } else { DISABLED() });
    resp
}

pub(super) fn toolbar(ui: &mut Ui, panel: &mut Panel, idx: usize, rect: Rect, out: &mut PaneOut) {
    let cy = rect.center().y;
    let b = 34.0;
    let mut x = rect.left() + 10.0;
    let specs = [
        (Glyph::ArrowLeft, !panel.back.is_empty(), Action::Back),
        (Glyph::ArrowRight, !panel.forward.is_empty(), Action::Forward),
        (Glyph::ArrowUp, parent_of(&panel.path).is_some(), Action::GoUp),
    ];
    for (k, (g, en, a)) in specs.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, cy - b / 2.0), vec2(b, b));
        if tool_btn(ui, r, Id::unique(("tool", idx, k)), g, en).clicked() {
            out.actions.push(a);
        }
        x += b + 8.0;
    }
    let p = ui.painter().clone();
    p.line_segment([pos2(x + 2.0, cy - 12.0), pos2(x + 2.0, cy + 12.0)], Stroke::new(1.0, BORDER()));
    x += 12.0;

    let rr = Rect::from_min_size(pos2(rect.right() - 10.0 - b, cy - b / 2.0), vec2(b, b));
    if tool_btn(ui, rr, Id::unique(("tool", idx, 9)), Glyph::Refresh, true).on_hover_text(tr!("Обновить (Ctrl+R)", "Refresh (Ctrl+R)", "Оновити (Ctrl+R)")).clicked() {
        out.actions.push(Action::Refresh);
    }

    let crumb_r = Rect::from_min_max(pos2(x, cy - 18.0), pos2(rr.left() - 8.0, cy + 18.0));
    let editing = panel.editing_path.is_some();
    p.rect(crumb_r, rad(8.0), CARD(), Stroke::new(if editing { 1.5 } else { 1.0 }, if editing { BLUE() } else { BORDER() }), eframe::egui::StrokeKind::Middle);

    if let Some(text) = panel.editing_path.as_mut() {
        let tr = crumb_r.shrink2(vec2(12.0, 6.0));
        let r = ui.put(
            tr,
            egui::TextEdit::singleline(text).id(path_edit_id(idx)).frame(egui::Frame::NONE).font(regular(14.5)).text_color(TEXT()),
        );
        if panel.focus_path_edit {
            r.request_focus();
            panel.focus_path_edit = false;
        }
        if r.lost_focus() {
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                let t = panel.editing_path.take().unwrap_or_default();
                out.actions.push(Action::GoTo(PathBuf::from(t.trim())));
            } else {
                panel.editing_path = None;
            }
        }
        return;
    }

    // whole box: double-click to type a path
    let box_resp = ui.interact(crumb_r, Id::unique(("crumb-box", idx)), Sense::click());
    if box_resp.double_clicked() {
        out.actions.push(Action::EditPath);
    }

    // segments
    let mut segs: Vec<(String, PathBuf)> = Vec::new();
    if cfg!(windows) {
        segs.push((tr!("Этот компьютер", "This PC", "Цей ПК").into(), PathBuf::new()));
    }
    if let Some(c) = remote::crumbs(&panel.path) {
        segs.extend(c);
    } else if !panel.is_pc() {
        let mut anc: Vec<PathBuf> = panel.path.ancestors().map(|a| a.to_path_buf()).collect();
        anc.reverse();
        for a in anc {
            let label = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root_label(&a));
            segs.push((label, a));
        }
    }
    let font = regular(14.5);
    let galleys: Vec<_> = segs.iter().map(|(l, _)| p.layout_no_wrap(l.clone(), font.clone(), TEXT())).collect();
    let icon_w = 30.0;
    let chev_w = 20.0;
    let avail = crumb_r.width() - icon_w - 44.0;
    let mut start = 0;
    let total = |s: usize| -> f32 { galleys[s..].iter().map(|g| g.size().x + chev_w).sum::<f32>() + if s > 0 { 24.0 } else { 0.0 } };
    while start + 1 < segs.len() && total(start) > avail {
        start += 1;
    }
    icons::glyph(&p, Rect::from_center_size(pos2(crumb_r.left() + 20.0, cy), vec2(20.0, 20.0)), Glyph::Desktop, BLUE());
    let clip = crumb_r.shrink2(vec2(4.0, 0.0));
    let pc = p.with_clip_rect(Rect::from_min_max(clip.min, pos2(crumb_r.right() - 34.0, clip.max.y)));
    let mut sx = crumb_r.left() + icon_w + 8.0;
    if start > 0 {
        pc.text(pos2(sx, cy), Align2::LEFT_CENTER, "…", font.clone(), MUTED());
        sx += 24.0;
    }
    let last = segs.len() - 1;
    for (i, ((_, path), g)) in segs.iter().zip(galleys).enumerate().skip(start) {
        let gr = Rect::from_min_size(pos2(sx - 4.0, cy - 13.0), vec2(g.size().x + 8.0, 26.0));
        let resp = ui.interact(gr, Id::unique(("crumb", idx, i)), Sense::click());
        if resp.hovered() {
            pc.rect_filled(gr, rad(6.0), HOVER());
        }
        let color = if i == last { TEXT() } else if resp.hovered() { BLUE() } else { TEXT_SOFT() };
        pc.galley(pos2(sx, cy - g.size().y / 2.0), g.clone(), color);
        if resp.clicked() && i != last {
            out.actions.push(Action::GoTo(path.clone()));
        }
        sx += g.size().x;
        if i != last {
            icons::glyph(&pc, Rect::from_center_size(pos2(sx + chev_w / 2.0, cy), vec2(12.0, 12.0)), Glyph::ChevronRight, MUTED());
            sx += chev_w;
        }
    }
    let dr = Rect::from_center_size(pos2(crumb_r.right() - 18.0, cy), vec2(24.0, 24.0));
    let dresp = ui.interact(dr, Id::unique(("crumb-edit", idx)), Sense::click());
    if dresp.hovered() {
        p.rect_filled(dr, rad(6.0), HOVER());
    }
    icons::glyph(&p, dr.shrink(4.0), Glyph::ChevronDown, TEXT_SOFT());
    if dresp.on_hover_text(tr!("Ввести путь (Ctrl+L)", "Enter path (Ctrl+L)", "Ввести шлях (Ctrl+L)")).clicked() {
        out.actions.push(Action::EditPath);
    }
}

pub(super) fn footer(ui: &mut Ui, panel: &Panel, rect: Rect) {
    let p = ui.painter().clone();
    p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, BORDER()));
    let cy = rect.center().y;
    icons::folder(&p, Rect::from_center_size(pos2(rect.left() + 26.0, cy), vec2(20.0, 18.0)));
    let items = panel.visible.iter().filter(|&&i| !panel.all[i].is_parent).count();
    let mut x = p.text(pos2(rect.left() + 44.0, cy), Align2::LEFT_CENTER, items_text(items as u64), regular(14.0), TEXT_SOFT()).right();
    if !panel.marked.is_empty() {
        p.line_segment([pos2(x + 12.0, cy - 9.0), pos2(x + 12.0, cy + 9.0)], Stroke::new(1.0, BORDER()));
        x = p
            .text(
                pos2(x + 24.0, cy),
                Align2::LEFT_CENTER,
                trf!("Выбрано: {} ({})", "Selected: {} ({})", "Вибрано: {} ({})", panel.marked.len(), format_size(panel.marked_size())),
                regular(14.0),
                MARKED_FG(),
            )
            .right();
    }
    if panel.is_loading() {
        p.line_segment([pos2(x + 12.0, cy - 9.0), pos2(x + 12.0, cy + 9.0)], Stroke::new(1.0, BORDER()));
        x = p.text(pos2(x + 24.0, cy), Align2::LEFT_CENTER, tr!("Загрузка…", "Loading…", "Завантаження…"), regular(14.0), MUTED()).right();
    }
    let _ = x;
    let mut rx = rect.right() - 16.0;
    if !panel.is_pc() {
        let r = p.text(pos2(rx, cy), Align2::RIGHT_CENTER, trf!("Всего {}", "Total {}", "Усього {}", format_size(panel.bytes)), regular(14.0), TEXT_SOFT());
        rx = r.left() - 12.0;
        if let Some((total, free)) = panel.disk {
            p.line_segment([pos2(rx, cy - 9.0), pos2(rx, cy + 9.0)], Stroke::new(1.0, BORDER()));
            let used = 1.0 - free as f32 / total.max(1) as f32;
            let br = Rect::from_min_size(pos2(rx - 12.0 - 60.0, cy - 3.0), vec2(60.0, 6.0));
            icons::bar(&p, br, used, if used > 0.9 { RED } else { BLUE() });
            p.text(pos2(br.left() - 8.0, cy), Align2::RIGHT_CENTER, trf!("Свободно {}", "{} free", "Вільно {}", format_size(free)), regular(14.0), TEXT_SOFT());
        }
    }
}

impl QuokkaApp {
    pub(super) fn central(&mut self, ui: &mut egui::Ui) {
        let idle = self.idle();
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(CARD())).show(ui, |ui| {
            let r = ui.max_rect();
            let mut outs = Vec::new();
            self.pane_rects = [None, None];
            self.zones = [None, None];
            // quick view takes the other pane's place, even in single-pane mode
            if let Some(q) = &mut self.quick_view {
                q.side = 1 - self.active;
            }
            let qv_side = self.quick_view.as_ref().map(|q| q.side);
            if self.settings.dual || qv_side.is_some() {
                let mid = r.center().x.round();
                ui.painter().line_segment([pos2(mid, r.top()), pos2(mid, r.bottom())], Stroke::new(1.0, BORDER()));
                let rects = [
                    Rect::from_min_max(r.min, pos2(mid - 0.5, r.max.y)),
                    Rect::from_min_max(pos2(mid + 0.5, r.min.y), r.max),
                ];
                for (i, pr) in rects.into_iter().enumerate() {
                    if Some(i) == qv_side {
                        let panel = self.sides[1 - i].panel();
                        let icons = self.settings.associated_icons.then_some(&mut self.file_icons);
                        if let Some(q) = &mut self.quick_view {
                            #[allow(deprecated)]
                            ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(pr), |ui| q.ui(ui, pr, panel, icons));
                        }
                        continue;
                    }
                    let active = self.active == i;
                    self.pane_rects[i] = Some(pr);
                    #[allow(deprecated)]
                    let out = ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(pr), |ui| pane_ui(ui, &mut self.sides[i], active, i, &mut self.settings.col_widths[i], &mut self.settings.columns[i], self.settings.associated_icons.then_some(&mut self.file_icons))).inner;
                    outs.push((i, out));
                }
            } else {
                let i = self.active;
                self.pane_rects[i] = Some(r);
                #[allow(deprecated)]
                let out = ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(r), |ui| pane_ui(ui, &mut self.sides[i], true, i, &mut self.settings.col_widths[i], &mut self.settings.columns[i], self.settings.associated_icons.then_some(&mut self.file_icons))).inner;
                outs.push((i, out));
            }
            for (i, out) in &mut outs {
                self.zones[*i] = Some(std::mem::take(&mut out.zone));
            }
            if outs.iter().any(|(_, o)| o.cols_changed) {
                self.save_settings();
            }
            if idle {
                for (i, out) in outs {
                    if let Some(sources) = out.drag_start {
                        self.active = i;
                        self.file_drag = Some(drag::FileDrag { sources, from: i });
                    }
                    if out.clicked || !out.actions.is_empty() {
                        self.active = i;
                    }
                    self.actions.extend(out.actions);
                }
            }
        });
    }
}
