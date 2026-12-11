//! Dialog frames and animation, the dispatcher of the open `Modal` and the small dialogs (input, copy/move, delete, editor, unzip …).

use quokka_domain::{tr, trf};
use super::*;

/// Whether the last new archive went to the active panel (else to the other one).
pub(super) fn zip_here_id() -> Id {
    Id::unique("zip-here")
}

/// Corner radius of flat (JetBrains-style) dialogs.
pub(super) const FLAT_R: f32 = 10.0;

/// Duration of the dialog "pop" animation, seconds.
pub(super) const DIALOG_ANIM: f64 = 0.32;

/// Duration of the backdrop fade, seconds.
pub(super) const DIM_ANIM: f32 = 0.22;

pub(super) fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Ease-out with a small overshoot, like the macOS alert "pop".
pub(super) fn ease_out_back(t: f32) -> f32 {
    const C1: f32 = 1.35;
    const C3: f32 = C1 + 1.0;
    1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
}

/// 0 → 1 progress of an appearance animation for `key`. Restarts whenever the
/// element was not shown on the previous frame, so every opening animates.
pub(super) fn appear_progress(ctx: &egui::Context, key: Id, duration: f64) -> f32 {
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let start = ctx.data_mut(|d| {
        let st = d.get_temp_mut_or_insert_with(key, || (now, pass));
        if st.1 + 1 < pass {
            st.0 = now;
        }
        st.1 = pass;
        st.0
    });
    let t = ((now - start) / duration).clamp(0.0, 1.0) as f32;
    if t < 1.0 {
        ctx.request_repaint();
    }
    t
}

/// Darkened backdrop behind dialogs; fades in when one opens and out when the last one closes.
pub(super) fn backdrop(ctx: &egui::Context, open: bool) {
    let t = ctx.animate_bool_with_time(Id::unique("modal-dim-anim"), open, DIM_ANIM);
    if t <= 0.0 {
        return;
    }
    let screen = ctx.content_rect();
    let alpha = (ease_out_cubic(t) * 90.0) as u8;
    egui::Area::new(Id::unique("modal-dim"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .movable(false)
        .fade_in(false)
        .interactable(open)
        .show(ctx, |ui| {
            ui.allocate_exact_size(screen.size(), if open { Sense::click() } else { Sense::hover() });
            ui.painter().rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(15, 23, 42, alpha));
        });
}

pub(super) fn dialog<R>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    dialog_with(ctx, id, width, 22.0, 16.0, true, add)
}

/// JetBrains-style dialog: no padding, so side trees, lists and the footer run edge to edge.
pub(super) fn flat_dialog<R>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    dialog_with(ctx, id, width, 0.0, FLAT_R, true, add)
}

/// Like [`flat_dialog`], but without the corner close button: for dialogs that put
/// their own close button into their title bar.
pub(super) fn flat_dialog_own_close<R>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    dialog_with(ctx, id, width, 0.0, FLAT_R, false, add)
}

pub(super) fn dialog_with<R>(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    margin: f32,
    rounding: f32,
    corner_close: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let screen = ctx.content_rect();
    let t = appear_progress(ctx, Id::unique(("dialog-anim", id)), DIALOG_ANIM);
    // fade finishes a bit earlier than the scale, which settles after a tiny overshoot
    let opacity = ease_out_cubic((t * 1.7).min(1.0));
    let scale = 0.92 + 0.08 * ease_out_back(t);
    let lift = -14.0 * (1.0 - ease_out_cubic(t));
    let c = screen.center().to_vec2();
    let transform = egui::emath::TSTransform::from_translation(c + vec2(0.0, lift))
        * egui::emath::TSTransform::from_scaling(scale)
        * egui::emath::TSTransform::from_translation(-c);
    let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique(id));
    ctx.set_transform_layer(layer, transform);
    egui::Area::new(Id::unique(id))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.multiply_opacity(opacity);
            egui::Frame::NONE
                .fill(CARD())
                .corner_radius(rad(rounding))
                .stroke(Stroke::new(1.0, BORDER()))
                .shadow(ctx.global_style().visuals.window_shadow)
                .inner_margin(Margin::same(margin as i8))
                .show(ui, |ui| {
                    ui.set_width(width);
                    let out = add(ui);
                    if !corner_close {
                        return out;
                    }
                    // close button in the top-right corner, added last so it wins hit-testing over content
                    let frame = ui.min_rect().expand(margin);
                    let r = Rect::from_min_size(pos2(frame.right() - 38.0, frame.top() + 10.0), vec2(28.0, 28.0));
                    let resp = ui.interact(r, Id::unique((id, "dialog-close")), Sense::click()).on_hover_text(tr!("Закрыть (Esc)", "Close (Esc)", "Закрити (Esc)"));
                    if resp.hovered() {
                        ui.painter().rect_filled(r, rad(6.0), TRACK());
                    }
                    icons::glyph(ui.painter(), r.shrink(8.0), Glyph::Close, if resp.hovered() { TEXT() } else { TEXT_SOFT() });
                    if resp.clicked() {
                        ctx.data_mut(|d| d.insert_temp(Id::unique(DIALOG_CLOSE), true));
                        ctx.request_repaint();
                    }
                    out
                })
                .inner
        })
        .inner
}

pub(super) const DIALOG_CLOSE: &str = "dialog-close-requested";

/// True once after the user clicked a dialog's close button; it then behaves like Esc.
pub(super) fn take_dialog_close(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(Id::unique(DIALOG_CLOSE))).unwrap_or(false)
}

