//! The file table: column header with sorting and resizing, virtual rows, rubber-band selection, row clicks.

use quokka_domain::{tr, trf};
use super::*;

/// Brief launch acknowledgement; the OS does not report when the external app is ready.
#[derive(Clone)]
pub(super) struct OpenFeedback {
    pub(super) path: PathBuf,
    pub(super) started: f64,
}

pub(super) const OPEN_FEEDBACK_SECS: f64 = 1.2;

pub(super) fn open_feedback_id() -> Id {
    Id::unique("file-open-feedback")
}

/// egui counts double clicks globally, without checking the clicked row, and turns a
/// quick second double click (e.g. «..» twice in a row) into a triple click. So rows
/// pair their clicks themselves: row, time and spot of the last plain click.
#[derive(Clone, Default)]
pub(super) struct RowClicks {
    pub(super) previous: Option<(Id, f64, egui::Pos2)>,
    pub(super) current: Option<(Id, f64, egui::Pos2)>,
}

/// How far (in points) the second click of a double click may land from the first:
/// a hand tremor, not a click on another part of the same wide row.
pub(super) const DOUBLE_CLICK_DIST: f32 = 6.0;

pub(super) fn begin_row_clicks(ctx: &egui::Context) {
    if ctx.input(|i| i.pointer.any_click() || i.pointer.is_decidedly_dragging()) {
        ctx.data_mut(|d| {
            let clicks = d.get_temp_mut_or_default::<RowClicks>(Id::unique("row-clicks"));
            clicks.previous = clicks.current.take();
        });
    }
}

pub(super) fn row_double_clicked(resp: &Response, target: Id) -> bool {
    if !resp.clicked() {
        return false;
    }
    let (plain, now, releases, pointer) = resp.ctx.input(|i| {
        let releases: Vec<egui::Pos2> = i.events.iter().filter_map(|e| match e {
            egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: false, pos, .. } => Some(*pos),
            _ => None,
        }).collect();
        (!i.modifiers.any(), i.time, releases, i.pointer.interact_pos())
    });
    let Some(pos) = releases.last().copied().or(pointer) else { return false };
    let near = |a: egui::Pos2| a.distance(pos) <= DOUBLE_CLICK_DIST;
    let delay = resp.ctx.options(|o| o.input_options.max_double_click_delay);
    // A slow frame (e.g. a folder still loading after «..») can deliver both clicks
    // at once; the row then sees a single `clicked()`. Ask egui before `data_mut`:
    // `double_clicked()` locks the context too and would deadlock inside it.
    let both_in_frame = releases.len() >= 2 && near(releases[releases.len() - 2]) && resp.double_clicked();
    resp.ctx.data_mut(|d| {
        let clicks = d.get_temp_mut_or_default::<RowClicks>(Id::unique("row-clicks"));
        let paired = clicks.previous.is_some_and(|(id, t, p)| id == target && now - t <= delay && near(p));
        let open = plain && (paired || both_in_frame);
        // Modified clicks select files and must also break the opening sequence;
        // after opening, the next click starts a fresh pair.
        clicks.current = (plain && !open).then_some((target, now, pos));
        open
    })
}

pub(super) struct Cols {
    pub(super) name: (f32, f32),
    pub(super) modified: Option<(f32, f32)>,
    pub(super) size: Option<(f32, f32)>,
    pub(super) kind: Option<(f32, f32)>,
    pub(super) extra: [Option<(f32, f32)>; 4],
}

/// Leave room for the file icon when the pane is narrower than its columns.
pub(super) const MIN_NAME_W: f32 = 48.0;

impl Cols {
    pub(super) fn content_width(width: f32, widths: &[f32; config::COLUMN_COUNT - 1], layout: &config::ColumnLayout) -> f32 {
        let used: f32 = (1..config::COLUMN_COUNT).filter(|id| layout.visible[*id]).map(|id| widths[id - 1]).sum();
        width.max(used + MIN_NAME_W)
    }

    #[cfg(test)]
    pub(super) fn new(r: Rect, widths: &[f32; config::COLUMN_COUNT - 1]) -> Self {
        Self::layout(r, widths, &config::ColumnLayout::default())
    }

    pub(super) fn layout(r: Rect, widths: &[f32; config::COLUMN_COUNT - 1], layout: &config::ColumnLayout) -> Self {
        let visible = layout.visible;
        let used: f32 = (1..config::COLUMN_COUNT).filter(|id| visible[*id]).map(|id| widths[id - 1]).sum();
        let mut cells = [None; config::COLUMN_COUNT];
        let mut left = r.left();
        for id in layout.order {
            if id == 0 || visible[id] {
                let width = if id == 0 { (r.width() - used).max(MIN_NAME_W) } else { widths[id - 1] };
                cells[id] = Some((left, left + width));
                left += width;
            }
        }
        Self { name: cells[0].unwrap(), modified: cells[1], size: cells[2], kind: cells[3], extra: [cells[4], cells[5], cells[6], cells[7]] }
    }

    pub(super) fn cell(&self, id: usize) -> Option<(f32, f32)> {
        match id { 0 => Some(self.name), 1 => self.modified, 2 => self.size, 3 => self.kind, _ => self.extra[id - 4] }
    }
}

/// Right-click menu for the empty area of the file list.
pub(super) fn empty_menu(resp: Response, panel: &mut Panel, out: &mut PaneOut) {
    let is_pc = panel.is_pc();
    resp.context_menu(|ui| {
        menu_style(ui, 260.0);
        menu_scroll(ui, |ui| empty_menu_items(ui, panel, out, is_pc));
    });
}

