//! The background operation queue: starting operations and the floating queue card.

use quokka_domain::{tr, trf};
use super::*;

pub(super) enum QueueOp {
    Open,
    Close,
    Pause,
    ClearFinished,
    Cancel(u64),
    Retry(u64),
    Remove(u64),
    Up(u64),
    Down(u64),
}

pub(super) fn is_zip(p: &std::path::Path) -> bool {
    p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

pub(super) fn file_stem_of(p: &std::path::Path) -> String {
    p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| tr!("Архив", "Archive", "Архів").into())
}

pub(super) fn kind_look(k: OpKind) -> (Glyph, Color32) {
    match k {
        OpKind::Copy => (Glyph::Copy, BLUE()),
        OpKind::Move => (Glyph::ArrowRight, GREEN),
        OpKind::Delete => (Glyph::Trash, RED),
        OpKind::Archive => (Glyph::Archive, ORANGE),
        OpKind::Convert => (Glyph::Image, PURPLE),
    }
}

pub(super) fn progress_text(t: &Task) -> String {
    let State::Running(job) = &t.state else { return String::new() };
    if job.total == 0 {
        tr!("Подготовка…", "Preparing…", "Підготовка…").into()
    } else if job.bytes {
        trf!("{} из {}", "{} of {}", "{} з {}", format_size(job.done), format_size(job.total))
    } else {
        trf!("{} из {}", "{} of {}", "{} з {}", job.done, job.total)
    }
}

/// One line of the queue: kind icon, title, status / progress and per-task buttons.
pub(super) fn queue_row(ui: &mut Ui, t: &Task, first_pending: bool, last_pending: bool, ops: &mut Vec<QueueOp>) {
    let (g, color) = kind_look(t.spec.kind());
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        ui.painter().rect_filled(r, rad(9.0), mix(color, CARD(), 0.86));
        icons::glyph(ui.painter(), r.shrink(8.0), g, color);
        let buttons_w = 64.0;
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - buttons_w);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.add(egui::Label::new(RichText::new(t.title.as_str()).color(TEXT()).size(13.5)).truncate());
            let (status, col) = match &t.state {
                State::Pending => (tr!("Ожидает", "Pending", "Очікує").to_string(), MUTED()),
                State::Running(job) => {
                    let (br, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                    icons::bar(ui.painter(), br, job.fraction(), color);
                    let cur = if job.current.is_empty() { String::new() } else { format!(" · {}", job.current) };
                    (format!("{}{cur}", progress_text(t)), TEXT_SOFT())
                }
                State::Done(m) => (m.clone(), GREEN),
                State::Failed(e) => (e.clone(), RED),
                State::Cancelled => (tr!("Отменено", "Cancelled", "Скасовано").to_string(), MUTED()),
            };
            ui.add(egui::Label::new(RichText::new(status).color(col).size(12.0)).truncate());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            match &t.state {
                State::Running(_) => {
                    if icon_btn(ui, Glyph::Close, RED, tr!("Отменить", "Undo", "Скасувати")).clicked() {
                        ops.push(QueueOp::Cancel(t.id));
                    }
                }
                State::Pending => {
                    if icon_btn(ui, Glyph::Close, TEXT_SOFT(), tr!("Убрать из очереди", "Remove from queue", "Прибрати з черги")).clicked() {
                        ops.push(QueueOp::Cancel(t.id));
                    }
                    if !last_pending && icon_btn(ui, Glyph::ChevronDown, TEXT_SOFT(), tr!("Позже", "Later", "Пізніше")).clicked() {
                        ops.push(QueueOp::Down(t.id));
                    }
                    if !first_pending && icon_btn(ui, Glyph::ArrowUp, TEXT_SOFT(), tr!("Раньше", "Earlier", "Раніше")).clicked() {
                        ops.push(QueueOp::Up(t.id));
                    }
                }
                State::Done(_) => {
                    if icon_btn(ui, Glyph::Close, MUTED(), tr!("Убрать из списка", "Remove from list", "Прибрати зі списку")).clicked() {
                        ops.push(QueueOp::Remove(t.id));
                    }
                }
                State::Failed(_) | State::Cancelled => {
                    if icon_btn(ui, Glyph::Close, MUTED(), tr!("Убрать из списка", "Remove from list", "Прибрати зі списку")).clicked() {
                        ops.push(QueueOp::Remove(t.id));
                    }
                    if icon_btn(ui, Glyph::Refresh, BLUE(), tr!("Повторить", "Retry", "Повторити")).clicked() {
                        ops.push(QueueOp::Retry(t.id));
                    }
                }
            }
        });
    });
}