pub(super) fn load_viewer(path: PathBuf) -> Modal {
    Modal::Preview(Box::new(preview::Preview::new(path)))
}

pub(super) fn load_editor(path: PathBuf) -> Modal {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let too_big = || Modal::Message { title: tr!("Файл слишком большой", "File is too large", "Файл завеликий").into(), text: tr!("Встроенный редактор открывает файлы до 4 МБ.", "The built-in editor opens files up to 4 MB.", "Вбудований редактор відкриває файли до 4 МБ.").into() };
    let read = if is_remote(&path) {
        match quokka_infra::xfer::read_limited(&path, LIMIT as usize + 1) {
            Ok((_, total)) if total > LIMIT => return too_big(),
            r => r.map(|(data, _)| data),
        }
    } else {
        if fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > LIMIT {
            return too_big();
        }
        fs::read(&path)
    };
    match read {
        Ok(bytes) => {
            if bytes.iter().take(8192).any(|&b| b == 0) {
                return Modal::Message { title: tr!("Двоичный файл", "Binary file", "Двійковий файл").into(), text: tr!("Это не текстовый файл — откройте его на просмотр (F3).", "This is not a text file — open it for viewing (F3).", "Це не текстовий файл — відкрийте його для перегляду (F3).").into() };
            }
            match String::from_utf8(bytes) {
                Ok(text) => Modal::Editor { path, original: text.clone(), text, confirm_close: false },
                Err(_) => Modal::Message {
                    title: tr!("Неподдерживаемая кодировка", "Unsupported encoding", "Непідтримуване кодування").into(),
                    text: tr!("Редактировать можно только текст в UTF-8; для просмотра нажмите F3.", "Only UTF-8 text can be edited; press F3 to view.", "Редагувати можна лише текст у UTF-8; для перегляду натисніть F3.").into(),
                },
            }
        }
        Err(e) => Modal::Message { title: tr!("Не удалось открыть файл", "Failed to open the file", "Не вдалося відкрити файл").into(), text: e.to_string() },
    }
}

impl QuokkaApp {
    pub(super) fn filter_dialog(&mut self, ctx: &egui::Context, esc: bool, enter: bool, first: &mut bool) -> bool {
        let mut close = esc;
        let mut regex = self.settings.regex;
        let mut case = self.settings.case_sensitive;
        if ctx.input_mut(|i| hotkeys::take_command(&mut i.events, "toggle_regex")) {
            regex = !regex;
        }
        dialog(ctx, "filter", 540.0_f32.min(ctx.content_rect().width() - 64.0), |ui| {
            dialog_header(ui, Glyph::Search, BLUE(), tr!("Поиск по имени", "Search by name", "Пошук за ім’ям"), Some(tr!("В текущей папке · Ctrl+F", "In the current folder · Ctrl+F", "У поточній папці · Ctrl+F")));
            let id = self.search_id;
            let p = self.ap();
            let (out, _) = jb_field(ui, id, &mut p.filter,
                tr!("Имя файла или папки…", "File or folder name…", "Ім’я файлу або папки…"),
                Glyph::Search, regular(14.0), &[], |ui| {
                    if field_toggle(ui, "Aa", case, tr!("Учитывать регистр", "Match case", "Враховувати регістр")).clicked() {
                        case = !case;
                    }
                    if field_toggle(ui, ".*", regex, tr!("Регулярные выражения (Alt+R)", "Regular expressions (Alt+R)", "Регулярні вирази (Alt+R)")).clicked() {
                        regex = !regex;
                    }
                });
            if *first {
                out.response.request_focus();
                *first = false;
            }
            if out.response.changed() {
                p.apply_filter();
            }
            ui.add_space(8.0);
            if let Some(error) = &p.filter_error {
                ui.label(RichText::new(error).color(RED).size(13.0));
            } else {
                ui.label(RichText::new(tr!("Фильтр применяется сразу. Очистите поле, чтобы показать все файлы.", "The filter applies immediately. Clear the field to show all files.", "Фільтр застосовується одразу. Очистьте поле, щоб показати всі файли.")).color(MUTED()).size(13.0));
            }
            ui.add_space(14.0);
            buttons_row(ui, |ui| {
                if btn(ui, tr!("Готово", "Done", "Готово"), BLUE(), Color32::WHITE).clicked() || enter {
                    close = true;
                }
                if btn(ui, tr!("Сбросить", "Clear", "Скинути"), INPUT_BG(), TEXT()).clicked() {
                    p.filter.clear();
                    p.apply_filter();
                    *first = true;
                }
            });
        });
        if regex != self.settings.regex || case != self.settings.case_sensitive {
            self.settings.regex = regex;
            self.settings.case_sensitive = case;
            self.sync_settings();
            self.save_settings();
        }
        !close
    }