pub(super) fn empty_menu_items(ui: &mut Ui, panel: &mut Panel, out: &mut PaneOut, is_pc: bool) {
    {
        let mut item = |ui: &mut Ui, g: Glyph, text: &str, key: &str, enabled: bool, a: Action| {
            let key = hotkeys::menu_key(&a, key);
            let r = menu_item_icon(ui, Some(g), text, &key, enabled, false);
            if r.clicked() {
                out.actions.push(a);
                ui.close();
            }
        };
        item(ui, Glyph::FolderPlus, tr!("Новая папка", "New folder", "Нова папка"), "F7", !is_pc, Action::MkDir);
        item(ui, Glyph::Document, tr!("Новый файл", "New file", "Новий файл"), "F9", !is_pc, Action::NewFile);
        if cfg!(windows) {
            item(ui, Glyph::Plus, tr!("Создать", "New", "Створити"), "›", !is_pc, Action::CreateWindows);
        }
        item(ui, Glyph::Clipboard, tr!("Вставить", "Paste", "Вставити"), "Ctrl+V", !is_pc, Action::ClipboardPaste);
        menu_sep(ui);
        item(ui, Glyph::Drive, tr!("Размеры всех папок", "Sizes of all folders", "Розміри всіх папок"), "", !is_pc, Action::CalculateAllSizes);
        item(ui, Glyph::Close, tr!("Отменить расчёт размеров", "Cancel size calculation", "Скасувати обчислення розмірів"), "", !panel.folder_sizes.pending.is_empty(), Action::CancelSizes);
        menu_sep(ui);
        item(ui, Glyph::Check, tr!("Выделить всё", "Select all", "Виділити все"), "Ctrl+A", true, Action::MarkAll);
        item(ui, Glyph::Minus, tr!("Снять выделение", "Clear selection", "Зняти виділення"), "Esc", !panel.marked.is_empty(), Action::ClearMarks);
        menu_sep(ui);
        ui.menu_button(RichText::new(tr!("Сортировка", "Sort", "Сортування")).color(TEXT()), |ui| {
            menu_style(ui, 210.0);
            for (label, key) in [
                (tr!("По имени", "By name", "За ім’ям"), SortKey::Name),
                (tr!("По дате изменения", "By date modified", "За датою змінення"), SortKey::Modified),
                (tr!("По размеру", "By size", "За розміром"), SortKey::Size),
                (tr!("По типу", "By type", "За типом"), SortKey::Type),
                                (tr!("По дате создания", "By date created", "За датою створення"), SortKey::Created),
                                (tr!("По дате доступа", "By date accessed", "За датою доступу"), SortKey::Accessed),
                                (tr!("По расширению", "By extension", "За розширенням"), SortKey::Extension),
                                (tr!("По атрибутам", "By attributes", "За атрибутами"), SortKey::Attributes),
            ] {
                let on = panel.sort == key;
                let arrow = if on { if panel.asc { "  ↑" } else { "  ↓" } } else { "" };
                let text = format!("{label}{arrow}");
                if menu_item_icon(ui, on.then_some(Glyph::Check), &text, "", true, false).clicked() {
                    panel.set_sort(key);
                    ui.close();
                }
            }
        });
        item(ui, Glyph::Search, tr!("Найти файлы…", "Find files…", "Знайти файли…"), "Alt+F7", true, Action::FindFiles);
        item(ui, Glyph::Refresh, tr!("Обновить", "Refresh", "Оновити"), "Ctrl+R", true, Action::Refresh);
        item(ui, Glyph::Eye, if panel.show_hidden { tr!("Не показывать скрытые", "Don’t show hidden", "Не показувати приховані") } else { tr!("Показывать скрытые", "Show hidden", "Показувати приховані") }, "F11", true, Action::ToggleHidden);
        menu_sep(ui);
        item(ui, Glyph::Star, tr!("Добавить эту папку в избранное…", "Add this folder to favorites…", "Додати цю папку до вибраного…"), "", true, Action::AddCurrentFavorite);
        item(ui, Glyph::Folder, tr!("Открыть в Проводнике", "Open in Explorer", "Відкрити в Провіднику"), "", !is_pc, Action::OpenInExplorer);
        item(ui, Glyph::Pencil, tr!("Ввести путь", "Enter path", "Ввести шлях"), "Ctrl+L", true, Action::EditPath);
        if remote::is_sftp(&panel.path) {
            item(ui, Glyph::Terminal, tr!("SSH-терминал", "SSH terminal", "SSH-термінал"), "Ctrl+Shift+P", true, Action::OpenTerminal);
        }
        if cfg!(windows) {
            menu_sep(ui);
            item(ui, Glyph::Windows, tr!("Показать меню Windows", "Show Windows menu", "Показати меню Windows"), "", !is_pc, Action::FolderWindowsMenu);
            item(ui, Glyph::Info, tr!("Свойства папки", "Folder properties", "Властивості папки"), "", !is_pc, Action::FolderProperties);
        }
    }
}

/// Begin a rubber-band selection at screen y `press_y`.
pub(super) fn start_band(panel: &mut Panel, press_y: f32, rows_r: Rect, keep: bool) {
    panel.selecting = true;
    panel.drag_base = if keep { panel.marked.clone() } else { Default::default() };
    panel.drag_start_y = (press_y - rows_r.top() + panel.scroll_offset).max(0.0);
}

#[derive(Clone, Copy)]
pub(super) struct ColumnDrag {
    pub(super) pointer_x: f32,
    pub(super) width: f32,
    pub(super) max_width: f32,
    pub(super) direction: f32,
}

impl ColumnDrag {
    pub(super) fn width_at(self, pointer_x: f32) -> f32 {
        (self.width + (self.pointer_x - pointer_x) * self.direction)
            .clamp(config::MIN_COL_WIDTH, self.max_width)
    }
}

/// Drag handles on the left edge of «Изменён», «Размер», «Тип»: dragging left widens
/// the column, «Имя» takes whatever is left. Double-click restores the default width.
pub(super) fn resize_columns(ui: &mut Ui, idx: usize, head: Rect, widths: &mut [f32; config::COLUMN_COUNT - 1], layout: &config::ColumnLayout, out: &mut PaneOut) {
    let cols = Cols::layout(head, widths, layout);
    let mut edges = Vec::new();
    for id in 1..config::COLUMN_COUNT {
        if let Some((left, right)) = cols.cell(id) {
            let before_name = right <= cols.name.0;
            edges.push((id - 1, if before_name { right } else { left }, if before_name { -1.0 } else { 1.0 }));
        }
    }
    let name_w = cols.name.1 - cols.name.0;
    let mut hot = None;
    for (k, x, direction) in edges {
        let grip = Rect::from_min_max(pos2(x - 5.0, head.top()), pos2(x + 5.0, head.bottom()));
        let resp = ui.interact(grip, Id::unique(("col-grip", idx, k)), Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            hot = Some(k);
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let drag_id = Id::unique(("column-drag", idx));
        if resp.drag_started() {
            let pointer_x = ui.input(|i| i.pointer.press_origin()).map_or(x, |p| p.x);
            // Widths of non-name columns are independent of the pane width.
            let width = cols.cell(k + 1).map(|c| c.1 - c.0).unwrap_or(widths[k]);
            let drag = ColumnDrag {
                pointer_x,
                width,
                max_width: (width + (name_w - MIN_NAME_W).max(0.0)).max(config::MIN_COL_WIDTH),
                direction,
            };
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));
        }
        if resp.dragged() || resp.drag_stopped() {
            if let (Some(drag), Some(pointer)) = (
                ui.ctx().data(|d| d.get_temp::<ColumnDrag>(drag_id)),
                resp.interact_pointer_pos(),
            ) {
                widths[k] = drag.width_at(pointer.x);
            }
        }
        if resp.double_clicked() {
            widths[k] = config::DEFAULT_COL_WIDTHS[k];
            out.cols_changed = true;
        }
        if resp.drag_stopped() {
            ui.ctx().data_mut(|d| d.remove::<ColumnDrag>(drag_id));
            out.cols_changed = true;
        }
    }
    ui.ctx().memory_mut(|m| match hot {
        Some(k) => {
            m.data.insert_temp(Id::unique(("col-grip-hot", idx)), k);
        }
        None => m.data.remove::<usize>(Id::unique(("col-grip-hot", idx))),
    });
}

