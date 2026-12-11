//! The settings dialog and the sidebar place editor; saving, exporting and importing settings.

use quokka_domain::{tr, trf};
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsGroup {
    View,
    Appearance,
    Search,
    Sidebar,
    Keys,
}

impl SettingsGroup {
    pub(super) fn all() -> [(SettingsGroup, &'static str, Glyph); 5] {
        [
        (SettingsGroup::View, tr!("Вид и файлы", "View and files", "Вигляд і файли"), Glyph::Eye),
        (SettingsGroup::Appearance, tr!("Оформление", "Appearance", "Оформлення"), Glyph::Image),
        (SettingsGroup::Search, tr!("Поиск", "Search", "Пошук"), Glyph::Search),
        (SettingsGroup::Sidebar, tr!("Избранное и меню", "Favorites and menu", "Вибране й меню"), Glyph::Star),
        (SettingsGroup::Keys, tr!("Горячие клавиши", "Keyboard shortcuts", "Сполучення клавіш"), Glyph::Keyboard),
        ]
    }

    /// Whether the page should stay in the tree for a (lower-cased) settings search.
    pub(super) fn matches(self, q: &str) -> bool {
        if q.is_empty() {
            return true;
        }
        let words = match self {
            SettingsGroup::Keys => return hotkeys::matches(q),
            SettingsGroup::View => tr!("колонки столбцы состав порядок расположение язык интерфейса english русский вид и файлы скрытые файлы иконки значки связанных приложений окно две панели внешний редактор команда f4 f11 f12 трей область уведомлений значок закрытии скрывать сворачивать несколько окон экземпляров запуск сеанс сессия вкладки восстанавливать быстрое копирование ssd", "columns visibility order arrangement interface language english russian view and files hidden files icons associated applications window two panes dual external editor command f4 f11 f12 tray notification area icon close hide minimize multiple windows instances startup session tabs restore fast copy ssd", "стовпці склад порядок розташування мова інтерфейсу english українська русский вигляд і файли приховані файли піктограми значки пов’язаних програм вікно дві панелі зовнішній редактор команда f4 f11 f12 трей область сповіщень піктограма закриття приховувати згортати кілька вікон екземплярів запуск сеанс сесія вкладки відновлювати швидке копіювання ssd"),
            SettingsGroup::Appearance => tr!("оформление внешний вид шрифт скругление углов радиус тема светлая тёмная темная цвета пресет акцент палитра", "appearance look font typeface rounding corners radius theme light dark colours colors preset accent palette", "оформлення зовнішній вигляд шрифт заокруглення кутів радіус тема світла темна кольори пресет акцент палітра"),
            SettingsGroup::Search => tr!("поиск фильтр по имени регулярные выражения regex регистр букв ctrl+f alt+r alt+f7 индекс диски", "search filter by name regular expressions regex case sensitive letters ctrl+f alt+r alt+f7 index drives", "пошук фільтр за ім’ям регулярні вирази regex регістр літер ctrl+f alt+r alt+f7 індекс диски"),
            SettingsGroup::Sidebar => tr!("избранное и меню боковое меню подписи диски закладки порядок восстановить", "favorites and menu sidebar labels drives bookmarks order restore", "вибране й меню бічне меню підписи диски закладки порядок відновити"),
        };
        words.contains(q)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum IconTab {
    Builtin,
    Windows,
    File,
}

/// State of the "add / edit favourite" dialog.
pub(super) struct PlaceEditor {
    pub(super) index: Option<usize>,
    pub(super) name: String,
    pub(super) path: String,
    pub(super) glyph: Glyph,
    pub(super) icon: Option<String>,
    pub(super) color: Option<[u8; 3]>,
    pub(super) tab: IconTab,
    /// Resource file whose icons are listed in the grid (system dll or user's exe/dll).
    pub(super) lib: PathBuf,
    pub(super) lib_count: Option<usize>,
    pub(super) page: usize,
    pub(super) first: bool,
    pub(super) error: Option<String>,
    pub(super) from_settings: bool,
}

impl PlaceEditor {
    pub(super) fn new(index: Option<usize>, place: Place, from_settings: bool) -> Box<PlaceEditor> {
        let (tab, lib) = match place.icon.as_deref() {
            None => (IconTab::Builtin, iconsrc::system_lib("imageres.dll")),
            Some(iconsrc::SHELL) => (IconTab::Windows, iconsrc::system_lib("imageres.dll")),
            Some(spec) => {
                let (file, _) = iconsrc::split_spec(spec);
                let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default();
                if !sys.as_os_str().is_empty() && file.starts_with(&sys) {
                    (IconTab::Windows, file)
                } else if iconsrc::is_resource_file(&file) {
                    (IconTab::File, file)
                } else {
                    (IconTab::File, iconsrc::system_lib("imageres.dll"))
                }
            }
        };
        Box::new(PlaceEditor {
            index,
            name: place.name,
            path: place.path.display().to_string(),
            glyph: place.glyph,
            icon: place.icon,
            color: place.color,
            tab,
            lib,
            lib_count: None,
            page: 0,
            first: true,
            error: None,
            from_settings,
        })
    }
}

/// Colours offered for built-in favourite icons (`None` = theme default).
pub(super) fn icon_colors() -> [(Option<[u8; 3]>, &'static str); 12] {
    [
    (None, tr!("По умолчанию", "Default", "За замовчуванням")),
    (Some([22, 119, 255]), tr!("Синий", "Blue", "Синій")),
    (Some([38, 190, 160]), tr!("Бирюзовый", "Teal", "Бірюзовий")),
    (Some([52, 186, 120]), tr!("Зелёный", "Green", "Зелений")),
    (Some([247, 182, 58]), tr!("Жёлтый", "Yellow", "Жовтий")),
    (Some([255, 150, 70]), tr!("Оранжевый", "Orange", "Помаранчевий")),
    (Some([240, 90, 90]), tr!("Красный", "Red", "Червоний")),
    (Some([236, 72, 153]), tr!("Розовый", "Pink", "Рожевий")),
    (Some([139, 108, 240]), tr!("Фиолетовый", "Purple", "Фіолетовий")),
    (Some([146, 98, 57]), tr!("Коричневый", "Brown", "Коричневий")),
    (Some([100, 116, 139]), tr!("Серый", "Gray", "Сірий")),
    (Some([33, 39, 55]), tr!("Чёрный", "Black", "Чорний")),
]
}

/// Grid of built-in icons; returns true when one was clicked.
pub(super) fn icon_picker(ui: &mut Ui, current: &mut Glyph, tint: Option<Color32>, selected: bool) -> bool {
    let mut clicked = false;
    let per_row = 11;
    for row in Glyph::PICKABLE.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (g, _) in row {
                let (r, resp) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
                let on = selected && *current == *g;
                let p = ui.painter();
                if on {
                    p.rect(r, rad(8.0), CARD(), Stroke::new(1.5, BLUE()), eframe::egui::StrokeKind::Middle);
                } else if resp.hovered() {
                    p.rect_filled(r, rad(8.0), CARD());
                }
                icons::glyph(p, r.shrink(8.0), *g, tint.unwrap_or(if on { BLUE() } else { SLATE() }));
                if resp.clicked() {
                    *current = *g;
                    clicked = true;
                }
            }
        });
    }
    clicked
}

/// Paged grid with every icon of `ed.lib` (a dll / exe / ico).
pub(super) fn resource_grid(ui: &mut Ui, cache: &mut IconCache, ctx: &egui::Context, ed: &mut PlaceEditor) {
    const COLS: usize = 12;
    const ROWS: usize = 5;
    let per_page = COLS * ROWS;
    let total = *ed.lib_count.get_or_insert_with(|| iconsrc::count(&ed.lib));
    if total == 0 {
        ui.label(RichText::new(tr!("В этом файле нет значков", "This file has no icons", "У цьому файлі немає піктограм")).color(MUTED()));
        return;
    }
    let pages = (total + per_page - 1) / per_page;
    ed.page = ed.page.min(pages - 1);
    let start = ed.page * per_page;
    let chosen = ed.icon.as_deref().map(iconsrc::split_spec);
    let folder = PathBuf::new();
    for row in 0..ROWS {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for col in 0..COLS {
                let i = start + row * COLS + col;
                if i >= total {
                    return;
                }
                let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
                let on = chosen.as_ref().is_some_and(|(f, n)| *n == i as i32 && f == &ed.lib);
                let p = ui.painter();
                if on {
                    p.rect(r, rad(8.0), CARD(), Stroke::new(1.5, BLUE()), eframe::egui::StrokeKind::Middle);
                } else if resp.hovered() {
                    p.rect_filled(r, rad(8.0), CARD());
                }
                let spec = iconsrc::make_spec(&ed.lib, i as i32);
                if let Some(t) = icon_texture(cache, ctx, &spec, &folder, 32) {
                    p.image(t, r.shrink(6.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                if resp.on_hover_text(trf!("Значок №{i}", "Icon #{i}", "Піктограма №{i}")).clicked() {
                    ed.icon = Some(spec);
                }
            }
        });
    }
    if pages > 1 {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(ed.page > 0, egui::Button::new("◀")).clicked() {
                ed.page -= 1;
            }
            ui.label(RichText::new(trf!("Страница {} из {} · всего значков: {total}", "Page {} of {} · icons in total: {total}", "Сторінка {} з {} · усього піктограм: {total}", ed.page + 1, pages)).size(12.5).color(TEXT_SOFT()));
            if ui.add_enabled(ed.page + 1 < pages, egui::Button::new("▶")).clicked() {
                ed.page += 1;
            }
        });
    }
}