    pub(super) fn help_dialog(&mut self, ctx: &egui::Context, esc: bool) -> bool {
        let mut close = esc || ctx.input_mut(|i| hotkeys::take_command(&mut i.events, "help"));
        let mut edit_keys = false;
        let screen = ctx.content_rect();
        // header, mouse hint and button take about 230 px of the dialog
        let list_h = (screen.height() - 290.0).max(120.0);
        let width = 640.0_f32.min(screen.width() - 80.0).max(280.0);
        dialog(ctx, "help", width, |ui| {
            dialog_header(ui, Glyph::Question, BLUE(), tr!("Горячие клавиши", "Keyboard shortcuts", "Сполучення клавіш"), Some(tr!("Another Commander полностью управляется с клавиатуры", "Another Commander can be fully controlled from the keyboard", "Another Commander повністю керується з клавіатури")));
            // on a small screen the list scrolls instead of running off the window
            egui::ScrollArea::vertical().id_salt("help-scroll").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("help-grid").num_columns(4).spacing(vec2(10.0, 7.0)).show(ui, |ui| {
                    // reassignable commands with their current keys, then the fixed keys
                    let mut list: Vec<(String, &str)> = hotkeys::with(|m| {
                        m.commands.iter().zip(&m.keys).filter(|(_, k)| !k.is_empty())
                            .map(|(c, k)| (k.iter().take(2).map(|c| c.label()).collect::<Vec<_>>().join(" / "), c.name)).collect()
                    });
                    list.extend([
                        ("Enter", tr!("Открыть", "Open", "Відкрити")),
                        ("Tab", tr!("Другая панель", "Other pane", "Інша панель")),
                        ("Backspace", tr!("Папка выше", "Parent folder", "Папка вище")),
                        ("Insert", tr!("Отметить и вниз", "Mark and move down", "Позначити й униз")),
                        ("Space", tr!("Отметить", "Mark", "Позначити")),
                        ("Esc", tr!("Снять отметки", "Clear marks", "Зняти позначки")),
                        ("Ctrl+C", tr!("Копировать в буфер", "Copy to clipboard", "Копіювати в буфер")),
                        ("Ctrl+X", tr!("Вырезать", "Cut", "Вирізати")),
                        ("Ctrl+V", tr!("Вставить в текущую папку", "Paste into current folder", "Вставити в поточну папку")),
                    ].map(|(k, d)| (k.to_string(), d)));
                    let half = list.len().div_ceil(2);
                    let rows: Vec<(&str, &str, &str, &str)> = (0..half).map(|i| {
                        let (k1, d1) = (&list[i].0, list[i].1);
                        let (k2, d2) = list.get(half + i).map_or(("", ""), |(k, d)| (k.as_str(), *d));
                        (k1.as_str(), d1, k2, d2)
                    }).collect();
                    for (k1, d1, k2, d2) in rows {
                        kbd(ui, k1);
                        ui.label(RichText::new(d1).color(TEXT()));
                        if k2.is_empty() {
                            ui.label("");
                        } else {
                            kbd(ui, k2);
                        }
                        ui.label(RichText::new(d2).color(TEXT()));
                        ui.end_row();
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(RichText::new(tr!("Мышь: Ctrl+клик / Shift+клик — отметить, протянуть рамку с пустого места или со строки — выделить несколько, щелчок по пустому месту — снять выделение, двойной клик — открыть, правый клик — меню.", "Mouse: Ctrl+click / Shift+click — mark, drag a frame from an empty spot or from a row — select several, click on an empty spot — clear selection, double-click — open, right-click — menu.", "Миша: Ctrl+клацання / Shift+клацання — позначити, протягнути рамку з порожнього місця або з рядка — виділити кілька, клацання по порожньому місцю — зняти виділення, подвійне клацання — відкрити, клацання правою кнопкою — меню.")).size(12.5).color(MUTED()));
            ui.add_space(10.0);
            buttons_row(ui, |ui| {
                if btn(ui, tr!("Закрыть", "Close", "Закрити"), BLUE(), Color32::WHITE).clicked() {
                    close = true;
                }
                if btn(ui, tr!("Изменить сочетания…", "Change shortcuts…", "Змінити сполучення…"), INPUT_BG(), TEXT()).clicked() {
                    edit_keys = true;
                }
            });
        });
        if edit_keys {
            self.modal = Modal::Settings { group: SettingsGroup::Keys, filter: String::new() };
            return false;
        }
        !close
    }

    pub(super) fn input_dialog(&mut self, ctx: &egui::Context, esc: bool, enter: bool, kind: &mut InputKind, title: &mut String, label: &mut String, text: &mut String, first: &mut bool, error: &mut Option<String>) -> bool {
        let mut submit = false;
        let mut cancel = esc;
        let (glyph, color) = match kind {
            InputKind::Selection(_) => (Glyph::Check, BLUE()),
            InputKind::Zip(_) => (Glyph::Archive, ORANGE),
            InputKind::Rename(_) => (Glyph::Pencil, BLUE()),
            InputKind::MkDir => (Glyph::FolderPlus, GREEN),
            InputKind::NewFile => (Glyph::Plus, BLUE()),
        };
        dialog(ctx, "input", 440.0, |ui| {
            dialog_header(ui, glyph, color, title, Some(label));
            let mut out = egui::TextEdit::singleline(text)
                .desired_width(f32::INFINITY)
                .margin(vec2(10.0, 8.0))
                .font(regular(15.0))
                .show(ui);
            if *first {
                *first = false;
                out.response.request_focus();
                let n = text.chars().count();
                // a ZIP path may start with the destination folder: select just the file name
                let start = match kind {
                    InputKind::Zip(_) => text.rfind(['\\', '/']).map_or(0, |i| text[..=i].chars().count()),
                    _ => 0,
                };
                let end = match (matches!(kind, InputKind::Rename(_) | InputKind::Zip(_)), text.rfind('.')) {
                    (true, Some(dot)) if dot > 0 && text[..dot].chars().count() > start => text[..dot].chars().count(),
                    _ => n,
                };
                out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(start),
                    egui::text::CCursor::new(end),
                )));
                out.state.store(ui.ctx(), out.response.id);
            }
            if out.response.lost_focus() && enter {
                submit = true;
            }
            if matches!(kind, InputKind::Zip(_)) {
                let (here, other) = self.output_dirs();
                ui.add_space(10.0);
                if let Some(dir) = panel_choice(ui, text, &here, other.as_deref()) {
                    *text = with_folder(text, &dir);
                    ctx.data_mut(|d| d.insert_temp(zip_here_id(), dir == here));
                }
            }
            if let Some(e) = error {
                ui.add_space(4.0);
                ui.label(RichText::new(e.as_str()).color(RED).size(13.0));
            }
            ui.add_space(14.0);
            buttons_row(ui, |ui| {
                if btn(ui, tr!("ОК", "OK", "OK"), BLUE(), Color32::WHITE).clicked() {
                    submit = true;
                }
                if btn(ui, tr!("Отмена", "Cancel", "Скасувати"), INPUT_BG(), TEXT()).clicked() {
                    cancel = true;
                }
            });
        });
        if submit {
            match self.apply_input(kind, text) {
                Ok(()) => false,
                Err(e) => {
                    *error = Some(e);
                    true
                }
            }
        } else {
            !cancel
        }
    }