pub(super) fn column_label(id: usize) -> &'static str {
    match id {
        0 => tr!("Имя", "Name", "Ім’я"),
        1 => tr!("Изменён", "Modified", "Змінено"),
        2 => tr!("Размер", "Size", "Розмір"),
        3 => tr!("Тип", "Type", "Тип"),
        4 => tr!("Создан", "Created", "Створено"),
        5 => tr!("Дата доступа", "Accessed", "Дата доступу"),
        6 => tr!("Расширение", "Extension", "Розширення"),
        _ => tr!("Атрибуты", "Attributes", "Атрибути"),
    }
}

pub(super) fn column_sort(id: usize) -> SortKey {
    [SortKey::Name, SortKey::Modified, SortKey::Size, SortKey::Type,
        SortKey::Created, SortKey::Accessed, SortKey::Extension, SortKey::Attributes][id]
}

pub(super) fn header_menu(resp: Response, idx: usize, widths: &mut [f32; config::COLUMN_COUNT - 1], out: &mut PaneOut) {
    resp.context_menu(|ui| {
        menu_style(ui, 280.0);
        if menu_item_icon(ui, Some(Glyph::Columns), tr!("Настроить колонки…", "Configure columns…", "Налаштувати стовпці…"), "", true, false).clicked() {
            out.actions.push(Action::ConfigureColumns(idx));
            ui.close();
        }
        ui.separator();
        let changed = *widths != config::DEFAULT_COL_WIDTHS;
        if menu_item_icon(ui, None, tr!("Сбросить ширину колонок", "Reset column widths", "Скинути ширину стовпців"), "", changed, false).clicked() {
            *widths = config::DEFAULT_COL_WIDTHS;
            out.cols_changed = true;
            ui.close();
        }
    });
}

pub(super) fn sort_arrow(p: &egui::Painter, at: egui::Pos2, asc: bool) {
    let (a, b, c) = if asc {
        (at + vec2(-4.5, 2.5), at + vec2(4.5, 2.5), at + vec2(0.0, -3.0))
    } else {
        (at + vec2(-4.5, -2.5), at + vec2(4.5, -2.5), at + vec2(0.0, 3.0))
    };
    p.add(egui::Shape::convex_polygon(vec![a, b, c], TEXT_SOFT(), Stroke::NONE));
}

pub(super) fn table(ui: &mut Ui, panel: &mut Panel, active: bool, idx: usize, rect: Rect, col_widths: &mut [f32; config::COLUMN_COUNT - 1], layout: &mut config::ColumnLayout, out: &mut PaneOut, file_icons: Option<&mut crate::file_icons::FileIcons>) {
    let content_width = Cols::content_width(rect.width(), col_widths, layout);
    #[allow(deprecated)]
    ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::ScrollArea::horizontal().id_salt(("columns-scroll", idx))
            .auto_shrink([false, false]).scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() }).show(ui, |ui| {
                ui.set_min_width(content_width);
                let (content, _) = ui.allocate_exact_size(vec2(content_width, ui.available_height()), Sense::hover());
                #[allow(deprecated)]
                ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(content), |ui| {
                    table_content(ui, panel, active, idx, content, col_widths, layout, out, file_icons);
                });
            });
    });
}