pub(super) const SETTINGS_NAV_W: f32 = 232.0;

/// Left-hand tree of settings pages (only the ones matching the search).
pub(super) fn settings_nav(ui: &mut Ui, group: &mut SettingsGroup, visible: &[SettingsGroup]) {
    for (g, name, glyph) in SettingsGroup::all() {
        if !visible.contains(&g) {
            continue;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        let on = *group == g;
        let p = ui.painter();
        if on {
            p.rect_filled(r, rad(5.0), NAV_SEL());
        } else if resp.hovered() {
            p.rect_filled(r, rad(5.0), TRACK());
        }
        icons::glyph(p, Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(16.0, 16.0)), glyph, if on { BLUE() } else { SLATE() });
        p.text(pos2(r.left() + 32.0, r.center().y), Align2::LEFT_CENTER, name, regular(13.5), TEXT());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        if resp.clicked() {
            *group = g;
        }
    }
}

/// The «Оформление» settings page: font, corner rounding and colour theme.
pub(super) fn appearance_page(ui: &mut Ui, look: &mut theme::Appearance) {
    jb_group(ui, tr!("Шрифт", "Font", "Шрифт"));
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Шрифт интерфейса:", "Interface font:", "Шрифт інтерфейсу:")).size(13.5).color(TEXT()));
        ui.add_space(8.0);
        egui::ComboBox::from_id_salt("settings-font")
            .selected_text(theme::font_name(&look.font))
            .width(200.0)
            .show_ui(ui, |ui| {
                for (key, name) in theme::available_fonts() {
                    if ui.selectable_label(look.font == key, name).clicked() {
                        look.font = key.to_string();
                    }
                }
            });
    });
    ui.spacing_mut().item_spacing.y = 2.0;
    jb_comment(ui, 0.0, tr!("Montserrat встроен в Another Commander; остальные шрифты берутся из Windows и показываются, только если установлены.", "Montserrat is built into Another Commander; the other fonts come from Windows and are listed only when installed.", "Montserrat вбудовано в Another Commander; решта шрифтів беруться з Windows і показуються, лише якщо встановлені."));
    ui.spacing_mut().item_spacing.y = 6.0;

    jb_group(ui, tr!("Скругление углов", "Corner rounding", "Заокруглення кутів"));
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Скругление:", "Rounding:", "Заокруглення:")).size(13.5).color(TEXT()));
        ui.add_space(8.0);
        ui.add(egui::Slider::new(&mut look.rounding, 0..=100).suffix(" %").step_by(5.0));
        if jb_btn(ui, tr!("Сбросить", "Reset", "Скинути"), false).clicked() {
            look.rounding = 100;
        }
    });
    ui.spacing_mut().item_spacing.y = 2.0;
    jb_comment(ui, 0.0, tr!("100 % — как задумано, 0 % — прямые углы у кнопок, полей, окон и списков.", "100 % — as designed, 0 % — square corners on buttons, fields, windows and lists.", "100 % — як задумано, 0 % — прямі кути в кнопок, полів, вікон і списків."));
    ui.spacing_mut().item_spacing.y = 6.0;

    jb_group(ui, tr!("Тема", "Theme", "Тема"));
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr!("Тема оформления:", "Colour theme:", "Тема оформлення:")).size(13.5).color(TEXT()));
        ui.add_space(8.0);
        let dark = look.theme == theme::ThemeMode::Dark;
        egui::ComboBox::from_id_salt("settings-theme")
            .selected_text(theme_name(dark, look.preset()))
            .width(240.0)
            .height(560.0)
            .show_ui(ui, |ui| {
                for (dark, title) in [(false, tr!("Светлые", "Light", "Світлі")), (true, tr!("Тёмные", "Dark", "Темні"))] {
                    ui.add_space(4.0);
                    ui.label(RichText::new(title).font(semibold(12.0)).color(MUTED()));
                    for preset in theme::ColorPreset::ALL {
                        let on = (look.theme == theme::ThemeMode::Dark) == dark && look.preset() == preset;
                        if theme_item(ui, dark, preset, on).clicked() {
                            if dark {
                                look.theme = theme::ThemeMode::Dark;
                                look.dark_preset = preset;
                            } else {
                                look.theme = theme::ThemeMode::Light;
                                look.light_preset = preset;
                            }
                        }
                    }
                }
            });
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
        theme_swatch(ui.painter(), r, dark, look.preset());
    });
    ui.spacing_mut().item_spacing.y = 2.0;
    jb_comment(ui, 0.0, tr!("Светлый или тёмный вариант с акцентным цветом и оттенком фона. Применяется сразу ко всем окнам Another Commander.", "A light or dark variant with its accent colour and background tint. Applied immediately to all Another Commander windows.", "Світлий або темний варіант з акцентним кольором і відтінком тла. Застосовується одразу до всіх вікон Another Commander."));
    ui.spacing_mut().item_spacing.y = 6.0;
}