    pub(super) fn transfer_dialog(&mut self, ctx: &egui::Context, esc: bool, enter: bool, mv: &mut bool, sources: &mut Vec<PathBuf>, dest: &mut String, overwrite: &mut bool, first: &mut bool) -> bool {
        let mut submit = false;
        let mut cancel = esc;
        let what = if sources.len() == 1 {
            format!("\u{201c}{}\u{201d}", sources[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        } else {
            items_text(sources.len() as u64)
        };
        let extracting = sources.iter().any(|s| quokka_infra::archive::is_member(s));
        let (title, glyph, color) = if extracting { (tr!("Извлечь", "Extract", "Розпакувати"), Glyph::Unpack, BLUE()) } else if *mv { (tr!("Переместить", "Move", "Перемістити"), Glyph::ArrowRight, GREEN) } else { (tr!("Копировать", "Copy", "Копіювати"), Glyph::Copy, BLUE()) };
        dialog(ctx, "transfer", 520.0, |ui| {
            dialog_header(ui, glyph, color, &format!("{title} {what}"), Some(tr!("Папка назначения", "Destination folder", "Папка призначення")));
            let r = ui.add(egui::TextEdit::singleline(dest).desired_width(f32::INFINITY).margin(vec2(10.0, 8.0)).font(regular(15.0)));
            if *first {
                *first = false;
                r.request_focus();
            }
            if r.lost_focus() && enter {
                submit = true;
            }
            ui.add_space(8.0);
            ui.checkbox(overwrite, tr!("Заменять существующие файлы", "Overwrite existing files", "Замінювати наявні файли"));
            ui.add_space(14.0);
            buttons_row(ui, |ui| {
                if btn(ui, title, color, Color32::WHITE).clicked() {
                    submit = true;
                }
                if btn(ui, tr!("Отмена", "Cancel", "Скасувати"), INPUT_BG(), TEXT()).clicked() {
                    cancel = true;
                }
            });
        });
        if submit {
            let mut d = PathBuf::from(dest.trim());
            if quokka_infra::archive::location(&d).is_some() {
                self.toast(tr!("Выберите обычную папку назначения вне архива", "Choose a regular destination folder outside the archive", "Виберіть звичайну папку призначення поза архівом"), true);
                true
            } else if d.as_os_str().is_empty() {
                self.toast(tr!("Укажите папку назначения", "Specify the destination folder", "Укажіть папку призначення"), true);
                true
            } else {
                if is_remote(&d) {
                    d = quokka_domain::remote::normalize(&d).unwrap_or(d);
                } else if d.is_relative() {
                    d = match quokka_domain::remote::join(&self.ap_ref().path, &d.to_string_lossy()) {
                        Some(r) => r,
                        None => self.ap_ref().path.join(d),
                    };
                }
                let sources = std::mem::take(sources);
                let overwrite = *overwrite;
                self.enqueue(if *mv {
                    OpSpec::Move { sources, dest: d, overwrite }
                } else {
                    OpSpec::Copy { sources, dest: d, overwrite }
                });
                false
            }
        } else {
            !cancel
        }
    }

    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context, esc: bool, enter: bool, sources: &mut Vec<PathBuf>, permanent: &mut bool) -> bool {
        let mut submit = enter;
        let mut cancel = esc;
        let permanent = *permanent;
        dialog(ctx, "delete", 440.0, |ui| {
            let n = items_text(sources.len() as u64);
            let (title, sub) = if permanent {
                (tr!("Удалить навсегда", "Delete permanently", "Видалити назавжди"), trf!("{n} будет удалено без возможности восстановления", "{n} will be deleted permanently", "{n} буде видалено без можливості відновлення"))
            } else {
                (tr!("Удалить в корзину", "Move to Recycle Bin", "Видалити до кошика"), trf!("{n} будет перемещено в корзину Windows", "{n} will be moved to the Windows Recycle Bin", "{n} буде переміщено до кошика Windows"))
            };
            dialog_header(ui, Glyph::Trash, RED, title, Some(&sub));
            for s in sources.iter().take(6) {
                let name = s.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(RichText::new(format!("•  {name}")).color(TEXT()));
            }
            if sources.len() > 6 {
                ui.label(RichText::new(trf!("…и ещё {}", "…and {} more", "…і ще {}", sources.len() - 6)).color(MUTED()));
            }
            ui.add_space(6.0);
            let note = if permanent {
                tr!("Это действие нельзя отменить.", "This action cannot be undone.", "Цю дію не можна скасувати.")
            } else {
                tr!("Файлы можно будет восстановить из корзины. Shift+Del — удалить навсегда.", "Files can be restored from the Recycle Bin. Shift+Del — delete permanently.", "Файли можна буде відновити з кошика. Shift+Del — видалити назавжди.")
            };
            ui.label(RichText::new(note).color(MUTED()).size(13.0));
            ui.add_space(14.0);
            buttons_row(ui, |ui| {
                if btn(ui, if permanent { tr!("Удалить", "Delete", "Видалити") } else { tr!("В корзину", "To Recycle Bin", "До кошика") }, RED, Color32::WHITE).clicked() {
                    submit = true;
                }
                if btn(ui, tr!("Отмена", "Cancel", "Скасувати"), INPUT_BG(), TEXT()).clicked() {
                    cancel = true;
                }
            });
        });
        if submit && !cancel {
            let sources = std::mem::take(sources);
            self.undo = None;
            self.enqueue(if permanent { OpSpec::Delete { sources } } else { OpSpec::Recycle { sources } });
            false
        } else {
            !cancel
        }
    }

    pub(super) fn editor_dialog(&mut self, ctx: &egui::Context, esc: bool, path: &mut PathBuf, text: &mut String, original: &mut String, confirm_close: &mut bool) -> bool {
        let dirty = text != original;
        let mut save = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S) || i.consume_key(Modifiers::NONE, Key::F2));
        let mut close = esc || ctx.input(|i| i.key_pressed(Key::F10));
        let mut discard = false;
        let screen = ctx.content_rect();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let sub = if dirty { tr!("Изменён — Ctrl+S, чтобы сохранить", "Modified — Ctrl+S to save", "Змінено — Ctrl+S, щоб зберегти").to_string() } else { remote::shown(path) };
        dialog(ctx, "editor", (screen.width() * 0.8).min(1200.0), |ui| {
            dialog_header(ui, Glyph::Pencil, if dirty { ORANGE } else { BLUE() }, &name, Some(&sub));
            egui::Frame::NONE.fill(INPUT_BG()).corner_radius(rad(10.0)).inner_margin(Margin::same(10)).show(ui, |ui| {
                egui::ScrollArea::both().max_height(screen.height() * 0.6).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(text)
                            .code_editor()
                            .font(mono(13.0))
                            .desired_width(f32::INFINITY)
                            .desired_rows(28)
                            .frame(egui::Frame::NONE),
                    );
                });
            });
            ui.add_space(12.0);
            buttons_row(ui, |ui| {
                if *confirm_close {
                    if btn(ui, tr!("Сохранить и закрыть", "Save and close", "Зберегти й закрити"), BLUE(), Color32::WHITE).clicked() {
                        save = true;
                        discard = true;
                    }
                    if btn(ui, tr!("Не сохранять", "Don’t save", "Не зберігати"), RED, Color32::WHITE).clicked() {
                        discard = true;
                        *original = text.clone();
                    }
                    if btn(ui, tr!("Отмена", "Cancel", "Скасувати"), INPUT_BG(), TEXT()).clicked() {
                        *confirm_close = false;
                    }
                    ui.label(RichText::new(tr!("Есть несохранённые изменения", "There are unsaved changes", "Є незбережені зміни")).color(ORANGE));
                } else {
                    if btn(ui, tr!("Закрыть", "Close", "Закрити"), INPUT_BG(), TEXT()).clicked() {
                        close = true;
                    }
                    if btn(ui, tr!("Сохранить", "Save", "Зберегти"), BLUE(), Color32::WHITE).clicked() {
                        save = true;
                    }
                }
            });
        });
        let mut keep = true;
        if save {
            match quokka_infra::xfer::write_all(&*path, text.as_bytes()) {
                Ok(()) => {
                    *original = text.clone();
                    self.toast(trf!("Сохранено: {name}", "Saved: {name}", "Збережено: {name}"), false);
                    self.reload_all();
                }
                Err(e) => {
                    self.toast(trf!("Не удалось сохранить: {e}", "Failed to save: {e}", "Не вдалося зберегти: {e}"), true);
                    discard = false;
                }
            }
        }
        if discard {
            keep = false;
        } else if close {
            if text != original {
                *confirm_close = true;
            } else {
                keep = false;
            }
        }
        keep
    }

    pub(super) fn unzip_dialog(&mut self, ctx: &egui::Context, esc: bool, enter: bool, archives: &mut Vec<PathBuf>, dest: &mut String, subfolder: &mut bool, overwrite: &mut bool, first: &mut bool) -> bool {
        let mut submit = false;
        let mut cancel = esc;
        let single = (archives.len() == 1).then(|| file_stem_of(&archives[0]));
        let title = match &single {
            Some(_) => trf!("Распаковать «{}»", "Extract “{}”", "Розпакувати «{}»", archives[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            None => trf!("Распаковать {}", "Extract {}", "Розпакувати {}", items_text(archives.len() as u64)),
        };
        dialog(ctx, "unzip", 520.0, |ui| {
            dialog_header(ui, Glyph::Archive, ORANGE, &title, Some(tr!("Папка назначения", "Destination folder", "Папка призначення")));
            let r = ui.add(egui::TextEdit::singleline(dest).desired_width(f32::INFINITY).margin(vec2(10.0, 8.0)).font(regular(15.0)));
            if *first {
                *first = false;
                r.request_focus();
            }
            if r.lost_focus() && enter {
                submit = true;
            }
            ui.add_space(8.0);
            let sub = match &single {
                Some(stem) => trf!("Создать папку «{stem}»", "Create folder “{stem}”", "Створити папку «{stem}»"),
                None => tr!("Каждый архив — в отдельную папку", "Each archive into its own folder", "Кожен архів — в окрему папку").to_string(),
            };
            ui.checkbox(subfolder, sub);
            ui.checkbox(overwrite, tr!("Заменять существующие файлы", "Overwrite existing files", "Замінювати наявні файли"));
            ui.add_space(14.0);
            buttons_row(ui, |ui| {
                if btn(ui, tr!("Распаковать", "Extract", "Розпакувати"), ORANGE, Color32::WHITE).clicked() {
                    submit = true;
                }
                if btn(ui, tr!("Отмена", "Cancel", "Скасувати"), INPUT_BG(), TEXT()).clicked() {
                    cancel = true;
                }
            });
        });
        if submit {
            let mut d = PathBuf::from(dest.trim());
            if d.as_os_str().is_empty() {
                self.toast(tr!("Укажите папку назначения", "Specify the destination folder", "Укажіть папку призначення"), true);
                true
            } else {
                if d.is_relative() {
                    d = self.ap_ref().path.join(d);
                }
                let (subfolder, overwrite) = (*subfolder, *overwrite);
                for archive in std::mem::take(archives) {
                    let dest = if subfolder { d.join(file_stem_of(&archive)) } else { d.clone() };
                    self.enqueue(OpSpec::Unzip { archive, dest, overwrite });
                }
                false
            }
        } else {
            !cancel
        }
    }

    pub(super) fn quit_dialog(&mut self, ctx: &egui::Context, esc: bool) -> bool {
        let mut stay = esc;
        let mut quit = false;
        let n = self.queue.pending_count() + usize::from(self.queue.running().is_some());
        dialog(ctx, "quit", 440.0, |ui| {
            dialog_header(ui, Glyph::Question, ORANGE, tr!("Операции ещё выполняются", "Operations are still running", "Операції ще виконуються"), Some(&trf!("Незавершённых операций: {n}", "Unfinished operations: {n}", "Незавершених операцій: {n}")));
            ui.label(RichText::new(tr!("Если выйти сейчас, текущая операция будет прервана, а ожидающие — отменены.", "If you exit now, the current operation will be aborted and pending ones cancelled.", "Якщо вийти зараз, поточну операцію буде перервано, а ті, що очікують, — скасовано.")).color(TEXT()));
            ui.add_space(14.0);
            buttons_row(ui, |ui| {
                if btn(ui, tr!("Прервать и выйти", "Abort and exit", "Перервати й вийти"), RED, Color32::WHITE).clicked() {
                    quit = true;
                }
                if btn(ui, tr!("Остаться", "Stay", "Залишитися"), INPUT_BG(), TEXT()).clicked() {
                    stay = true;
                }
            });
        });
        if quit {
            self.queue.cancel_all();
            self.quitting = true;
            false
        } else {
            !stay
        }
    }

    pub(super) fn message_dialog(&mut self, ctx: &egui::Context, esc: bool, enter: bool, title: &mut String, text: &mut String) -> bool {
        let mut close = esc || enter;
        dialog(ctx, "message", 420.0, |ui| {
            dialog_header(ui, Glyph::Question, ORANGE, title, None);
            ui.label(RichText::new(text.as_str()).color(TEXT()));
            ui.add_space(14.0);
            buttons_row(ui, |ui| {
                if btn(ui, tr!("ОК", "OK", "OK"), BLUE(), Color32::WHITE).clicked() {
                    close = true;
                }
            });
        });
        !close
    }

    pub(super) fn modal_ui(&mut self, ctx: &egui::Context) {
        let mut modal = std::mem::replace(&mut self.modal, Modal::None);
        let x_close = take_dialog_close(ctx);
        let esc = x_close || ctx.input(|i| i.key_pressed(Key::Escape));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let keep = match &mut modal {
            Modal::None => false,
            Modal::Filter { first } => self.filter_dialog(ctx, esc, enter, first),
            Modal::Help => self.help_dialog(ctx, esc),
            Modal::Columns(editor) => {
                let outcome = editor.show(ctx, esc, enter);
                if outcome == columns::Outcome::Apply {
                    self.settings.columns[editor.pane] = editor.layout.clone();
                    self.save_settings();
                }
                if outcome != columns::Outcome::Open && editor.from_settings {
                    self.modal = Modal::Settings { group: SettingsGroup::View, filter: String::new() };
                }
                outcome == columns::Outcome::Open
            }
            Modal::About => self.about_ui(ctx, esc || enter),
            Modal::Settings { group, filter } => self.settings_dialog(ctx, esc, group, filter),
            Modal::PlaceEdit(ed) => {
                let mut submit = false;
                let mut cancel = esc;
                let cache = &mut self.icon_cache;
                let title = if ed.index.is_some() { tr!("Изменить избранное", "Edit favorite", "Змінити вибране") } else { tr!("Добавить в избранное", "Add to favorites", "Додати до вибраного") };
                dialog(ctx, "place-edit", 620.0, |ui| {
                    // header with a live preview of the chosen icon
                    let folder = PathBuf::from(ed.path.trim());
                    let preview = match ed.icon.as_deref() {
                        Some(spec) => Look { glyph: ed.glyph, tex: icon_texture(cache, ctx, spec, &folder, 64), tint: None },
                        None => Look { glyph: ed.glyph, tex: None, tint: ed.color.map(|[r, g, b]| Color32::from_rgb(r, g, b)) },
                    };
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                        ui.painter().rect_filled(r, rad(14.0), INPUT_BG());
                        draw_look(ui.painter(), r.shrink(12.0), preview, SLATE());
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(title).font(semibold(18.0)).color(TEXT()));
                            let what = match ed.icon.as_deref() {
                                Some(spec) => iconsrc::describe(spec),
                                None => tr!("Стандартный значок", "Default icon", "Стандартна піктограма").into(),
                            };
                            ui.label(RichText::new(what).size(13.0).color(MUTED()));
                        });
                    });
                    ui.add_space(12.0);

                    ui.columns(2, |cols| {
                        cols[0].label(RichText::new(tr!("Название", "Name", "Назва")).color(TEXT_SOFT()).size(13.0));
                        let r = cols[0].add(egui::TextEdit::singleline(&mut ed.name).desired_width(f32::INFINITY).margin(vec2(10.0, 8.0)).font(regular(15.0)));
                        if ed.first {
                            ed.first = false;
                            r.request_focus();
                        }
                        if r.lost_focus() && enter {
                            submit = true;
                        }
                        cols[1].label(RichText::new(tr!("Папка (пусто — «Этот компьютер»)", "Folder (empty — “This PC”)", "Папка (порожньо — «Цей ПК»)")).color(TEXT_SOFT()).size(13.0));
                        let r = cols[1].add(egui::TextEdit::singleline(&mut ed.path).desired_width(f32::INFINITY).margin(vec2(10.0, 8.0)).font(regular(14.0)));
                        if r.lost_focus() && enter {
                            submit = true;
                        }
                    });
                    ui.add_space(10.0);

                    // source tabs
                    ui.horizontal(|ui| {
                        for (t, label) in [(IconTab::Builtin, tr!("Стандартные", "Standard", "Стандартні")), (IconTab::Windows, tr!("Значки Windows", "Windows icons", "Піктограми Windows")), (IconTab::File, tr!("Свой файл", "Custom file", "Свій файл"))] {
                            if pill(ui, label, ed.tab == t).clicked() && ed.tab != t {
                                ed.tab = t;
                                ed.page = 0;
                                ed.lib_count = None;
                                if t == IconTab::Windows && !ed.lib.starts_with(std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default()) {
                                    ed.lib = iconsrc::system_lib("imageres.dll");
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);
                    egui::Frame::NONE.fill(INPUT_BG()).corner_radius(rad(12.0)).inner_margin(Margin::same(12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(250.0);
                        match ed.tab {
                            IconTab::Builtin => {
                                let tint = ed.color.map(|[r, g, b]| Color32::from_rgb(r, g, b));
                                if icon_picker(ui, &mut ed.glyph, tint, ed.icon.is_none()) {
                                    ed.icon = None;
                                }
                                ui.add_space(10.0);
                                ui.label(RichText::new(tr!("Цвет значка", "Icon color", "Колір піктограми")).color(TEXT_SOFT()).size(13.0));
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for (c, name) in icon_colors() {
                                        let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                                        let on = ed.color == c;
                                        let p = ui.painter();
                                        match c {
                                            Some([cr, cg, cb]) => {
                                                p.circle_filled(r.center(), 11.0, Color32::from_rgb(cr, cg, cb));
                                            }
                                            None => {
                                                p.circle_stroke(r.center(), 10.5, Stroke::new(1.5, SLATE()));
                                                p.line_segment([r.center() + vec2(-7.0, 7.0), r.center() + vec2(7.0, -7.0)], Stroke::new(1.5, SLATE()));
                                            }
                                        }
                                        if on {
                                            p.circle_stroke(r.center(), 13.5, Stroke::new(2.0, BLUE()));
                                        } else if resp.hovered() {
                                            p.circle_stroke(r.center(), 13.5, Stroke::new(1.5, BORDER()));
                                        }
                                        if resp.on_hover_text(name).clicked() {
                                            ed.color = c;
                                            ed.icon = None;
                                        }
                                    }
                                    let mut rgb = ed.color.unwrap_or([22, 119, 255]);
                                    if ui.color_edit_button_srgb(&mut rgb).on_hover_text(tr!("Любой цвет", "Any color", "Будь-який колір")).changed() {
                                        ed.color = Some(rgb);
                                        ed.icon = None;
                                    }
                                });
                            }
                            IconTab::Windows => {
                                ui.horizontal(|ui| {
                                    let cur = ed.lib.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                                    let label = iconsrc::windows_libs().iter().find(|(_, f)| *f == cur).map(|(l, _)| *l).unwrap_or(tr!("Библиотека", "Library", "Бібліотека"));
                                    egui::ComboBox::from_id_salt("icon-lib").selected_text(label).width(260.0).show_ui(ui, |ui| {
                                        for (l, f) in iconsrc::windows_libs() {
                                            if ui.selectable_label(cur == f, l).clicked() {
                                                ed.lib = iconsrc::system_lib(f);
                                                ed.lib_count = None;
                                                ed.page = 0;
                                            }
                                        }
                                    });
                                    let on = ed.icon.as_deref() == Some(iconsrc::SHELL);
                                    if pill(ui, tr!("Значок самой папки", "The folder’s own icon", "Піктограма самої папки"), on).on_hover_text(tr!("Тот значок, что показывает Проводник (учитывает desktop.ini)", "The icon Explorer shows (respects desktop.ini)", "Та піктограма, яку показує Провідник (враховує desktop.ini)")).clicked() {
                                        ed.icon = Some(iconsrc::SHELL.into());
                                    }
                                });
                                ui.add_space(8.0);
                                resource_grid(ui, cache, ctx, ed);
                            }
                            IconTab::File => {
                                ui.horizontal(|ui| {
                                    if jb_btn(ui, tr!("Выбрать файл…", "Choose file…", "Вибрати файл…"), false).clicked() {
                                        if let Some(f) = iconsrc::pick_file() {
                                            if iconsrc::is_resource_file(&f) && iconsrc::count(&f) > 1 {
                                                ed.lib = f.clone();
                                                ed.lib_count = None;
                                                ed.page = 0;
                                                ed.icon = Some(iconsrc::make_spec(&f, 0));
                                            } else {
                                                ed.icon = Some(f.display().to_string());
                                            }
                                        }
                                    }
                                    ui.label(RichText::new(tr!("ico, png, jpg, svg, bmp, gif, webp, а также exe и dll", "ico, png, jpg, svg, bmp, gif, webp, as well as exe and dll", "ico, png, jpg, svg, bmp, gif, webp, а також exe і dll")).size(12.5).color(MUTED()));
                                });
                                ui.add_space(8.0);
                                let own_lib = iconsrc::is_resource_file(&ed.lib)
                                    && !ed.lib.starts_with(std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default());
                                if own_lib {
                                    ui.label(RichText::new(trf!("Значки из {}", "Icons from {}", "Піктограми з {}", ed.lib.display())).size(12.5).color(TEXT_SOFT()));
                                    resource_grid(ui, cache, ctx, ed);
                                } else if let Some(spec) = ed.icon.clone().filter(|s| s != iconsrc::SHELL) {
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                                        match icon_texture(cache, ctx, &spec, &folder, 64) {
                                            Some(t) => {
                                                ui.painter().image(t, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                            }
                                            None => {
                                                ui.painter().text(r.center(), Align2::CENTER_CENTER, "?", semibold(28.0), RED);
                                            }
                                        }
                                        ui.label(RichText::new(spec.as_str()).size(12.5).color(TEXT_SOFT()));
                                    });
                                } else {
                                    ui.label(RichText::new(tr!("Файл не выбран", "No file selected", "Файл не вибрано")).color(MUTED()));
                                }
                            }
                        }
                    });
                    if let Some(e) = &ed.error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(e.as_str()).color(RED).size(13.0));
                    }
                    ui.add_space(14.0);
                    buttons_row(ui, |ui| {
                        if btn(ui, tr!("Сохранить", "Save", "Зберегти"), BLUE(), Color32::WHITE).clicked() {
                            submit = true;
                        }
                        if btn(ui, tr!("Отмена", "Cancel", "Скасувати"), INPUT_BG(), TEXT()).clicked() {
                            cancel = true;
                        }
                    });
                });
                let mut done = cancel;
                if submit {
                    let p = PathBuf::from(ed.path.trim());
                    if ed.name.trim().is_empty() {
                        ed.error = Some(tr!("Введите название", "Enter a name", "Введіть назву").into());
                    } else if !p.as_os_str().is_empty() && !p.is_dir() {
                        ed.error = Some(tr!("Такой папки нет", "No such folder", "Такої папки немає").into());
                    } else {
                        let place = Place {
                            name: ed.name.trim().to_string(),
                            path: p,
                            glyph: ed.glyph,
                            icon: ed.icon.clone(),
                            color: ed.color,
                        };
                        match ed.index {
                            Some(i) if i < self.settings.places.len() => self.settings.places[i] = place,
                            _ => self.settings.places.push(place),
                        }
                        self.save_settings();
                        done = true;
                    }
                }
                if done && ed.from_settings {
                    self.modal = Modal::Settings { group: SettingsGroup::Sidebar, filter: String::new() };
                }
                !done
            }
            Modal::Input { kind, title, label, text, first, error } => self.input_dialog(ctx, esc, enter, kind, title, label, text, first, error),
            Modal::Transfer { mv, sources, dest, overwrite, first } => self.transfer_dialog(ctx, esc, enter, mv, sources, dest, overwrite, first),
            Modal::ConfirmDelete { sources, permanent } => self.delete_dialog(ctx, esc, enter, sources, permanent),
            Modal::Preview(viewer) => viewer.show(ctx, esc),
            Modal::Editor { path, text, original, confirm_close } => self.editor_dialog(ctx, esc, path, text, original, confirm_close),
            Modal::Unzip { archives, dest, subfolder, overwrite, first } => self.unzip_dialog(ctx, esc, enter, archives, dest, subfolder, overwrite, first),
            Modal::ConfirmQuit => self.quit_dialog(ctx, esc),
            Modal::Find(fd) => self.find_ui(ctx, fd, esc, x_close, enter),
            Modal::MultiRename(d) => self.multi_rename_ui(ctx, d, esc, enter),
            Modal::Connect(d) => self.connect_ui(ctx, d, esc, enter),
            Modal::Update(d) => self.update_ui(ctx, d, esc),
            Modal::Convert(d) => self.convert_ui(ctx, d, esc, enter),
            Modal::Message { title, text } => self.message_dialog(ctx, esc, enter, title, text),
        };
        if keep && matches!(self.modal, Modal::None) {
            self.modal = modal;
        } else if let Modal::Find(fd) = modal {
            self.find = Some(fd);
        }
        if self.resume_find && matches!(self.modal, Modal::None) {
            self.resume_find = false;
            if let Some(fd) = self.find.take() {
                self.modal = Modal::Find(fd);
            }
        }
    }
}