pub(super) fn table_content(ui: &mut Ui, panel: &mut Panel, active: bool, idx: usize, rect: Rect, col_widths: &mut [f32; config::COLUMN_COUNT - 1], layout: &mut config::ColumnLayout, out: &mut PaneOut, mut file_icons: Option<&mut crate::file_icons::FileIcons>) {
    let opening = ui.ctx().data(|d| d.get_temp::<OpenFeedback>(open_feedback_id()));
    let now = ui.input(|i| i.time);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    resize_columns(ui, idx, head, col_widths, layout, out);
    let cols = Cols::layout(head, col_widths, layout);
    let p = ui.painter().clone();
    p.rect_filled(head, rad(8.0), HEADER_BG());

    let header_cols: Vec<_> = layout.order.into_iter().filter_map(|id| {
        let key = column_sort(id);
        cols.cell(id).map(|cell| (id, column_label(id), key, cell))
    }).collect();
    let grip_hot = |k: usize| ui.ctx().memory(|m| m.data.get_temp::<usize>(Id::unique(("col-grip-hot", idx)))) == Some(k);
    for (k, (id, label, key, (x0, x1))) in header_cols.into_iter().enumerate() {
        // leave the column edges to the resize grips (see `resize_columns`)
        let cr = Rect::from_min_max(pos2(x0 + 5.0, head.top()), pos2(x1 - 5.0, head.bottom()));
        let resp = ui.interact(cr, Id::unique(("head", idx, k)), Sense::click());
        if k > 0 {
            let col = id.checked_sub(1);
            let (h, c) = if col.is_some_and(grip_hot) { (13.0, BLUE()) } else { (9.0, BORDER()) };
            p.line_segment([pos2(x0, head.center().y - h), pos2(x0, head.center().y + h)], Stroke::new(if c == BLUE() { 2.0 } else { 1.0 }, c));
        }
        let tx = if k == 0 { x0 + 11.0 } else { x0 + 12.0 };
        let hp = p.with_clip_rect(p.clip_rect().intersect(Rect::from_min_max(pos2(x0, head.top()), pos2(x1, head.bottom()))));
        let sorted = panel.sort == key;
        let available = (x1 - tx - 8.0 - if sorted { 18.0 } else { 0.0 }).max(0.0);
        let shown = elide_with_suffix(&hp, label, &regular(11.5), available, "...");
        hp.text(pos2(tx, head.center().y), Align2::LEFT_CENTER, &shown, regular(11.5), if resp.hovered() { BLUE() } else { TEXT_SOFT() });
        if shown != label { resp.clone().on_hover_text(label); }
        if sorted {
            sort_arrow(&hp, pos2(x1 - 12.0, head.center().y), panel.asc);
        }
        if resp.clicked() {
            panel.set_sort(key);
        }
        header_menu(resp, idx, col_widths, out);
    }

    let rows_r = Rect::from_min_max(pos2(rect.left(), head.bottom() + 4.0), rect.max);
    out.zone.folder = if panel.results.is_some() { None } else { Some(panel.path.clone()).filter(|p| !p.as_os_str().is_empty()) };
    let n = panel.visible.len();
    if n == 0 || panel.error.is_some() {
        let msg = match &panel.error {
            Some(e) => trf!("Не удалось прочитать папку: {e}", "Failed to read the folder: {e}", "Не вдалося прочитати папку: {e}"),
            None if panel.is_loading() => tr!("Загрузка…", "Loading…", "Завантаження…").into(),
            None if panel.filter_error.is_some() => panel.filter_error.clone().unwrap_or_default(),
            None if !panel.filter.is_empty() => tr!("Ничего не найдено", "Nothing found", "Нічого не знайдено").into(),
            None => tr!("Папка пуста", "Folder is empty", "Папка порожня").into(),
        };
        p.text(
            pos2(rows_r.center().x, rows_r.top() + 60.0),
            Align2::CENTER_CENTER,
            msg,
            regular(12.5),
            if panel.error.is_some() || panel.filter_error.is_some() { RED } else { MUTED() },
        );
        if n == 0 {
            let empty = ui.interact(rows_r, Id::unique(("rows-bg", idx)), Sense::click());
            empty_menu(empty, panel, out);
            return;
        }
    }

    let mut sa = egui::ScrollArea::vertical().id_salt(("rows", idx)).auto_shrink([false, false]).scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() });

    // ── rubber-band selection: press on empty space (or on a row) and drag ──
    let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
    let (primary_down, pointer, press) =
        ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos(), i.pointer.press_origin()));
    // background catcher: registered before the rows, so rows win where they exist
    // and this one gets the empty area below the last row.
    let empty = ui.interact(rows_r, Id::unique(("rows-bg", idx)), Sense::click_and_drag());
    if empty.drag_started_by(egui::PointerButton::Primary) {
        start_band(panel, press.map_or(rows_r.top(), |p| p.y), rows_r, ctrl);
    }
    if empty.clicked() && !ctrl && !shift {
        panel.marked.clear();
    }
    empty_menu(empty, panel, out);
    let mut band: Option<(f32, f32)> = None;
    if panel.selecting {
        match pointer {
            Some(pos) if primary_down => {
                // auto-scroll when the pointer leaves the list vertically
                let max_off = (n as f32 * ROW_H - panel.view_height).max(0.0);
                let mut off = panel.scroll_offset;
                if pos.y < rows_r.top() + 6.0 {
                    off -= ((rows_r.top() + 6.0 - pos.y) * 0.4).clamp(3.0, 40.0);
                } else if pos.y > rows_r.bottom() - 6.0 {
                    off += ((pos.y - rows_r.bottom() + 6.0) * 0.4).clamp(3.0, 40.0);
                }
                let off = off.clamp(0.0, max_off);
                if off != panel.scroll_offset {
                    sa = sa.vertical_scroll_offset(off);
                    panel.scroll_offset = off;
                }
                ui.ctx().request_repaint();
                let cur_y = (pos.y.clamp(rows_r.top(), rows_r.bottom()) - rows_r.top() + off).max(0.0);
                let (y0, y1) = (panel.drag_start_y.min(cur_y), panel.drag_start_y.max(cur_y));
                panel.marked = panel.drag_base.clone();
                let first = (y0 / ROW_H) as usize;
                if first < n {
                    let last = ((y1 / ROW_H) as usize).min(n - 1);
                    panel.mark_range(first, last);
                    panel.cursor = ((cur_y / ROW_H) as usize).min(n - 1);
                }
                band = Some((panel.drag_start_y - off + rows_r.top(), cur_y - off + rows_r.top()));
            }
            _ => panel.selecting = false,
        }
    }

    if panel.ensure_visible && !panel.selecting {
        let y = panel.cursor as f32 * ROW_H;
        let mut off = panel.scroll_offset;
        if y < off {
            off = y;
        } else if y + ROW_H > off + panel.view_height {
            off = y + ROW_H - panel.view_height;
        }
        sa = sa.vertical_scroll_offset(off.max(0.0));
        panel.ensure_visible = false;
    }
    #[allow(deprecated)]
    let sa_out = ui
        .scope_builder(eframe::egui::UiBuilder::new().max_rect(rows_r), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // No spring past the edge: the bounds egui checks are last frame's, so a jump
            // into a longer list (e.g. "Go to file" from search while the folder was
            // loading) would count as overscroll and animate away from the file.
            ui.spacing_mut().scroll.kinetic.rubber_band = false;
            sa.show_rows(ui, ROW_H, n, |ui, range| {
                for i in range {
                    let e = panel.all[panel.visible[i]].clone();
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click_and_drag());
                    if e.is_dir {
                        out.zone.rows.push((rect.intersect(rows_r).intersect(ui.clip_rect()), e.path.clone()));
                    }
                    let pr = ui.painter();
                    let is_cur = i == panel.cursor;
                    let is_marked = panel.marked.contains(&e.path);
                    let bg = rect.shrink2(vec2(0.0, 1.0));
                    if is_cur {
                        pr.rect_filled(bg, rad(6.0), if active { SEL_ACTIVE() } else { SEL_INACTIVE() });
                    } else if is_marked {
                        pr.rect_filled(bg, rad(6.0), MARKED_BG());
                    } else if resp.hovered() {
                        pr.rect_filled(bg, rad(6.0), HOVER());
                    }
                    let open_age = opening.as_ref().filter(|o| o.path == e.path)
                        .map(|o| (now - o.started).max(0.0) as f32)
                        .filter(|age| *age < OPEN_FEEDBACK_SECS as f32);
                    let open_fade = open_age.map_or(0.0, |age| {
                        ((OPEN_FEEDBACK_SECS as f32 - age) / 0.3).clamp(0.0, 1.0)
                    });
                    if let Some(age) = open_age {
                        let pulse = (1.0 - age / OPEN_FEEDBACK_SECS as f32).powi(2);
                        pr.rect_filled(bg, rad(6.0), BLUE().gamma_multiply(0.16 * pulse));
                        let stripe = Rect::from_min_size(bg.min + vec2(2.0, 4.0), vec2(3.0, bg.height() - 8.0));
                        pr.rect_filled(stripe, rad(2.0), BLUE().gamma_multiply(open_fade));
                    }
                    if !is_cur {
                        pr.line_segment(
                            [pos2(rect.left() + 10.0, rect.bottom() - 0.5), pos2(rect.right() - 10.0, rect.bottom() - 0.5)],
                            Stroke::new(1.0, ROW_LINE()),
                        );
                    }
                    let cy = rect.center().y;
                    let bounce = open_age.map_or(0.0, |age| {
                        ((age / 0.32).clamp(0.0, 1.0) * std::f32::consts::PI).sin() * 2.0
                    });
                    let ir = Rect::from_center_size(pos2(cols.name.0 + 20.0, cy), vec2(18.0 + bounce, 18.0 + bounce));
                    if e.is_parent {
                        icons::parent(pr, ir);
                    } else if e.is_drive {
                        icons::drive(pr, ir);
                    } else if e.is_dir {
                        icons::folder(pr, ir);
                    } else {
                        crate::file_icons::paint(file_icons.as_deref_mut(), pr, ir, &e.path, e.kind, &e.ext);
                    }
                    let show_open_status = open_age.is_some() && cols.name.1 - cols.name.0 >= 300.0;
                    let status_width = if show_open_status { 110.0 } else { 0.0 };
                    let name_clip = Rect::from_min_max(pos2(cols.name.0, rect.top()), pos2(cols.name.1 - 8.0 - status_width, rect.bottom()));
                    if let Some(age) = open_age {
                        let status = pr.with_clip_rect(pr.clip_rect().intersect(Rect::from_min_max(
                            pos2(cols.name.0, rect.top()), pos2(cols.name.1 - 8.0, rect.bottom()),
                        )));
                        let center = if show_open_status { pos2(cols.name.1 - 107.0, cy) } else { ir.center() };
                        let radius = if show_open_status { 4.0 } else { 12.0 };
                        let points = (0..=20).map(|step| {
                            let angle = age * 8.0 + step as f32 / 20.0 * std::f32::consts::PI * 1.5;
                            center + vec2(angle.cos(), angle.sin()) * radius
                        }).collect();
                        status.add(egui::Shape::line(points, Stroke::new(1.7, BLUE().gamma_multiply(open_fade))));
                        if show_open_status {
                            status.text(pos2(center.x + 11.0, cy), Align2::LEFT_CENTER,
                                tr!("Открывается…", "Opening…", "Відкривається…"), regular(11.0), BLUE().gamma_multiply(open_fade));
                        }
                    }
                    let name_color = if is_marked {
                        MARKED_FG()
                    } else if e.hidden {
                        MUTED()
                    } else {
                        TEXT()
                    };
                    let label = if e.is_drive { trf!("Локальный диск ({})", "Local Disk ({})", "Локальний диск ({})", e.name) } else { e.name.clone() };
                    let name_font = if is_marked { semibold(12.0) } else { regular(12.0) };
                    let name_x = cols.name.0 + 36.0;
                    let shown = elide_right(pr, &label, &name_font, name_clip.right() - name_x);
                    let elided = shown != label;
                    let text_r = pr.with_clip_rect(name_clip.intersect(pr.clip_rect())).text(
                        pos2(name_x, cy),
                        Align2::LEFT_CENTER,
                        shown,
                        name_font,
                        name_color,
                    );
                    if elided && ui.rect_contains_pointer(text_r) {
                        resp.clone().on_hover_text(label);
                    }
                    if resp.drag_started_by(egui::PointerButton::Primary) {
                        // by the icon or the name, or anywhere on a marked row (as in
                        // Explorer): drag the files; elsewhere: selection band
                        let grip = ir.union(text_r).expand2(vec2(6.0, 4.0)).intersect(name_clip);
                        let draggable = !e.is_parent && !e.is_drive && !panel.selecting;
                        let on_grip = press.is_some_and(|p| grip.contains(p));
                        if draggable && (on_grip || is_marked) {
                            let sources = if panel.marked.contains(&e.path) { panel.targets() } else { vec![e.path.clone()] };
                            panel.cursor = i;
                            out.drag_start = Some(sources);
                        } else {
                            start_band(panel, press.map_or(rect.center().y, |p| p.y), rows_r, ctrl);
                        }
                    }
                    if let Some((x0, x1)) = cols.modified {
                        let t = if e.is_parent || e.is_drive { String::new() } else { format_time(e.modified) };
                        let t = elide_right(pr, &t, &regular(11.5), x1 - x0 - 22.0);
                        pr.with_clip_rect(pr.clip_rect().intersect(Rect::from_min_max(pos2(x0, rect.top()), pos2(x1, rect.bottom()))))
                            .text(pos2(x0 + 12.0, cy), Align2::LEFT_CENTER, t, regular(11.5), TEXT_SOFT());
                    }
                    let size_txt = if e.is_parent {
                        String::new()
                    } else if e.is_dir && !e.is_drive {
                        if panel.folder_sizes.pending.contains(&e.path) {
                            "…".into()
                        } else if let Some(size) = panel.folder_sizes.sizes.get(&e.path) {
                            if size.skipped > 0 { format!("≥ {}", format_size(size.bytes)) }
                            else { format_size(size.bytes) }
                        } else { "—".into() }
                    } else {
                        format_size(e.size)
                    };
                    if let Some(size) = cols.size {
                        let size_txt = elide_right(pr, &size_txt, &regular(11.5), size.1 - size.0 - 24.0);
                        pr.text(pos2(size.1 - 16.0, cy), Align2::RIGHT_CENTER, size_txt, regular(11.5), TEXT_SOFT());
                        if e.is_dir && !e.is_parent && !e.is_drive {
                            let cell = Rect::from_min_max(pos2(size.0, rect.top()), pos2(size.1, rect.bottom()));
                            if let Some(size) = panel.folder_sizes.sizes.get(&e.path) {
                                let hint = if size.skipped > 0 {
                                    trf!("Неполный размер: {} байт. Пропущено недоступных объектов или ссылок: {}", "Incomplete size: {} bytes. Inaccessible items or links skipped: {}", "Неповний розмір: {} байтів. Пропущено недоступних об’єктів або посилань: {}", size.bytes, size.skipped)
                                } else { trf!("{} байт, включая вложенные и скрытые файлы", "{} bytes, including nested and hidden files", "{} байтів, включно з вкладеними й прихованими файлами", size.bytes) };
                                if ui.rect_contains_pointer(cell) { resp.clone().on_hover_text(hint); }
                            }
                        }
                    }
                    for id in 4..config::COLUMN_COUNT {
                        if let Some((x0, x1)) = cols.cell(id) {
                            let text = if e.is_parent || e.is_drive { String::new() } else {
                                match id {
                                    4 => format_time(e.created),
                                    5 => format_time(e.accessed),
                                    6 => e.ext.clone(),
                                    _ => e.attributes.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "—".into()),
                                }
                            };
                            let text = elide_right(pr, &text, &regular(11.5), x1 - x0 - 22.0);
                            pr.with_clip_rect(pr.clip_rect().intersect(Rect::from_min_max(pos2(x0, rect.top()), pos2(x1, rect.bottom()))))
                                .text(pos2(x0 + 12.0, cy), Align2::LEFT_CENTER, text, regular(11.5), TEXT_SOFT());
                        }
                    }
                    if let Some((x0, x1)) = cols.kind {
                        let kind_txt = elide_right(pr, &e.type_name, &regular(11.5), x1 - x0 - 22.0);
                        pr.with_clip_rect(pr.clip_rect().intersect(Rect::from_min_max(pos2(x0, rect.top()), pos2(x1 - 4.0, rect.bottom()))))
                            .text(pos2(x0 + 12.0, cy), Align2::LEFT_CENTER, kind_txt, regular(11.5), TEXT_SOFT());
                    }

                    if resp.clicked() || resp.secondary_clicked() {
                        if resp.clicked() && ctrl {
                            panel.toggle_mark(i);
                        } else if resp.clicked() && shift {
                            let c = panel.cursor;
                            panel.mark_range(c, i);
                        }
                        panel.cursor = i;
                    }
                    if row_double_clicked(&resp, Id::unique(("file-row", idx, &panel.path, &e.path))) {
                        panel.cursor = i;
                        out.actions.push(Action::Open);
                    }
                    resp.context_menu(|ui| {
                        menu_style(ui, 280.0);
                        let fav = if e.is_dir && !e.is_parent {
                            tr!("Добавить в избранное…\tCtrl+D", "Add to favorites…\tCtrl+D", "Додати до вибраного…\tCtrl+D")
                        } else {
                            tr!("Добавить эту папку в избранное…\tCtrl+D", "Add this folder to favorites…\tCtrl+D", "Додати цю папку до вибраного…\tCtrl+D")
                        };
                        let mut items: Vec<(&str, Glyph, Action)> = vec![
                            (tr!("Открыть\tEnter", "Open\tEnter", "Відкрити\tEnter"), Glyph::ArrowRight, Action::Open),
                            (tr!("Просмотр\tF3", "View\tF3", "Перегляд\tF3"), Glyph::Eye, Action::View),
                            (tr!("Редактировать\tF4", "Edit\tF4", "Редагувати\tF4"), Glyph::Pencil, Action::Edit),
                            (tr!("Встроенный редактор\tShift+F4", "Built-in editor\tShift+F4", "Вбудований редактор\tShift+F4"), Glyph::Code, Action::EditBuiltin),
                            (tr!("Переименовать\tF2", "Rename\tF2", "Перейменувати\tF2"), Glyph::Pencil, Action::Rename),
                            (tr!("Групповое переименование…\tCtrl+M", "Multi-rename…\tCtrl+M", "Групове перейменування…\tCtrl+M"), Glyph::Columns, Action::MultiRename),
                            (tr!("Копировать\tCtrl+C", "Copy\tCtrl+C", "Копіювати\tCtrl+C"), Glyph::Copy, Action::ClipboardCopy),
                            (tr!("Вырезать\tCtrl+X", "Cut\tCtrl+X", "Вирізати\tCtrl+X"), Glyph::Scissors, Action::ClipboardCut),
                            (tr!("Вставить\tCtrl+V", "Paste\tCtrl+V", "Вставити\tCtrl+V"), Glyph::Clipboard, Action::ClipboardPaste),
                            (tr!("Копировать в другую панель\tF5", "Copy to other pane\tF5", "Копіювати в іншу панель\tF5"), Glyph::Copy, Action::Copy),
                            (tr!("Переместить в другую панель\tF6", "Move to other pane\tF6", "Перемістити в іншу панель\tF6"), Glyph::ArrowRight, Action::Move),
                            (tr!("Добавить в ZIP-архив…\tAlt+F5", "Add to ZIP archive…\tAlt+F5", "Додати до ZIP-архіву…\tAlt+F5"), Glyph::Archive, Action::Zip),
                            (tr!("Конвертировать изображения…\tCtrl+Shift+E", "Convert images…\tCtrl+Shift+E", "Конвертувати зображення…\tCtrl+Shift+E"), Glyph::Image, Action::ConvertImages),
                            (fav, Glyph::Star, Action::AddFavorite),
                            (tr!("Удалить в корзину\tDel", "Move to Recycle Bin\tDel", "Видалити до кошика\tDel"), Glyph::Trash, Action::Delete),
                            (tr!("Удалить навсегда\tShift+Del", "Delete permanently\tShift+Del", "Видалити назавжди\tShift+Del"), Glyph::Close, Action::DeletePermanent),
                            (tr!("Новая папка\tF7", "New folder\tF7", "Нова папка\tF7"), Glyph::FolderPlus, Action::MkDir),
                            (tr!("Новый файл\tF9", "New file\tF9", "Новий файл\tF9"), Glyph::Document, Action::NewFile),
                            (tr!("Отметить / снять\tSpace", "Mark / unmark\tSpace", "Позначити / зняти\tSpace"), Glyph::Check, Action::Mark),
                            (tr!("Отметить всё\tCtrl+A", "Mark all\tCtrl+A", "Позначити все\tCtrl+A"), Glyph::Check, Action::MarkAll),
                        ];
                        // the listing already knows the type: no disk access while the menu is open
                        if cfg!(windows) && !panel.is_pc() {
                            let index = items.iter().position(|(_, _, a)| *a == Action::NewFile).unwrap() + 1;
                            items.insert(index, (tr!("Создать\t›", "New\t›", "Створити\t›"), Glyph::Plus, Action::CreateWindows));
                        }
                        if !e.is_dir && e.ext == "zip" {
                            items.insert(10, (tr!("Распаковать…\tAlt+F6", "Extract…\tAlt+F6", "Розпакувати…\tAlt+F6"), Glyph::Unpack, Action::Unzip));
                        }
                        if e.is_dir && !e.is_parent && !e.is_drive {
                            items.insert(1, (tr!("Рассчитать размер папок\tAlt+Enter", "Calculate folder size\tAlt+Enter", "Обчислити розмір папок\tAlt+Enter"), Glyph::Drive, Action::CalculateSizes));
                        }
                        items.push((tr!("Размеры всех папок", "Sizes of all folders", "Розміри всіх папок"), Glyph::Drive, Action::CalculateAllSizes));
                        if !panel.folder_sizes.pending.is_empty() {
                            items.push((tr!("Отменить расчёт размеров", "Cancel size calculation", "Скасувати обчислення розмірів"), Glyph::Close, Action::CancelSizes));
                        }
                        if cfg!(windows) && !is_remote(&panel.path) && quokka_infra::archive::location(&panel.path).is_none() {
                            items.push((tr!("Показать меню Windows", "Show Windows menu", "Показати меню Windows"), Glyph::Windows, Action::WindowsMenu));
                        }
                        if cfg!(windows) {
                            items.push((tr!("Свойства	Ctrl+Alt+Enter", "Properties	Ctrl+Alt+Enter", "Властивості\tCtrl+Alt+Enter"), Glyph::Info, Action::Properties));
                        }
                        // a long menu in a small window scrolls instead of being cut off
                        menu_scroll(ui, |ui| for (label, g, a) in items {
                            if matches!(a, Action::Zip | Action::Delete | Action::MkDir | Action::Mark | Action::WindowsMenu)
                                || (a == Action::Properties && !cfg!(windows)) {
                                menu_sep(ui);
                            }
                            let (name, key) = label.split_once('\t').unwrap_or((label, ""));
                            let key = hotkeys::menu_key(&a, key);
                            let r = menu_item_icon(ui, Some(g), name, &key, true, matches!(a, Action::Delete | Action::DeletePermanent));
                            if r.clicked() {
                                out.actions.push(a);
                                ui.close();
                            }
                        });
                    });
                }
            })
        })
        .inner;
    panel.scroll_offset = sa_out.state.clamped_offset().y;
    panel.view_height = sa_out.inner_rect.height();

    // translucent selection band while dragging
    if let Some((y0, y1)) = band {
        let r = Rect::from_min_max(pos2(rows_r.left() + 2.0, y0.min(y1)), pos2(rows_r.right() - 2.0, y0.max(y1)));
        let p = ui.painter().with_clip_rect(rows_r.intersect(ui.clip_rect()));
        p.rect(r, rad(6.0), Color32::from_rgba_unmultiplied(22, 119, 255, 28), Stroke::new(1.0, Color32::from_rgba_unmultiplied(22, 119, 255, 140)), eframe::egui::StrokeKind::Middle);
    }
}