pub(super) fn queue_full(ui: &mut Ui, q: &Queue, ops: &mut Vec<QueueOp>) {
    let pending = q.pending_count();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(tr!("Очередь операций", "Operation queue", "Черга операцій")).font(semibold(16.0)).color(TEXT()));
            let sub = match (q.running().is_some(), pending, q.paused) {
                (false, 0, _) => tr!("Нет активных операций", "No active operations", "Немає активних операцій").to_string(),
                (_, n, true) => trf!("Пауза · ожидает: {n}", "Paused · pending: {n}", "Пауза · очікує: {n}"),
                (true, 0, _) => tr!("Выполняется 1 операция", "1 operation running", "Виконується 1 операція").to_string(),
                (_, n, _) => trf!("Ожидает: {n}", "Pending: {n}", "Очікує: {n}"),
            };
            ui.label(RichText::new(sub).size(12.5).color(MUTED()));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_btn(ui, Glyph::ChevronDown, TEXT_SOFT(), tr!("Свернуть (Ctrl+J)", "Collapse (Ctrl+J)", "Згорнути (Ctrl+J)")).clicked() {
                ops.push(QueueOp::Close);
            }
            if q.paused || pending > 0 {
                let (label, fg) = if q.paused { (tr!("Продолжить", "Resume", "Продовжити"), BLUE()) } else { (tr!("Пауза", "Pause", "Пауза"), TEXT_SOFT()) };
                if small_btn(ui, label, fg).on_hover_text(tr!("Текущая операция доработает, следующие не начнутся", "The current operation will finish, the next ones won’t start", "Поточна операція завершиться, наступні не почнуться")).clicked() {
                    ops.push(QueueOp::Pause);
                }
            }
        });
    });
    ui.add_space(8.0);
    if q.tasks.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new(tr!("Копирование, перемещение, удаление и архивы попадают сюда и выполняются по очереди.", "Copying, moving, deleting and archives go here and run one after another.", "Копіювання, переміщення, видалення й архіви потрапляють сюди та виконуються по черзі.")).size(12.5).color(MUTED()));
        return;
    }
    let pend_ids: Vec<u64> = q.tasks.iter().filter(|t| matches!(t.state, State::Pending)).map(|t| t.id).collect();
    egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        // running and waiting first, then the history (newest on top)
        let live = q.tasks.iter().filter(|t| !t.is_finished());
        let done = q.tasks.iter().rev().filter(|t| t.is_finished());
        for t in live.chain(done) {
            queue_row(ui, t, pend_ids.first() == Some(&t.id), pend_ids.last() == Some(&t.id), ops);
        }
    });
    if q.has_finished() {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if small_btn(ui, tr!("Очистить завершённые", "Clear finished", "Очистити завершені"), TEXT_SOFT()).clicked() {
                ops.push(QueueOp::ClearFinished);
            }
        });
    }
}

pub(super) fn queue_compact(ui: &mut Ui, q: &Queue, ops: &mut Vec<QueueOp>) {
    let Some(t) = q.running().or_else(|| q.tasks.iter().find(|t| matches!(t.state, State::Pending))) else { return };
    queue_row(ui, t, true, true, ops);
    let more = q.pending_count() - usize::from(matches!(t.state, State::Pending));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let note = match (more, q.paused) {
            (_, true) => tr!("Очередь на паузе", "Queue is paused", "Черга на паузі").to_string(),
            (0, _) => String::new(),
            (n, _) => trf!("Ещё в очереди: {n}", "Still in queue: {n}", "Ще в черзі: {n}"),
        };
        ui.label(RichText::new(note).size(12.0).color(MUTED()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if small_btn(ui, tr!("Вся очередь", "Whole queue", "Уся черга"), BLUE()).on_hover_text("Ctrl+J").clicked() {
                ops.push(QueueOp::Open);
            }
        });
    });
}