/// «Светлая · Океан» — name of a theme in the theme list.
pub(super) fn theme_name(dark: bool, preset: theme::ColorPreset) -> String {
    let mode = if dark { tr!("Тёмная", "Dark", "Темна") } else { tr!("Светлая", "Light", "Світла") };
    format!("{mode} · {}", preset.name())
}

/// Small preview of a theme: its background with the accent dot.
pub(super) fn theme_swatch(p: &egui::Painter, r: Rect, dark: bool, preset: theme::ColorPreset) {
    let accent = preset.accent(dark);
    let base = preset.background(dark);
    p.rect(r, rad(5.0), base, Stroke::new(1.0, mix(base, accent, 0.45)), egui::StrokeKind::Inside);
    p.circle_filled(r.center(), r.width() * 0.25, accent);
}

/// One row of the theme list: swatch and name, highlighted when chosen.
pub(super) fn theme_item(ui: &mut Ui, dark: bool, preset: theme::ColorPreset, on: bool) -> Response {
    let name = theme_name(dark, preset);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(220.0), 28.0), Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(r, rad(6.0), SEL_ACTIVE());
    } else if resp.hovered() {
        p.rect_filled(r, rad(6.0), HOVER());
    }
    theme_swatch(p, Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(18.0, 18.0)), dark, preset);
    p.text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, &name, regular(13.5), TEXT());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, on, &name));
    resp
}

/// Titled separator: «Заголовок ─────────».
pub(super) fn jb_group(ui: &mut Ui, title: &str) {
    ui.add_space(20.0);
    let g = ui.painter().layout_no_wrap(title.to_string(), semibold(13.0), TEXT());
    let size = g.size();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y + 4.0), Sense::hover());
    let y = r.center().y;
    ui.painter().galley(pos2(r.left(), y - size.y / 2.0), g, TEXT());
    if r.left() + size.x + 10.0 < r.right() {
        ui.painter().hline((r.left() + size.x + 10.0)..=r.right(), y, Stroke::new(1.0, BORDER()));
    }
    ui.add_space(8.0);
}

/// Grey explanatory text under a control, indented like JetBrains comments.
pub(super) fn jb_comment(ui: &mut Ui, indent: f32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.add_space(indent);
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(MUTED())).wrap());
    });
}