#[cfg(test)]
mod row_click_tests {
    use super::*;

    #[derive(Default)]
    struct Harness {
        ctx: egui::Context,
        time: f64,
    }

    impl Harness {
        fn frame(&mut self, events: Vec<egui::Event>, modifiers: Modifiers) -> Vec<usize> {
            self.time += 0.04;
            let mut opened = Vec::new();
            self.ctx.run_ui(egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers)).chain(events).collect(),
                ..Default::default()
            }, |ui| { let ctx = &ui.ctx().clone();
                begin_row_clicks(ctx);
                egui::CentralPanel::default().show(ui, |ui| {
                    for row in 0..2 {
                        let rect = Rect::from_min_size(pos2(10.0, 10.0 + row as f32 * 40.0), vec2(200.0, 38.0));
                        let resp = ui.interact(rect, Id::unique(("test-row", row)), Sense::click_and_drag());
                        if row_double_clicked(&resp, Id::unique(("test-file", row))) {
                            opened.push(row);
                        }
                    }
                });
            }).textures_delta.clear();
            opened
        }

        fn click(&mut self, y: f32, button: egui::PointerButton, modifiers: Modifiers) -> Vec<usize> {
            let pos = pos2(30.0, y);
            assert!(self.frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, button, pressed: true, modifiers,
            }], modifiers).is_empty());
            self.frame(vec![egui::Event::PointerButton { pos, button, pressed: false, modifiers }], modifiers)
        }

        fn primary(&mut self, y: f32) -> Vec<usize> {
            self.click(y, egui::PointerButton::Primary, Modifiers::NONE)
        }
    }

    #[test]
    fn switching_files_does_not_open_and_real_double_click_still_does() {
        let mut h = Harness::default();
        h.frame(vec![], Modifiers::NONE);
        assert!(h.primary(25.0).is_empty());
        assert!(h.primary(65.0).is_empty());
        assert!(h.primary(25.0).is_empty());
        // Let egui's triple-click sequence expire before a genuine double click.
        h.time += 1.0;
        assert!(h.primary(25.0).is_empty());
        assert_eq!(h.primary(25.0), vec![0]);
    }

    #[test]
    fn empty_space_context_menu_and_modified_clicks_break_the_sequence() {
        for interruption in 0..3 {
            let mut h = Harness::default();
            h.frame(vec![], Modifiers::NONE);
            assert!(h.primary(25.0).is_empty());
            let result = match interruption {
                0 => h.primary(150.0),
                1 => h.click(25.0, egui::PointerButton::Secondary, Modifiers::NONE),
                _ => h.click(25.0, egui::PointerButton::Primary, Modifiers::CTRL),
            };
            assert!(result.is_empty());
            assert!(h.primary(25.0).is_empty());
        }
    }

    #[test]
    fn quick_repeated_double_clicks_each_open() {
        // «..» twice in a row: egui reports the 4th click as a triple click.
        let mut h = Harness::default();
        h.frame(vec![], Modifiers::NONE);
        assert!(h.primary(25.0).is_empty());
        assert_eq!(h.primary(25.0), vec![0]);
        assert!(h.primary(25.0).is_empty());
        assert_eq!(h.primary(25.0), vec![0]);
    }

    #[test]
    fn double_click_within_one_slow_frame_opens() {
        let mut h = Harness::default();
        h.frame(vec![], Modifiers::NONE);
        let (pos, jitter) = (pos2(30.0, 25.0), pos2(33.0, 27.0));
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        let opened = h.frame(vec![
            egui::Event::PointerMoved(pos), button(pos, true), button(pos, false),
            egui::Event::PointerMoved(jitter), button(jitter, true), button(jitter, false),
        ], Modifiers::NONE);
        assert_eq!(opened, vec![0]);
    }

    #[test]
    fn clicks_on_far_apart_spots_of_one_row_do_not_open() {
        let mut h = Harness::default();
        h.frame(vec![], Modifiers::NONE);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
        };
        for x in [30.0, 150.0] {
            let pos = pos2(x, 25.0);
            assert!(h.frame(vec![egui::Event::PointerMoved(pos), button(pos, true)], Modifiers::NONE).is_empty());
            assert!(h.frame(vec![button(pos, false)], Modifiers::NONE).is_empty());
        }
        // Same, with both clicks delivered in one slow frame.
        h.time += 1.0;
        let (a, b) = (pos2(30.0, 25.0), pos2(150.0, 25.0));
        assert!(h.frame(vec![
            egui::Event::PointerMoved(a), button(a, true), button(a, false),
            egui::Event::PointerMoved(b), button(b, true), button(b, false),
        ], Modifiers::NONE).is_empty());
    }

    #[test]
    fn jittery_double_click_opens() {
        let mut h = Harness::default();
        h.frame(vec![], Modifiers::NONE);
        assert!(h.primary(25.0).is_empty());
        assert_eq!(h.primary(29.0), vec![0]);
    }

    #[test]
    fn slow_clicks_do_not_open() {
        let mut h = Harness::default();
        h.frame(vec![], Modifiers::NONE);
        assert!(h.primary(25.0).is_empty());
        h.time += 1.0;
        assert!(h.primary(25.0).is_empty());
    }
}

