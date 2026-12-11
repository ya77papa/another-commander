//! Keyboard handling and the action dispatcher: every command — key, button, menu item — ends up in `run`.

use quokka_domain::{tr, trf};
use super::*;

impl QuokkaApp {
    pub(super) fn text_focus(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.focused())
            .is_some_and(|f| f == path_edit_id(0) || f == path_edit_id(1))
    }

    pub(super) fn idle(&self) -> bool {
        matches!(self.modal, Modal::None)
    }

    pub(super) fn handle_keys(&mut self, ctx: &egui::Context) {
        let typing = self.text_focus(ctx);
        let page = ((self.ap_ref().view_height / ROW_H) as isize - 1).max(1);
        let mut acts = Vec::new();
        let mut side = None;
        ctx.input_mut(|i| {
            // the user's shortcuts first, matched exactly: egui's `consume_key` matches
            // modifiers loosely (`NONE, ArrowUp` would also eat Alt+↑)
            acts.extend(hotkeys::take_actions(&mut i.events, typing));
            if i.consume_key(Modifiers::NONE, Key::Tab) {
                acts.push(Action::SwitchPanel);
            }
            let nav = [
                (Key::ArrowUp, Action::Cursor(-1)),
                (Key::ArrowDown, Action::Cursor(1)),
                (Key::PageUp, Action::Cursor(-page)),
                (Key::PageDown, Action::Cursor(page)),
            ];
            // every auto-repeat of the frame counts: `consume_key` takes one press
            for (k, a) in nav {
                while i.consume_key(Modifiers::NONE, k) {
                    acts.push(a.clone());
                }
            }
            if !typing {
                let mods = i.modifiers;
                acts.extend(clipboard_actions(&mut i.events, mods));
                let keys = [
                    (Modifiers::NONE, Key::Home, Action::CursorFirst),
                    (Modifiers::NONE, Key::End, Action::CursorLast),
                    (Modifiers::NONE, Key::Enter, Action::Open),
                    (Modifiers::NONE, Key::Backspace, Action::GoUp),
                    (Modifiers::NONE, Key::Insert, Action::MarkMove),
                    (Modifiers::NONE, Key::Space, Action::Mark),
                    (Modifiers::NONE, Key::Escape, Action::ClearMarks),
                ];
                for (m, k, a) in keys {
                    if i.consume_key(m, k) {
                        acts.push(a);
                    }
                }
            } else if i.key_pressed(Key::Escape) {
                acts.push(Action::ClearSearch);
            }
            // mouse side buttons: X1 = back, X2 = forward
            let back = i.pointer.button_pressed(egui::PointerButton::Extra1);
            let fwd = i.pointer.button_pressed(egui::PointerButton::Extra2);
            if back || fwd {
                // act on the pane under the pointer, if any; otherwise on the active one
                if let Some(pos) = i.pointer.hover_pos() {
                    if let Some(p) = self.pane_rects.iter().position(|r| r.is_some_and(|r| r.contains(pos))) {
                        side = Some(p);
                    }
                }
                acts.push(if back { Action::Back } else { Action::Forward });
            }
        });
        if let Some(p) = side {
            self.active = p;
        }
        self.actions.extend(acts);
    }

    pub(super) fn focus_policy(&mut self, ctx: &egui::Context) {
        if self.idle() {
            if let Some(f) = ctx.memory(|m| m.focused()) {
                let editing = |i: usize| self.sides[i].panel().editing_path.is_some();
                let ok = (f == path_edit_id(0) && editing(0))
                    || (f == path_edit_id(1) && editing(1));
                if !ok {
                    ctx.memory_mut(|m| m.surrender_focus(f));
                }
            }
        }
    }

    pub(super) fn run(&mut self, a: Action, ctx: &egui::Context) {
        if is_remote(&self.ap_ref().path) && remote::local_only(&a) {
            self.toast(tr!("На сервере это действие недоступно", "This action is not available on a server", "На сервері ця дія недоступна"), true);
            return;
        }
        // a server folder we are not logged in to (favorite, typed path, history): log in first
        if let Action::GoTo(p) = &a {
            if let Some((site, _)) = quokka_domain::remote::split(p).filter(|_| is_device(p)) {
                if !quokka_infra::net::is_connected(&site) {
                    self.toast(trf!("Устройство «{}» не подключено", "Device “{}” is not connected", "Пристрій «{}» не підключено", site.host), true);
                    return;
                }
            }
            if quokka_domain::remote::split(p).is_some_and(|(site, _)| !quokka_infra::net::is_connected(&site)) {
                let p = p.clone();
                self.open_connect(Some(&p));
                return;
            }
        }
        if quokka_infra::archive::location(&self.ap_ref().path).is_some() && matches!(a,
            Action::Rename | Action::MultiRename | Action::Move | Action::Delete | Action::DeletePermanent |
            Action::Edit | Action::EditBuiltin | Action::MkDir | Action::NewFile | Action::CreateWindows |
            Action::ClipboardCut | Action::ClipboardCopy | Action::ClipboardPaste | Action::Zip | Action::Unzip | Action::FindFiles | Action::ConvertImages |
            Action::WindowsMenu | Action::FolderWindowsMenu) {
            self.toast(tr!("Архив открыт только для чтения. F5 — извлечь выбранное.", "Archive is read-only. F5 extracts selected items.", "Архів відкрито лише для читання. F5 — розпакувати вибране."), true);
            return;
        }
        match a {
            Action::OpenTerminal => {
                let path = self.ap_ref().path.clone();
                if let Some((site, dir)) = quokka_domain::remote::split(&path) {
                    self.open_ssh_terminal(&site, Some(&dir));
                } else if let Err(e) = fsops::open_terminal(&path) {
                    self.toast(e.to_string(), true);
                }
            }
            Action::InvertSelection => self.ap().invert_marks(),
            Action::SelectMask | Action::UnselectMask => {
                let select = a == Action::SelectMask;
                self.modal = Modal::Input {
                    kind: InputKind::Selection(select),
                    title: if select { tr!("Выделить по маске", "Select by mask", "Виділити за маскою") } else { tr!("Снять выделение по маске", "Deselect by mask", "Зняти виділення за маскою") }.into(),
                    label: tr!("* — любые символы, ? — один символ; несколько масок через ;", "* — any characters, ? — one character; separate masks with ;", "* — будь-які символи, ? — один символ; кілька масок через ;").into(),
                    text: "*.*".into(), first: true, error: None,
                };
            }
            Action::CalculateSizes | Action::CalculateAllSizes => {
                let count = self.ap().calculate_sizes(a == Action::CalculateAllSizes);
                if count == 0 { self.toast(tr!("Выберите папку для расчёта размера", "Select a folder to calculate its size", "Виберіть папку для обчислення розміру"), false); }
            }
            Action::CancelSizes => self.ap().folder_sizes.stop(),
            Action::Help => self.modal = Modal::Help,
            Action::Connect => self.open_connect(None),
            Action::Disconnect => self.disconnect_current(),
            Action::DisconnectFrom(path) => self.disconnect_from(&path),
            Action::TabClosed(path) => self.tab_closed(&path),
            Action::OpenInOtherPane(from, path) => self.open_in_other_pane(from, path),
            Action::About => self.modal = Modal::About,
            Action::FindFiles => self.open_find(),
            Action::UndoDelete => match self.undo.take() {
                Some(Undo::Recycle(originals)) => {
                    self.toast = None;
                    self.enqueue(OpSpec::Restore { originals });
                }
                Some(Undo::Move(pairs)) => {
                    self.toast = None;
                    let pairs = pairs.into_iter().rev().map(|(from, to)| (to, from)).collect();
                    self.enqueue(OpSpec::MoveBack { pairs });
                }
                Some(Undo::Rename(pairs)) => {
                    self.toast = None;
                    let back: Vec<(PathBuf, PathBuf)> = pairs.into_iter().map(|(old, new)| (new, old)).collect();
                    let dirs: Vec<PathBuf> = back.iter().filter_map(|(_, p)| p.parent().map(PathBuf::from)).collect();
                    match quokka_infra::rename::rename_batch(&back) {
                        Ok(done) => self.toast(trf!("Переименование отменено: {}", "Rename undone: {}", "Перейменування скасовано: {}", items_text(done.len() as u64)), false),
                        Err(e) => self.toast(e, true),
                    }
                    self.reload_dirs(&dirs);
                }
                None => self.toast(tr!("Нечего отменять", "Nothing to undo", "Нічого скасовувати"), false),
            },
            Action::MultiRename => self.open_multi_rename(),
            Action::ConvertImages => self.open_convert(ctx),
            Action::ConfigureColumns(pane) => {
                self.modal = Modal::Columns(columns::ColumnsDialog::new(pane, self.settings.columns[pane].clone(), false));
            }
            Action::Settings => self.modal = Modal::Settings { group: SettingsGroup::View, filter: String::new() },
            // with quick view on, the other pane is the preview: there is nothing to switch to
            Action::SwitchPanel if self.quick_view.is_some() => {}
            Action::SwitchPanel => self.active = 1 - self.active,
            Action::QuickView => {
                self.quick_view = match self.quick_view {
                    Some(_) => None,
                    None => Some(quickview::QuickView::new(ctx, 1 - self.active)),
                };
            }
            Action::Cursor(d) => self.ap().move_cursor(d),
            Action::CursorFirst => self.ap().set_cursor(0),
            Action::CursorLast => self.ap().set_cursor(usize::MAX),
            Action::Mark => {
                let p = self.ap();
                let c = p.cursor;
                p.toggle_mark(c);
            }
            Action::MarkMove => {
                let p = self.ap();
                let c = p.cursor;
                p.toggle_mark(c);
                p.move_cursor(1);
            }
            Action::MarkAll => self.ap().mark_all(),
            Action::ClearMarks => self.ap().marked.clear(),
            Action::Open => self.open_current(),
            Action::GoUp => {
                let r = self.ap().go_up();
                self.report(r);
            }
            Action::Back => {
                let r = self.ap().go_back();
                self.report(r);
            }
            Action::Forward => {
                let r = self.ap().go_forward();
                self.report(r);
            }
            Action::GoTo(path) => {
                let r = self.ap().navigate(path);
                self.report(r);
            }
            Action::Refresh => {
                self.drives = self.services.fs.drives();
                self.refresh_drive_space();
                self.reload_all();
            }
            Action::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                self.sync_settings();
                self.save_settings();
                let h = self.settings.show_hidden;
                self.toast(if h { tr!("Скрытые файлы показаны", "Hidden files are shown", "Приховані файли показано") } else { tr!("Скрытые файлы не показываются", "Hidden files are not shown", "Приховані файли не показуються") }, false);
            }
            Action::ToggleDual => {
                self.settings.dual = !self.settings.dual;
                self.save_settings();
            }
            Action::Quit => {
                self.exit_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Action::FocusSearch => {
                self.modal = Modal::Filter { first: true };
            }
            Action::ClearSearch => {
                let p = self.ap();
                p.filter.clear();
                p.apply_filter();
                ctx.memory_mut(|m| m.surrender_focus(self.search_id));
            }
            Action::NewTab => {
                let side = &mut self.sides[self.active];
                let dup = side.panel().duplicate();
                side.tabs.insert(side.cur + 1, dup);
                side.cur += 1;
            }
            Action::CloseTab => {
                let side = &mut self.sides[self.active];
                if side.tabs.len() > 1 {
                    let closed = side.tabs.remove(side.cur);
                    side.cur = side.cur.min(side.tabs.len() - 1);
                    self.tab_closed(&closed.path);
                }
            }
            Action::AddCurrentFavorite => self.place_op(PlaceOp::Add, false),
            Action::OpenInExplorer => {
                let path = self.ap_ref().path.clone();
                if path.as_os_str().is_empty() {
                    return;
                }
                if let Err(e) = fsops::open_external(&path) {
                    self.toast(trf!("Не удалось открыть Проводник: {e}", "Failed to open Explorer: {e}", "Не вдалося відкрити Провідник: {e}"), true);
                }
            }
            Action::CheckUpdates => self.check_updates_now(),
            Action::ToggleRegex => {
                self.settings.regex = !self.settings.regex;
                self.sync_settings();
                self.save_settings();
            }
            Action::Properties | Action::FolderProperties => {
                let p = self.ap_ref();
                let mut paths = if matches!(a, Action::Properties) { p.targets() } else { Vec::new() };
                if paths.is_empty() {
                    match p.current() {
                        Some(e) if e.is_drive && matches!(a, Action::Properties) => paths.push(e.path.clone()),
                        _ if !p.is_pc() => paths.push(p.path.clone()),
                        _ => {}
                    }
                }
                if paths.is_empty() {
                    return;
                }
                if paths.iter().any(|path| quokka_infra::archive::is_member(path)) {
                    self.toast(tr!("Свойства недоступны внутри архива", "Properties are not available inside an archive", "Властивості недоступні всередині архіву"), true);
                    return;
                }
                if let Err(e) = quokka_infra::shell_props::show(&paths) {
                    self.toast(trf!("Не удалось открыть свойства: {e}", "Could not open properties: {e}", "Не вдалося відкрити властивості: {e}"), true);
                }
            }
            Action::WindowsMenuOf(path) => {
                let path = shell_name(&path);
                #[cfg(windows)]
                match quokka_infra::shell_menu::show(self.hwnd, &[path.clone()], &path) {
                    Ok(quokka_infra::shell_menu::Picked::Done) => self.refresh_drive_space(),
                    Ok(_) => {}
                    Err(e) => self.toast(trf!("Не удалось показать меню Windows: {e}", "Could not show the Windows menu: {e}", "Не вдалося показати меню Windows: {e}"), true),
                }
                #[cfg(not(windows))]
                let _ = path;
            }
            Action::PropertiesOf(path) => {
                if let Err(e) = quokka_infra::shell_props::show(&[shell_name(&path)]) {
                    self.toast(trf!("Не удалось открыть свойства: {e}", "Could not open properties: {e}", "Не вдалося відкрити властивості: {e}"), true);
                }
            }
            Action::Eject(path) => {
                // leave the drive in every tab so Windows can lock the volume
                for si in 0..2 {
                    for p in &mut self.sides[si].tabs {
                        if p.path.starts_with(&path) {
                            let _ = p.navigate(PathBuf::new());
                        }
                    }
                }
                #[cfg(windows)]
                if let Err(e) = quokka_infra::shell_menu::invoke_verb(self.hwnd, &path, "eject") {
                    self.toast(trf!("Не удалось извлечь {}: {e}", "Could not eject {}: {e}", "Не вдалося розпакувати {}: {e}", root_label(&path)), true);
                }
            }
            Action::OpenInNewTab(path) => self.open_in_new_tab(path),
            Action::AddFavoritePath(path) => self.place_op(PlaceOp::AddPath(path), false),
            Action::WindowsMenu | Action::FolderWindowsMenu => {
                #[cfg(windows)]
                {
                    let p = self.ap_ref();
                    let mut items = Vec::new();
                    if a == Action::WindowsMenu {
                        items = p.targets();
                        if items.is_empty() {
                            if let Some(e) = p.current().filter(|e| e.is_drive) {
                                items.push(e.path.clone());
                            }
                        }
                    }
                    if items.is_empty() && p.is_pc() {
                        return;
                    }
                    let folder = p.path.clone();
                    match quokka_infra::shell_menu::show(self.hwnd, &items, &folder) {
                        Ok(quokka_infra::shell_menu::Picked::Rename) => self.run(Action::Rename, ctx),
                        Ok(quokka_infra::shell_menu::Picked::Done) => {
                            if !folder.as_os_str().is_empty() {
                                self.reload_dirs(&[folder]);
                            }
                        }
                        Ok(quokka_infra::shell_menu::Picked::None) => {}
                        Err(e) => self.toast(trf!("Не удалось показать меню Windows: {e}", "Could not show the Windows menu: {e}", "Не вдалося показати меню Windows: {e}"), true),
                    }
                }
            }
            Action::EditPath => {
                let p = self.ap();
                p.editing_path = Some(remote::shown(&p.path));
                p.focus_path_edit = true;
            }
            Action::Rename if self.ap_ref().marked.len() > 1 => self.open_multi_rename(),
            Action::Rename => {
                let Some(e) = self.ap_ref().current().cloned() else { return };
                if e.is_parent || e.is_drive {
                    return;
                }
                self.modal = Modal::Input {
                    kind: InputKind::Rename(e.path.clone()),
                    title: tr!("Переименование", "Rename", "Перейменування").into(),
                    label: trf!("Новое имя для «{}»", "New name for “{}”", "Нове ім’я для «{}»", e.name),
                    text: e.name.clone(),
                    first: true,
                    error: None,
                };
            }
            Action::AddFavorite => {
                // folder under the cursor, otherwise the folder that is open
                let p = self.ap_ref();
                let path = match p.current() {
                    Some(e) if e.is_dir && !e.is_parent => e.path.clone(),
                    _ => p.path.clone(),
                };
                if path.as_os_str().is_empty() {
                    self.place_op(PlaceOp::Add, false);
                } else {
                    self.place_op(PlaceOp::AddPath(path), false);
                }
            }
            Action::Zip => {
                let sources = self.ap_ref().targets();
                if sources.is_empty() {
                    self.toast(tr!("Ничего не выбрано", "Nothing selected", "Нічого не вибрано"), true);
                    return;
                }
                let base = if sources.len() == 1 {
                    let p = &sources[0];
                    if p.is_dir() {
                        p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    } else {
                        p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    }
                } else {
                    self.ap_ref().title()
                };
                let base = if base.is_empty() { tr!("Архив", "Archive", "Архів").to_string() } else { base };
                let name = format!("{base}.zip");
                // this panel or, like F5, the other one — whichever was chosen last time
                let dir = match self.output_dirs().1 {
                    Some(other) if !ctx.data(|d| d.get_temp::<bool>(zip_here_id())).unwrap_or(false) => other,
                    _ => self.ap_ref().path.clone(),
                };
                let text = if dir.as_os_str().is_empty() { name } else { dir.join(name).display().to_string() };
                let label = trf!("Будет упаковано: {}", "Will be packed: {}", "Буде запаковано: {}", items_text(sources.len() as u64));
                self.modal = Modal::Input {
                    kind: InputKind::Zip(sources),
                    title: tr!("Создать ZIP-архив", "Create ZIP archive", "Створити ZIP-архів").into(),
                    label,
                    text,
                    first: true,
                    error: None,
                };
            }
            Action::Unzip => {
                let archives: Vec<PathBuf> = self.ap_ref().targets().into_iter().filter(|p| is_zip(p)).collect();
                if archives.is_empty() {
                    self.toast(tr!("Выберите ZIP-архив", "Select a ZIP archive", "Виберіть ZIP-архів"), true);
                    return;
                }
                // like F5: unpack into the other panel
                let dest = self.dest_dir().display().to_string();
                self.modal = Modal::Unzip { archives, dest, subfolder: true, overwrite: false, first: true };
            }
            Action::ToggleQueue => self.queue_open = !self.queue_open,
            Action::CreateWindows => {
                #[cfg(windows)]
                if !self.ap_ref().is_pc() {
                    let path = self.ap_ref().path.clone();
                    match quokka_infra::shell_new::show(self.hwnd, &path) {
                        Ok(Some(created)) => {
                            let name = created.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            self.modal = Modal::Input {
                                kind: InputKind::Rename(created),
                                title: tr!("Имя нового файла", "New file name", "Ім’я нового файлу").into(),
                                label: trf!("Создать в {}", "Create in {}", "Створити в {}", path.display()),
                                text: name,
                                first: true,
                                error: None,
                            };
                        }
                        Ok(None) => {}
                        Err(error) => self.toast(trf!("Не удалось создать файл: {}", "Could not create file: {}", "Не вдалося створити файл: {}", error), true),
                    }
                    self.reload_dirs(&[path]);
                }
            }
            Action::MkDir | Action::NewFile => {
                if self.ap_ref().is_pc() {
                    self.toast(tr!("Сначала откройте папку", "Open a folder first", "Спершу відкрийте папку"), true);
                    return;
                }
                let dir = a == Action::MkDir;
                self.modal = Modal::Input {
                    kind: if dir { InputKind::MkDir } else { InputKind::NewFile },
                    title: if dir { tr!("Новая папка", "New folder", "Нова папка") } else { tr!("Новый файл", "New file", "Новий файл") }.into(),
                    label: trf!("Создать в {}", "Create in {}", "Створити в {}", remote::shown(&self.ap_ref().path)),
                    text: if dir { tr!("Новая папка", "New folder", "Нова папка") } else { tr!("Новый файл.txt", "New file.txt", "Новий файл.txt") }.into(),
                    first: true,
                    error: None,
                };
            }
            Action::View => {
                let Some(e) = self.ap_ref().current().cloned() else { return };
                if e.is_dir {
                    self.open_current();
                } else {
                    self.modal = load_viewer(e.path);
                }
            }
            Action::Edit | Action::EditBuiltin => {
                let Some(e) = self.ap_ref().current().cloned() else { return };
                if e.is_dir || e.is_drive {
                    self.toast(tr!("Папку нельзя редактировать", "A folder cannot be edited", "Папку не можна редагувати"), true);
                } else if a == Action::EditBuiltin {
                    self.modal = load_editor(e.path);
                } else if let Err(err) = fsops::open_in_editor(&self.settings.editor, &e.path) {
                    self.toast(trf!("Не удалось запустить редактор: {err}. Встроенный — Shift+F4", "Failed to start the editor: {err}. Built-in one — Shift+F4", "Не вдалося запустити редактор: {err}. Вбудований — Shift+F4"), true);
                }
            }
            Action::Copy | Action::Move => {
                let sources = self.ap_ref().targets();
                if sources.is_empty() {
                    self.toast(tr!("Ничего не выбрано", "Nothing selected", "Нічого не вибрано"), true);
                    return;
                }
                let mut other = self.other_path();
                if quokka_infra::archive::location(&other).is_some() { other = PathBuf::new(); }
                let dest = if other.as_os_str().is_empty() { String::new() } else { remote::shown(&other) };
                self.modal = Modal::Transfer { mv: a == Action::Move, sources, dest, overwrite: false, first: true };
            }
            Action::ClipboardCopy | Action::ClipboardCut => {
                let paths = self.ap_ref().targets();
                if paths.is_empty() {
                    self.toast(tr!("Ничего не выбрано", "Nothing selected", "Нічого не вибрано"), true);
                    return;
                }
                let cut = a == Action::ClipboardCut;
                let count = paths.len();
                match crate::clipboard::write(self.hwnd, &crate::clipboard::Files { paths, cut }) {
                    Ok(()) => self.toast(trf!("{}: {}. Перейдите в папку и нажмите Ctrl+V", "{}: {}. Go to a folder and press Ctrl+V", "{}: {}. Перейдіть до папки й натисніть Ctrl+V",
                        if cut { tr!("Вырезано", "Cut", "Вирізано") } else { tr!("В буфере обмена", "Copied to clipboard", "У буфері обміну") }, items_text(count as u64)), false),
                    Err(err) => self.toast(err, true),
                }
            }
            Action::ClipboardPaste => {
                let result = crate::clipboard::read(self.hwnd)
                    .and_then(|files| clipboard_operation(files, &self.ap_ref().path));
                match result {
                    Ok(spec) => {
                        let (sources, dest, mv) = match &spec {
                            OpSpec::Copy { sources, dest, .. } => (sources, dest, false),
                            OpSpec::Move { sources, dest, .. } => (sources, dest, true),
                            _ => unreachable!(),
                        };
                        let conflicts = sources.iter().any(|s| {
                            let target = dest.join(s.file_name().unwrap_or_default());
                            target != *s && target.exists()
                        });
                        if conflicts {
                            self.modal = Modal::Transfer { mv, sources: sources.clone(),
                                dest: dest.display().to_string(), overwrite: false, first: true };
                        } else {
                            self.enqueue(spec);
                        }
                    }
                    Err(err) => self.toast(err, true),
                }
            }
            Action::Delete | Action::DeletePermanent => {
                let sources = self.ap_ref().targets();
                if sources.is_empty() {
                    self.toast(tr!("Ничего не выбрано", "Nothing selected", "Нічого не вибрано"), true);
                    return;
                }
                // a server has no Recycle Bin
                let permanent = a == Action::DeletePermanent || !fsops::HAS_RECYCLE_BIN || sources.iter().any(|s| is_remote(s));
                self.modal = Modal::ConfirmDelete { sources, permanent };
            }
        }
    }

    pub(super) fn open_current(&mut self) {
        let Some(e) = self.ap_ref().current().cloned() else { return };
        if e.is_dir || (is_zip(&e.path) && !quokka_infra::archive::is_member(&e.path)) {
            let r = self.ap().navigate(e.path);
            self.report(r);
        } else if quokka_infra::archive::is_member(&e.path) {
            self.modal = load_viewer(e.path);
        } else if is_remote(&e.path) {
            let dir = remote::temp_copy_dir(&e.path);
            if let Err(err) = fs::create_dir_all(&dir) {
                self.toast(err.to_string(), true);
                return;
            }
            self.open_after.push(dir.join(&e.name));
            self.enqueue(OpSpec::Copy { sources: vec![e.path], dest: dir, overwrite: true });
        } else if let Err(err) = fsops::open_external(&e.path) {
            self.toast(trf!("Не удалось открыть «{}»: {}", "Failed to open “{}”: {}", "Не вдалося відкрити «{}»: {}", e.name, err), true);
        } else {
            let feedback = OpenFeedback { path: e.path, started: self.ctx.input(|i| i.time) };
            self.ctx.data_mut(|d| d.insert_temp(open_feedback_id(), feedback));
            self.ctx.request_repaint();
        }
    }

    pub(super) fn apply_input(&mut self, kind: &InputKind, text: &str) -> Result<(), String> {
        let name = text.trim();
        if name.is_empty() {
            return Err(tr!("Имя не может быть пустым", "Name cannot be empty", "Ім’я не може бути порожнім").into());
        }
        let dir = self.ap_ref().path.clone();
        let select;
        match kind {
            InputKind::Selection(select) => return self.ap().mark_mask(name, *select),
            InputKind::Zip(sources) => {
                let mut target = PathBuf::from(name);
                if target.is_relative() {
                    target = dir.join(target);
                }
                if target.extension().map_or(true, |e| !e.eq_ignore_ascii_case("zip")) {
                    let mut s = target.into_os_string();
                    s.push(".zip");
                    target = PathBuf::from(s);
                }
                if target.exists() {
                    return Err(trf!("«{}» уже существует", "“{}” already exists", "«{}» уже існує", target.display()));
                }
                if target.parent().is_some_and(|p| !p.is_dir()) {
                    return Err(tr!("Папка назначения не существует", "Destination folder does not exist", "Папка призначення не існує").into());
                }
                self.enqueue(OpSpec::Zip { sources: sources.clone(), dest: target });
                return Ok(());
            }
            InputKind::Rename(old) => {
                if name.contains(['/', '\\']) {
                    return Err(tr!("Имя не может содержать косую черту", "Name cannot contain a slash", "Ім’я не може містити скісну риску").into());
                }
                if is_remote(old) {
                    let new = quokka_domain::remote::parent(old).and_then(|d| quokka_domain::remote::join(&d, name)).unwrap_or_default();
                    // names on a server are case-sensitive
                    if xfer::exists(&new) {
                        return Err(trf!("«{name}» уже существует", "“{name}” already exists", "«{name}» уже існує"));
                    }
                    xfer::rename(old, &new).map_err(|e| e.to_string())?;
                    self.reload_all();
                    self.ap().select_name(name);
                    return Ok(());
                }
                let new = old.with_file_name(name);
                let old_name = old.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                if new.exists() && old_name != name.to_lowercase() {
                    return Err(trf!("«{name}» уже существует", "“{name}” already exists", "«{name}» уже існує"));
                }
                fs::rename(old, &new).map_err(|e| e.to_string())?;
                select = name.to_string();
            }
            InputKind::MkDir if is_remote(&dir) => {
                let mut p = dir.clone();
                for seg in name.split(['/', '\\']).filter(|s| !s.is_empty()) {
                    p = quokka_domain::remote::join(&p, seg).unwrap_or_default();
                }
                if xfer::exists(&p) {
                    return Err(trf!("«{name}» уже существует", "“{name}” already exists", "«{name}» уже існує"));
                }
                xfer::mkdir_all(&p).map_err(|e| e.to_string())?;
                select = name.split(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(name).to_string();
            }
            InputKind::MkDir => {
                let p = dir.join(name);
                if p.exists() {
                    return Err(trf!("«{name}» уже существует", "“{name}” already exists", "«{name}» уже існує"));
                }
                fs::create_dir_all(&p).map_err(|e| e.to_string())?;
                select = name.split(['/', '\\']).next().unwrap_or(name).to_string();
            }
            InputKind::NewFile => {
                if name.contains(['/', '\\']) {
                    return Err(tr!("Имя не может содержать косую черту", "Name cannot contain a slash", "Ім’я не може містити скісну риску").into());
                }
                if is_remote(&dir) {
                    let p = quokka_domain::remote::join(&dir, name).unwrap_or_default();
                    xfer::create_file(&p).map_err(|e| e.to_string())?;
                } else {
                    fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(dir.join(name))
                        .map_err(|e| e.to_string())?;
                }
                select = name.to_string();
            }
        }
        self.reload_all();
        self.ap().select_name(&select);
        Ok(())
    }
}