impl QuokkaApp {
    /// Add an operation to the queue; it starts right away if nothing else is running.
    pub(super) fn enqueue(&mut self, spec: OpSpec) {
        if let Err(error) = fsops::validate_operation(&spec) { self.toast(error, true); return; }
        let busy = self.queue.is_active();
        let title = spec.title();
        self.queue.push(spec);
        self.ap().marked.clear();
        if busy {
            self.toast(trf!("Добавлено в очередь: {title}", "Added to queue: {title}", "Додано до черги: {title}"), false);
        }
        self.ctx.request_repaint();
    }

    pub(super) fn poll_queue(&mut self, ctx: &egui::Context) {
        let finished = self.queue.poll(&StdFileOps, &waker(ctx));
        if finished.is_empty() {
            return;
        }
        if !self.idle_sites.is_empty() {
            self.release_idle_sites();
        }
        let dirs: Vec<PathBuf> = finished.iter().flat_map(|f| f.spec.touched_dirs()).collect();
        self.reload_dirs(&dirs);
        for f in &finished {
            if let (OpSpec::Copy { sources, dest, .. }, Ok(_)) = (&f.spec, &f.result) {
                for s in sources {
                    let local = dest.join(quokka_domain::remote::file_name(s).unwrap_or_default());
                    if let Some(i) = self.open_after.iter().position(|p| *p == local) {
                        self.open_after.remove(i);
                        if let Err(err) = fsops::open_external(&local) {
                            self.toast(err.to_string(), true);
                        }
                    }
                }
            }
        }
        for f in finished {
            let error = f.result.is_err() && !f.cancelled;
            let text = if f.cancelled { tr!("Операция отменена", "Operation cancelled", "Операцію скасовано").to_string() } else { f.result.unwrap_or_else(|e| e) };
            // even a failed or cancelled recycle may have moved some items already
            let undo = match f.spec {
                OpSpec::Recycle { sources } => {
                    let gone: Vec<PathBuf> = sources.into_iter().filter(|p| !p.exists()).collect();
                    (!gone.is_empty()).then(|| Undo::Recycle(gone))
                }
                // likewise a partly done move can be taken back
                OpSpec::Move { .. } if !f.moved.is_empty() => Some(Undo::Move(f.moved)),
                _ => None,
            };
            let undo = match undo {
                Some(u) => {
                    self.undo = Some(u);
                    true
                }
                None => false,
            };
            self.toast = Some(if undo { Toast { error, ..Toast::undo(text) } } else { Toast::new(text, error) });
        }
    }

    /// Floating queue card above the F-key bar: compact while collapsed, full list when open.
    pub(super) fn queue_ui(&mut self, ctx: &egui::Context) {
        let active = self.queue.is_active();
        if !self.queue_open && !active {
            return;
        }
        if active {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut ops = Vec::new();
        let open = self.queue_open;
        let queue = &self.queue;
        egui::Area::new(Id::unique("queue"))
            .order(egui::Order::Middle)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -66.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(CARD())
                    .corner_radius(rad(14.0))
                    .stroke(Stroke::new(1.0, BORDER()))
                    .shadow(ctx.global_style().visuals.popup_shadow)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(420.0);
                        if open {
                            queue_full(ui, queue, &mut ops);
                        } else {
                            queue_compact(ui, queue, &mut ops);
                        }
                    });
            });
        self.apply_queue_ops(ops);
    }

    pub(super) fn apply_queue_ops(&mut self, ops: Vec<QueueOp>) {
        for op in ops {
            match op {
                QueueOp::Open => self.queue_open = true,
                QueueOp::Close => self.queue_open = false,
                QueueOp::Pause => self.queue.paused = !self.queue.paused,
                QueueOp::ClearFinished => self.queue.clear_finished(),
                QueueOp::Cancel(id) => self.queue.cancel(id),
                QueueOp::Retry(id) => self.queue.retry(id),
                QueueOp::Remove(id) => self.queue.remove(id),
                QueueOp::Up(id) => self.queue.shift(id, true),
                QueueOp::Down(id) => self.queue.shift(id, false),
            }
        }
    }
}