#[cfg(test)]
mod column_tests {
    use super::*;

    #[test]
    fn layout_moves_name_and_hides_optional_columns() {
        let rect = Rect::from_min_size(pos2(10.0, 0.0), vec2(800.0, 30.0));
        let layout = config::ColumnLayout { order: [3, 2, 0, 1, 4, 5, 6, 7], visible: [true, true, false, true, false, false, false, false] };
        let cols = Cols::layout(rect, &config::DEFAULT_COL_WIDTHS, &layout);
        assert_eq!(cols.kind, Some((10.0, 160.0)));
        assert_eq!(cols.name, (160.0, 640.0));
        assert_eq!(cols.modified, Some((640.0, 810.0)));
        assert!(cols.size.is_none());
    }

    #[test]
    fn name_uses_all_space_when_optional_columns_are_hidden() {
        let rect = Rect::from_min_size(pos2(10.0, 0.0), vec2(200.0, 30.0));
        let layout = config::ColumnLayout { order: [1, 3, 2, 0, 4, 5, 6, 7], visible: [true, false, false, false, false, false, false, false] };
        let cols = Cols::layout(rect, &config::DEFAULT_COL_WIDTHS, &layout);
        assert_eq!(cols.name, (10.0, 210.0));
        assert!(cols.modified.is_none() && cols.size.is_none() && cols.kind.is_none());
    }