/// Checkbox with a comment under it; highlighted when it matches the settings search.
pub(super) fn jb_option(ui: &mut Ui, value: &mut bool, label: &str, hint: &str, query: &str) -> bool {
    let hit = !query.is_empty() && (label.to_lowercase().contains(query) || hint.to_lowercase().contains(query));
    let bg = ui.painter().add(egui::Shape::Noop);
    let resp = ui.checkbox(value, RichText::new(label).size(13.5).color(TEXT()));
    if hit {
        ui.painter().set(bg, egui::Shape::rect_filled(resp.rect.expand2(vec2(4.0, 1.0)), rad(4.0), SEARCH_HIT()));
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    jb_comment(ui, 26.0, hint);
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.add_space(10.0);
    resp.changed()
}

impl QuokkaApp {
    pub(super) fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.toast(trf!("Не удалось сохранить настройки: {e}", "Failed to save settings: {e}", "Не вдалося зберегти налаштування: {e}"), true);
        }
    }

    /// «Экспорт…» in the settings: write every setting to a file of the user's choice.
    pub(super) fn export_settings(&mut self) {
        let Some(path) = quokka_infra::pick::settings_save(self.hwnd) else { return };
        match self.settings.export(&path) {
            Ok(()) => self.toast(trf!("Настройки сохранены в {}", "Settings saved to {}", "Налаштування збережено в {}", path.display()), false),
            Err(e) => self.toast(trf!("Не удалось экспортировать настройки: {e}", "Failed to export settings: {e}", "Не вдалося експортувати налаштування: {e}"), true),
        }
    }

    /// «Импорт…» in the settings: take the settings from a file exported on another
    /// computer. The open tabs and the update check state of this computer stay;
    /// the caller applies the theme, hotkeys and language and saves.
    pub(super) fn import_settings(&mut self) {
        let Some(path) = quokka_infra::pick::settings_open(self.hwnd) else { return };
        match Settings::import(&path) {
            Ok(mut s) => {
                s.session = std::mem::take(&mut self.settings.session);
                s.update_checked_at = self.settings.update_checked_at;
                let n = s.connections.len();
                self.settings = s;
                let msg = if n > 0 {
                    trf!(
                        "Настройки загружены. Подключений к серверам: {n} — пароли не переносятся, введите их при первом подключении",
                        "Settings loaded. Server connections: {n} — passwords are not transferred, enter them on the first connection", "Налаштування завантажено. Підключень до серверів: {n} — паролі не переносяться, введіть їх під час першого підключення"
                    )
                } else {
                    tr!("Настройки загружены", "Settings loaded", "Налаштування завантажено").to_string()
                };
                self.toast(msg, false);
            }
            Err(e) => self.toast(trf!("Не удалось загрузить настройки: {e}", "Failed to load settings: {e}", "Не вдалося завантажити налаштування: {e}"), true),
        }
    }

    /// Push hidden-files and search options from the settings into every tab.
    pub(super) fn sync_settings(&mut self) {
        quokka_infra::index::set_enabled(self.settings.search_index);
        quokka_infra::fsops::set_fast_copy(self.settings.fast_copy);
        let (h, re, cs) = (self.settings.show_hidden, self.settings.regex, self.settings.case_sensitive);
        for p in self.sides.iter_mut().flat_map(|s| s.tabs.iter_mut()) {
            if p.show_hidden != h {
                p.show_hidden = h;
                p.reload();
            }
            if p.filter_regex != re || p.filter_case != cs {
                p.filter_regex = re;
                p.filter_case = cs;
                p.apply_filter_sort();
            }
        }
    }

    pub(super) fn place_op(&mut self, op: PlaceOp, from_settings: bool) {
        let n = self.settings.places.len();
        match op {
            PlaceOp::Edit(i) => {
                let Some(pl) = self.settings.places.get(i).cloned() else { return };
                self.modal = Modal::PlaceEdit(PlaceEditor::new(Some(i), pl, from_settings));
            }
            PlaceOp::Add => {
                let p = self.ap_ref();
                let pl = if p.is_pc() {
                    Place::new(tr!("Этот компьютер", "This PC", "Цей ПК"), PathBuf::new(), Glyph::Desktop)
                } else {
                    Place::new(p.title(), p.path.clone(), Glyph::Folder)
                };
                self.modal = Modal::PlaceEdit(PlaceEditor::new(None, pl, from_settings));
            }
            PlaceOp::AddPath(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| crate::panel::root_label(&path));
                let glyph = if path.parent().is_none() { Glyph::Drive } else { Glyph::Folder };
                self.modal = Modal::PlaceEdit(PlaceEditor::new(None, Place::new(name, path, glyph), from_settings));
            }
            PlaceOp::Move(from, to) if from < n => {
                let item = self.settings.places.remove(from);
                let to = if to > from { to - 1 } else { to }.min(self.settings.places.len());
                self.settings.places.insert(to, item);
                self.save_settings();
            }
            PlaceOp::Up(i) if i > 0 && i < n => {
                self.settings.places.swap(i, i - 1);
                self.save_settings();
            }
            PlaceOp::Down(i) if i + 1 < n => {
                self.settings.places.swap(i, i + 1);
                self.save_settings();
            }
            PlaceOp::Remove(i) if i < n => {
                self.settings.places.remove(i);
                self.save_settings();
            }
            _ => {}
        }
    }

    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context, esc: bool, group: &mut SettingsGroup, filter: &mut String) -> bool {
        let mut close = esc;
        let hk_id = Id::unique("hotkeys-edit");
        let mut hk: hotkeys::EditState = ctx.data(|d| d.get_temp(hk_id)).unwrap_or_default();
        if hk.capturing() {
            // the recorded keys must not reach text fields or close the dialog
            close = false;
            let combo = ctx.input_mut(|i| {
                let c = hotkeys::captured(&i.events);
                i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Cut | egui::Event::Copy | egui::Event::Paste(_)));
                c
            });
            if let Some(c) = combo {
                let mut map = hotkeys::Keymap::with_overrides(&self.settings.hotkeys);
                hk.on_capture(c, &mut map);
                self.settings.hotkeys = map.overrides();
            }
        }
        let before = self.settings.clone();
        let mut op = None;
        let mut reset = false;
        let mut edit_columns = None;
        let mut check_now = false;
        // Some(true) — import from a file, Some(false) — export to one
        let mut transfer: Option<bool> = None;
        let looks: Vec<Look> = self.settings.places.clone().iter().map(|pl| place_look(&mut self.icon_cache, ctx, pl)).collect();
        let screen = ctx.content_rect();
        let width = 920.0_f32.min(screen.width() - 60.0);
        let body_h = (screen.height() - 160.0).clamp(340.0, 600.0);
        let q = filter.trim().to_lowercase();
        let visible: Vec<SettingsGroup> = SettingsGroup::all().iter().map(|t| t.0).filter(|g| g.matches(&q)).collect();
        if !visible.is_empty() && !visible.contains(group) {
            *group = visible[0];
        }
        let sel_id = Id::unique("settings-place-sel");
        let mut place_sel: usize = ctx.data(|d| d.get_temp(sel_id)).unwrap_or(0);
        flat_dialog(ctx, "settings", width, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let (body, _) = ui.allocate_exact_size(vec2(width, body_h), Sense::hover());
            let side = Rect::from_min_size(body.min, vec2(SETTINGS_NAV_W, body_h));
            let content = Rect::from_min_max(pos2(side.right() + 1.0, body.top()), body.max);
            ui.painter().rect_filled(side, CornerRadius { nw: rad_u8(FLAT_R as u8), ..Default::default() }, NAV_BG());
            ui.painter().vline(side.right(), side.y_range(), Stroke::new(1.0, BORDER()));

            // tree with its search box
            place(ui, egui::UiBuilder::new().max_rect(side.shrink2(vec2(14.0, 18.0))), |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                let has_text = !filter.is_empty();
                let mut clear = false;
                jb_field(ui, Id::unique("settings-filter"), filter, tr!("Поиск настроек", "Search settings", "Пошук налаштувань"), Glyph::Search, regular(13.5), &[], |ui| {
                    clear = has_text && jb_tool(ui, Glyph::Close, true, tr!("Очистить", "Clear", "Очистити")).clicked();
                });
                if clear {
                    filter.clear();
                }
                ui.add_space(14.0);
                settings_nav(ui, group, &visible);
                if visible.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new(tr!("Ничего не найдено", "Nothing found", "Нічого не знайдено")).size(13.0).color(MUTED()));
                }
            });

            // page
            place(ui, egui::UiBuilder::new().max_rect(content.shrink2(vec2(32.0, 20.0))), |ui| {
                let name = SettingsGroup::all().iter().find(|t| t.0 == *group).map_or("", |t| t.1);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new(tr!("Настройки", "Settings", "Налаштування")).size(13.5).color(MUTED()));
                    ui.label(RichText::new("›").size(14.0).color(MUTED()));
                    ui.label(RichText::new(name).font(semibold(14.0)).color(TEXT()));
                });
                ui.add_space(8.0);
                if visible.is_empty() {
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(("settings-content", *group as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width() - 8.0);
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        let st = &mut self.settings;
                        match group {
                            SettingsGroup::View => {
                                jb_group(ui, tr!("Язык интерфейса", "Interface language", "Мова інтерфейсу"));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(tr!("Язык:", "Language:", "Мова:")).size(13.5).color(TEXT()));
                                    ui.add_space(8.0);
                                    egui::ComboBox::from_id_salt("settings-language")
                                        .selected_text(st.language.native_name())
                                        .width(160.0)
                                        .show_ui(ui, |ui| {
                                            for lang in Lang::ALL {
                                                ui.selectable_value(&mut st.language, lang, lang.native_name());
                                            }
                                        });
                                });
                                ui.spacing_mut().item_spacing.y = 2.0;
                                jb_comment(ui, 0.0, tr!("Украинский, английский или русский. Применяется сразу.", "Ukrainian, English or Russian. Applied immediately.", "Українська, англійська або російська. Застосовується одразу."));
                                ui.spacing_mut().item_spacing.y = 6.0;
                                jb_group(ui, tr!("Файлы", "Files", "Файли"));
                                jb_option(ui, &mut st.show_hidden, tr!("Показывать скрытые файлы", "Show hidden files", "Показувати приховані файли"), tr!("Файлы и папки с атрибутом «скрытый» или начинающиеся с точки. Клавиша F11.", "Files and folders with the “hidden” attribute or starting with a dot. Key F11.", "Файли й папки з атрибутом «прихований» або ті, що починаються з крапки. Клавіша F11."), &q);
                                if cfg!(windows) {
                                    jb_option(
                                        ui,
                                        &mut st.fast_copy,
                                        tr!("Быстрое копирование", "Fast copy", "Швидке копіювання"),
                                        tr!(
                                            "Между локальными SSD копируются сразу несколько файлов. Особенно заметно на папках с множеством мелких файлов. На обычных жёстких дисках, флешках и в сети файлы копируются по одному.",
                                            "Between local SSDs several files are copied at once. Most noticeable on folders with many small files. On hard disks, USB sticks and network locations files are copied one by one.", "Між локальними SSD копіюється одразу кілька файлів. Особливо помітно на папках з безліччю дрібних файлів. На звичайних жорстких дисках, флешках і в мережі файли копіюються по одному."
                                        ),
                                        &q,
                                    );
                                    jb_option(ui, &mut st.associated_icons, tr!("Иконки связанных приложений", "Associated application icons", "Піктограми пов’язаних програм"), tr!("Значки Windows для файлов в панелях и результатах поиска. Если значок недоступен, используется встроенный.", "Windows icons for files in panes and search results. If an icon is unavailable, the built-in one is used.", "Піктограми Windows для файлів у панелях і результатах пошуку. Якщо піктограма недоступна, використовується вбудована."), &q);
                                }
                                jb_group(ui, tr!("Колонки файловых панелей", "File pane columns", "Стовпці файлових панелей"));
                                ui.horizontal(|ui| {
                                    if jb_btn(ui, tr!("Колонки левой панели…", "Left pane columns…", "Стовпці лівої панелі…"), false).clicked() { edit_columns = Some(0); }
                                    if jb_btn(ui, tr!("Колонки правой панели…", "Right pane columns…", "Стовпці правої панелі…"), false).clicked() { edit_columns = Some(1); }
                                });
                                jb_comment(ui, 0.0, tr!("В отдельном окне: перетащите колонки для изменения порядка, флажки управляют видимостью.", "In a separate dialog: drag columns to reorder, use checkboxes to show or hide them.", "В окремому вікні: перетягніть стовпці, щоб змінити порядок, прапорці керують видимістю."));
                                jb_group(ui, tr!("Окно", "Window", "Вікно"));
                                jb_option(ui, &mut st.dual, tr!("Две панели", "Two panes", "Дві панелі"), tr!("Показывать две файловые панели рядом. Клавиша F12.", "Show two file panes side by side. Key F12.", "Показувати дві файлові панелі поруч. Клавіша F12."), &q);
                                jb_option(ui, &mut st.restore_session, tr!("Открывать папки прошлого сеанса", "Reopen folders from the last session", "Відкривати папки минулого сеансу"), tr!("При запуске вернуть вкладки обеих панелей и активную панель, как было при выходе.", "On startup, restore the tabs of both panes and the active pane as they were on exit.", "Під час запуску повернути вкладки обох панелей і активну панель, як було під час виходу."), &q);
                                jb_option(ui, &mut st.multi_instance, tr!("Разрешить несколько окон Another Commander", "Allow multiple Another Commander windows", "Дозволити кілька вікон Another Commander"), tr!("Если выключено, повторный запуск не открывает второе окно, а показывает уже запущенное (папка из командной строки откроется в нём новой вкладкой).", "When off, launching again does not open a second window but shows the running one (a folder from the command line opens there in a new tab).", "Якщо вимкнено, повторний запуск не відкриває друге вікно, а показує вже запущене (папка з командного рядка відкриється в ньому новою вкладкою)."), &q);
                                if cfg!(windows) {
                                    jb_group(ui, tr!("Область уведомлений (трей)", "Notification area (tray)", "Область сповіщень (трей)"));
                                    jb_option(ui, &mut st.tray_icon, tr!("Значок в трее", "Tray icon", "Піктограма в треї"), tr!("Щелчок по значку показывает окно, правый щелчок — меню с выходом.", "Clicking the icon shows the window, right-clicking opens a menu with Exit.", "Клацання по піктограмі показує вікно, клацання правою кнопкою — меню з виходом."), &q);
                                    jb_option(ui, &mut st.close_to_tray, tr!("Скрывать в трей при закрытии", "Hide to tray on close", "Приховувати в трей під час закриття"), tr!("Крестик окна прячет Another Commander в трей, а не завершает работу; фоновые операции продолжаются. Выход — F10 или «Выход» в меню значка. Значок в трее при этом показывается всегда.", "The window’s close button hides Another Commander to the tray instead of quitting; background operations continue. Exit — F10 or “Exit” in the icon menu. The tray icon is always shown in this case.", "Хрестик вікна ховає Another Commander у трей, а не завершує роботу; фонові операції тривають. Вихід — F10 або «Вихід» у меню піктограми. Піктограма в треї в цьому разі показується завжди."), &q);
                                }
                                jb_group(ui, tr!("Обновления", "Updates", "Оновлення"));
                                jb_option(ui, &mut st.check_updates, tr!("Проверять обновления при запуске", "Check for updates at startup", "Перевіряти оновлення під час запуску"), tr!("Раз в сутки Another Commander спрашивает GitHub о новой версии и предлагает обновиться. Ничего не скачивается без вашего согласия.", "Once a day Another Commander asks GitHub for a new version and offers to update. Nothing is downloaded without your consent.", "Раз на добу Another Commander запитує GitHub про нову версію й пропонує оновитися. Нічого не завантажується без вашої згоди."), &q);
                                if jb_btn(ui, tr!("Проверить сейчас", "Check now", "Перевірити зараз"), false).clicked() {
                                    check_now = true;
                                }
                                ui.add_space(10.0);
                                jb_group(ui, tr!("Внешний редактор", "External editor", "Зовнішній редактор"));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(tr!("Команда (F4):", "Command (F4):", "Команда (F4):")).size(13.5).color(TEXT()));
                                    jb_field(ui, Id::unique("settings-editor"), &mut st.editor, &fsops::default_editor_hint(), Glyph::Code, mono(13.0), &[], |_| {});
                                });
                                jb_comment(
                                    ui,
                                    0.0,
                                    tr!("Программа или команда; %f заменяется путём к файлу, иначе путь добавляется в конец. Пусто — редактор по умолчанию. Встроенный редактор — Shift+F4.", "Program or command; %f is replaced with the file path, otherwise the path is appended. Empty — default editor. Built-in editor — Shift+F4.", "Програма або команда; %f замінюється шляхом до файлу, інакше шлях додається в кінець. Порожньо — редактор за замовчуванням. Вбудований редактор — Shift+F4."),
                                );
                            }
                            SettingsGroup::Appearance => appearance_page(ui, &mut st.appearance),
                            SettingsGroup::Search => {
                                jb_group(ui, tr!("Фильтр по имени (Ctrl+F)", "Filter by name (Ctrl+F)", "Фільтр за ім’ям (Ctrl+F)"));
                                jb_option(
                                    ui,
                                    &mut st.regex,
                                    tr!("Регулярные выражения", "Regular expressions", "Регулярні вирази"),
                                    tr!("Например: ^IMG_\\d+\\.jpe?g$ или (отчёт|report).*\\.pdf. Переключатель: Alt+R или «.*» в окне поиска.", "For example: ^IMG_\\d+\\.jpe?g$ or (report|отчёт).*\\.pdf. Toggle: Alt+R or “.*” in the search dialog.", "Наприклад: ^IMG_\\d+\\.jpe?g$ або (звіт|report).*\\.pdf. Перемикач: Alt+R або «.*» у вікні пошуку."),
                                    &q,
                                );
                                jb_option(ui, &mut st.case_sensitive, tr!("Учитывать регистр букв", "Match letter case", "Враховувати регістр літер"), tr!("«Отчёт» и «отчёт» будут считаться разными. Кнопка «Aa» в окне поиска.", "“Report” and “report” will be treated as different. The “Aa” button in the search dialog.", "«Звіт» і «звіт» вважатимуться різними. Кнопка «Aa» у вікні пошуку."), &q);
                                if cfg!(windows) {
                                    jb_group(ui, tr!("Поиск файлов (Alt+F7)", "Find files (Alt+F7)", "Пошук файлів (Alt+F7)"));
                                    jb_option(
                                        ui,
                                        &mut st.search_index,
                                        tr!("Индекс имён на локальных дисках", "Name index of local drives", "Індекс імен на локальних дисках"),
                                        tr!(
                                            "Поиск по имени, размеру и дате по всему диску отвечает сразу, без обхода папок. Индекс строится в фоне и обновляется при изменениях на диске. Поиск текста внутри файлов и в архивах по-прежнему читает диск.",
                                            "Searching a whole drive by name, size and date answers at once, without walking the folders. The index is built in the background and follows changes on the disk. Searching text inside files and in archives still reads the disk.", "Пошук за ім’ям, розміром і датою по всьому диску відповідає одразу, без обходу папок. Індекс будується у фоні й оновлюється, коли на диску щось змінюється. Пошук тексту всередині файлів і в архівах, як і раніше, читає диск."
                                        ),
                                        &q,
                                    );
                                    let ix = quokka_infra::index::status();
                                    if ix.enabled {
                                        let text = if ix.drives == 0 {
                                            tr!("Индекс: подготовка…", "Index: starting…", "Індекс: підготовка…").to_string()
                                        } else if ix.scanning > 0 && ix.items == 0 {
                                            trf!("Индекс: строится, дисков: {}", "Index: building, drives: {}", "Індекс: будується, дисків: {}", ix.drives)
                                        } else if ix.scanning > 0 {
                                            trf!("Индекс: {} элементов · обновляется", "Index: {} items · updating", "Індекс: елементів — {} · оновлюється", ix.items)
                                        } else {
                                            trf!("Индекс: {} элементов, дисков: {}", "Index: {} items, drives: {}", "Індекс: елементів — {}, дисків: {}", ix.items, ix.drives)
                                        };
                                        jb_comment(ui, 0.0, &text);
                                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                                    }
                                }
                            }
                            SettingsGroup::Keys => {
                                hotkeys::page(ui, &mut st.hotkeys, &mut hk, &q);
                            }
                            SettingsGroup::Sidebar => {
                                jb_group(ui, tr!("Боковое меню", "Sidebar", "Бічне меню"));
                                jb_option(ui, &mut st.sidebar_labels, tr!("Показывать подписи", "Show labels", "Показувати підписи"), tr!("Широкое меню с названиями вместо одних значков.", "Wide menu with names instead of icons only.", "Широке меню з назвами замість самих піктограм."), &q);
                                jb_option(ui, &mut st.show_drives, tr!("Показывать диски", "Show drives", "Показувати диски"), tr!("Список дисков под закладками.", "List of drives below the bookmarks.", "Список дисків під закладками."), &q);
                                jb_group(ui, tr!("Избранное", "Favorites", "Вибране"));
                                let n = st.places.len();
                                place_sel = place_sel.min(n.saturating_sub(1));
                                egui::Frame::NONE.stroke(Stroke::new(1.0, FIELD_BORDER())).corner_radius(rad(5.0)).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        ui.add_space(4.0);
                                        ui.set_height(32.0);
                                        if jb_tool(ui, Glyph::Plus, true, tr!("Добавить текущую папку", "Add current folder", "Додати поточну папку")).clicked() {
                                            op = Some(PlaceOp::Add);
                                        }
                                        if jb_tool(ui, Glyph::Minus, n > 0, tr!("Убрать", "Remove", "Прибрати")).clicked() {
                                            op = Some(PlaceOp::Remove(place_sel));
                                        }
                                        if jb_tool(ui, Glyph::Pencil, n > 0, tr!("Изменить", "Edit", "Змінити")).clicked() {
                                            op = Some(PlaceOp::Edit(place_sel));
                                        }
                                        if jb_tool(ui, Glyph::ArrowUp, place_sel > 0, tr!("Выше", "Up", "Вище")).clicked() {
                                            op = Some(PlaceOp::Up(place_sel));
                                            place_sel -= 1;
                                        }
                                        if jb_tool(ui, Glyph::ArrowDown, place_sel + 1 < n, tr!("Ниже", "Down", "Нижче")).clicked() {
                                            op = Some(PlaceOp::Down(place_sel));
                                            place_sel += 1;
                                        }
                                    });
                                    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                                    ui.painter().rect_filled(line, 0.0, BORDER());
                                    for (i, pl) in st.places.iter().enumerate() {
                                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                                        let p = ui.painter();
                                        if i == place_sel {
                                            p.rect_filled(r.shrink(2.0), rad(4.0), NAV_SEL());
                                        } else if resp.hovered() {
                                            p.rect_filled(r.shrink(2.0), rad(4.0), HOVER());
                                        }
                                        draw_look(p, Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(18.0, 18.0)), looks[i], SLATE());
                                        let pc = p.with_clip_rect(r.shrink2(vec2(8.0, 0.0)));
                                        let end = pc.text(pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, &pl.name, regular(13.5), TEXT()).right();
                                        let path = if pl.path.as_os_str().is_empty() { tr!("Этот компьютер", "This PC", "Цей ПК").to_string() } else { pl.path.display().to_string() };
                                        pc.text(pos2(end + 12.0, r.center().y), Align2::LEFT_CENTER, &path, regular(12.5), MUTED());
                                        let resp = resp.on_hover_text(&path);
                                        if resp.clicked() {
                                            place_sel = i;
                                        }
                                        if resp.double_clicked() {
                                            op = Some(PlaceOp::Edit(i));
                                        }
                                    }
                                    ui.add_space(2.0);
                                });
                                jb_comment(ui, 0.0, tr!("Порядок можно менять и перетаскиванием прямо в боковом меню. Двойной щелчок — изменить.", "The order can also be changed by dragging right in the sidebar. Double-click — edit.", "Порядок можна змінювати й перетягуванням просто в бічному меню. Подвійне клацання — змінити."));
                                ui.add_space(4.0);
                                if ui.link(RichText::new(tr!("Восстановить избранное по умолчанию", "Restore default favorites", "Відновити вибране за замовчуванням")).size(13.0).color(BLUE())).clicked() {
                                    reset = true;
                                }
                            }
                        }
                    });
            });

            // footer
            let (foot, _) = ui.allocate_exact_size(vec2(width, 62.0), Sense::hover());
            ui.painter().hline(foot.x_range(), foot.top(), Stroke::new(1.0, BORDER()));
            place(ui, egui::UiBuilder::new().max_rect(foot.shrink2(vec2(28.0, 0.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
                icons::glyph(ui.painter(), Rect::from_center_size(pos2(ui.cursor().left() + 9.0, foot.center().y), vec2(16.0, 16.0)), Glyph::Question, MUTED());
                ui.add_space(26.0);
                ui.label(RichText::new(tr!("Изменения применяются и сохраняются сразу", "Changes are applied and saved immediately", "Зміни застосовуються й зберігаються одразу")).size(12.5).color(MUTED()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // one even gap between all footer buttons
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if jb_btn(ui, tr!("Готово", "Done", "Готово"), true).clicked() {
                        close = true;
                    }
                    if jb_btn(ui, tr!("Экспорт…", "Export…", "Експорт…"), false)
                        .on_hover_text(tr!("Сохранить все настройки в файл, чтобы перенести их на другой компьютер", "Save all settings to a file to move them to another computer", "Зберегти всі налаштування у файл, щоб перенести їх на інший комп’ютер"))
                        .clicked()
                    {
                        transfer = Some(false);
                    }
                    if jb_btn(ui, tr!("Импорт…", "Import…", "Імпорт…"), false)
                        .on_hover_text(tr!("Загрузить настройки из файла, сохранённого на другом компьютере", "Load settings from a file saved on another computer", "Завантажити налаштування з файлу, збереженого на іншому комп’ютері"))
                        .clicked()
                    {
                        transfer = Some(true);
                    }
                });
            });
        });
        ctx.data_mut(|d| d.insert_temp(sel_id, place_sel));
        if close || *group != SettingsGroup::Keys {
            hk = hotkeys::EditState::default();
        }
        ctx.data_mut(|d| d.insert_temp(hk_id, hk));
        match transfer {
            Some(true) => self.import_settings(),
            Some(false) => self.export_settings(),
            None => {}
        }
        if self.settings.hotkeys != before.hotkeys {
            hotkeys::install(hotkeys::Keymap::with_overrides(&self.settings.hotkeys));
        }
        if reset {
            self.settings.places = config::default_places();
        }
        if self.settings.appearance.font != before.appearance.font {
            theme::apply(ctx, &self.settings.appearance);
        } else if self.settings.appearance != before.appearance {
            // fonts are reloaded only when the font itself changes
            theme::apply_style(ctx, &self.settings.appearance);
        }
        if self.settings.language != before.language {
            quokka_domain::lang::set(self.settings.language);
            config::relabel_standard_places(&mut self.settings.places);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(crate::title().into()));
            // file type names are made while listing a folder
            self.reload_all();
        }
        if self.settings != before {
            self.sync_settings();
            self.save_settings();
        }
        if let Some(pane) = edit_columns {
            self.modal = Modal::Columns(columns::ColumnsDialog::new(pane, self.settings.columns[pane].clone(), true));
            return false;
        }
        if check_now {
            self.check_updates_now();
            return false;
        }
        if let Some(op) = op {
            // edit/add open their own dialog and come back here afterwards
            self.place_op(op, true);
            if let Modal::PlaceEdit(_) = self.modal {
                return false;
            }
        }
        !close
    }
}