    #[test]
    fn resizing_only_changes_name_width_and_keeps_other_columns() {
        let layout = config::ColumnLayout { order: [2, 3, 1, 0, 4, 5, 6, 7], visible: [true; config::COLUMN_COUNT] };
        let widths = config::DEFAULT_COL_WIDTHS;
        let used: f32 = widths.iter().sum();
        for width in [100.0, 500.0, 1400.0, 1800.0] {
            let content_width = Cols::content_width(width, &widths, &layout);
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(content_width, 30.0));
            let cols = Cols::layout(rect, &widths, &layout);
            assert_eq!(cols.name.1 - cols.name.0, (width - used).max(MIN_NAME_W));
            for id in 1..config::COLUMN_COUNT {
                let (left, right) = cols.cell(id).expect("enabled column must never disappear");
                assert_eq!(right - left, widths[id - 1]);
            }
            let cells: Vec<_> = layout.order.into_iter().filter_map(|id| cols.cell(id)).collect();
            assert_eq!(cells.first().unwrap().0, 0.0);
            assert_eq!(cells.last().unwrap().1, content_width);
            for pair in cells.windows(2) { assert_eq!(pair[0].1, pair[1].0); }
        }
    }

    #[test]
    fn overflowing_columns_stay_within_table_viewport() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &theme::Appearance::default());
        let services = Services { fs: Arc::new(quokka_infra::stdfs::StdFs), watcher: None, waker: Waker::noop() };
        let mut panel = Panel::new(std::env::current_dir().unwrap(), false, services);
        panel.wait_loaded();
        let mut widths = config::DEFAULT_COL_WIDTHS;
        let mut layout = config::ColumnLayout { visible: [true; config::COLUMN_COUNT], ..Default::default() };
        for _ in 0..3 {
            ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 500.0))),
                ..Default::default()
            }, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let viewport = Rect::from_min_size(ui.cursor().min, vec2(400.0, 300.0));
                    #[allow(deprecated)]
                    ui.scope_builder(eframe::egui::UiBuilder::new().max_rect(viewport), |ui| {
                        let mut out = PaneOut::default();
                        table(ui, &mut panel, true, 0, viewport, &mut widths, &mut layout, &mut out, None);
                        assert!(ui.min_rect().height() <= viewport.height() + 1.0,
                            "ui {:?}, viewport {:?}", ui.min_rect(), viewport);
                        assert!(panel.view_height <= viewport.height() - HEAD_H);
                    });
                    assert_eq!(widths, config::DEFAULT_COL_WIDTHS);
                    assert!(layout.visible.iter().all(|v| *v));
                });
            }).textures_delta.clear();
        }
    }

    #[test]
    fn header_ellipsis_fits_width_including_sort_arrow_reservation() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| { let ctx = &ui.ctx().clone();
            let p = ctx.debug_painter();
            let font = regular(11.5);
            for text in ["Дата создания", "Extension", "Имя"] {
                for width in [0.0, 12.0, 35.0, 60.0, 300.0] {
                    let shown = elide_with_suffix(&p, text, &font, width, "...");
                    let measured = p.layout_no_wrap(shown.clone(), font.clone(), TEXT()).size().x;
                    assert!(measured <= width);
                    assert!(shown == text || shown.is_empty() || shown.ends_with("..."));
                }
            }
        }).textures_delta.clear();
    }

    #[test]
    fn columns_before_name_resize_from_the_right_edge() {
        let drag = ColumnDrag { pointer_x: 100.0, width: 100.0, max_width: 200.0,
            direction: -1.0 };
        assert_eq!(drag.width_at(140.0), 140.0);
        assert_eq!(drag.width_at(20.0), config::MIN_COL_WIDTH);
    }

    #[test]
    fn resize_preserves_small_movements_and_recovers_from_limits() {
        let drag = ColumnDrag { pointer_x: 500.0, width: 100.0, max_width: 200.0, direction: 1.0 };
        assert!((drag.width_at(499.8) - 100.2).abs() < 0.001);
        assert_eq!(drag.width_at(900.0), config::MIN_COL_WIDTH);
        assert_eq!(drag.width_at(0.0), 200.0);
        assert_eq!(drag.width_at(500.0), 100.0);
    }

    #[test]
    fn only_explicitly_disabled_columns_are_hidden() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(580.0, 30.0));
        let mut layout = config::ColumnLayout::default();
        assert!(Cols::layout(rect, &config::DEFAULT_COL_WIDTHS, &layout).kind.is_some());
        layout.visible[3] = false;
        let after = Cols::layout(rect, &config::DEFAULT_COL_WIDTHS, &layout);
        assert!(after.kind.is_none());
        assert_eq!(after.modified.unwrap().0, 310.0);
    }

    #[test]
    fn column_dragged_to_the_limit_stays_visible() {
        // CornerRadius and pane width never alter the enabled column set.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 30.0));
        let cols = Cols::new(rect, &[170.0, 100.0, 150.0004, 170.0, 170.0, 100.0, 110.0]);
        assert!(cols.kind.is_some() && cols.modified.is_some());
    }
}
