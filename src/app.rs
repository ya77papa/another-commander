//! Main window: menu bar, icon sidebar, two tabbed panes, F1–F12 key bar, dialogs.

use quokka_domain::{tr, trf};
use crate::config::{self, Place, Settings};
use quokka_domain::lang::Lang;
use crate::fsops;
use crate::queue::{OpKind, OpSpec, Queue, State, Task};
use crate::icons::{self, Glyph};
use crate::iconsrc;
use crate::logo;
use crate::panel::{parent_of, root_label, Panel, SortKey};
use quokka_core::ports::Services;
use quokka_core::Waker;
use quokka_infra::fsops::StdFileOps;
use quokka_infra::xfer;
use quokka_domain::remote::{is_device, is_remote};
use crate::theme::{self, *};
use crate::util::*;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Id, Key, Layout, Margin, Modifiers, Rect, Response, RichText, CornerRadius,
    Sense, Stroke, Ui,
};
use std::fs;
use std::io::Read;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use quokka_infra::drives::{DriveInfo, DriveKind};
use std::sync::{Arc, Mutex};

mod drag;
mod find;
mod menubar;
mod rename;
mod preview;
mod columns;
mod remote;
mod updates;
mod convert;
mod hotkeys;
mod quickview;
mod actions;
mod dialogs;
mod pane;
mod paste;
mod queue_ui;
mod settings;
mod sidebar;
mod table;
mod toast;
mod widgets;
use dialogs::*;
use pane::*;
use paste::*;
use queue_ui::*;
use settings::*;
use sidebar::*;
use table::*;
use toast::*;
use widgets::*;

const ROW_H: f32 = 28.0;
const TABS_H: f32 = 34.0;
const TOOL_H: f32 = 54.0;
const HEAD_H: f32 = 30.0;
const FOOT_H: f32 = 40.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Help,
    About,
    Rename,
    View,
    Edit,
    EditBuiltin,
    Copy,
    Move,
    ClipboardCopy,
    ClipboardCut,
    ClipboardPaste,
    MkDir,
    Delete,
    DeletePermanent,
    Zip,
    Unzip,
    ToggleQueue,
    AddFavorite,
    NewFile,
    CreateWindows,
    Quit,
    ToggleHidden,
    ToggleDual,
    /// The other pane shows the file under the cursor (Ctrl+Q).
    QuickView,
    Settings,
    ConfigureColumns(usize),
    Refresh,
    Open,
    SwitchPanel,
    FocusSearch,
    ClearSearch,
    GoTo(PathBuf),
    Back,
    Forward,
    GoUp,
    Cursor(isize),
    CursorFirst,
    CursorLast,
    Mark,
    MarkMove,
    MarkAll,
    SelectMask,
    UnselectMask,
    InvertSelection,
    OpenTerminal,
    ClearMarks,
    NewTab,
    CloseTab,
    EditPath,
    OpenInExplorer,
    Properties,
    FolderProperties,
    /// The Explorer context menu of the marked items (or the one under the cursor).
    WindowsMenu,
    /// The Explorer context menu of the empty area of the current folder.
    FolderWindowsMenu,
    /// The Explorer context menu / property sheet of a sidebar entry (drive, favorite).
    WindowsMenuOf(PathBuf),
    PropertiesOf(PathBuf),
    /// Safely remove a USB drive or eject a disc.
    Eject(PathBuf),
    OpenInNewTab(PathBuf),
    AddFavoritePath(PathBuf),
    AddCurrentFavorite,
    UndoDelete,
    FindFiles,
    MultiRename,
    CalculateSizes,
    CalculateAllSizes,
    CancelSizes,
    Connect,
    Disconnect,
    /// Close the connection of the server (or device) this path is on.
    DisconnectFrom(PathBuf),
    /// A tab showing this folder was closed (its server may now be unused).
    TabClosed(PathBuf),
    /// Show this folder in the current tab of the pane opposite to the given one.
    OpenInOtherPane(usize, PathBuf),
    CheckUpdates,
    ConvertImages,
    /// Regular expressions in the name filter on / off (Alt+R).
    ToggleRegex,
}

fn fkeys() -> [(Key, &'static str, Action); 12] {
    [
        (Key::F1, tr!("Справка", "Help", "Довідка"), Action::Help),
        (Key::F2, tr!("Имя", "Name", "Ім’я"), Action::Rename),
        (Key::F3, tr!("Просмотр", "View", "Перегляд"), Action::View),
        (Key::F4, tr!("Правка", "Edit", "Редагування"), Action::Edit),
        (Key::F5, tr!("Копия", "Copy", "Копія"), Action::Copy),
        (Key::F6, tr!("Перенос", "Move", "Перенесення"), Action::Move),
        (Key::F7, tr!("Папка", "Folder", "Папка"), Action::MkDir),
        (Key::F8, tr!("Удалить", "Delete", "Видалити"), Action::Delete),
        (Key::F9, tr!("Файл", "File", "Файл"), Action::NewFile),
        (Key::F10, tr!("Выход", "Exit", "Вихід"), Action::Quit),
        (Key::F11, tr!("Скрытые", "Hidden", "Приховані"), Action::ToggleHidden),
        (Key::F12, tr!("Панели", "Panes", "Панелі"), Action::ToggleDual),
    ]
}

fn fkey_color(i: usize) -> Color32 {
    match i {
        4 => BLUE(),
        5 => GREEN,
        7 => RED,
        9 => ORANGE,
        _ => SLATE(),
    }
}

enum InputKind {
    Selection(bool),
    Zip(Vec<PathBuf>),
    Rename(PathBuf),
    MkDir,
    NewFile,
}

enum Modal {
    None,
    Help,
    About,
    Filter { first: bool },
    Settings { group: SettingsGroup, filter: String },
    PlaceEdit(Box<PlaceEditor>),
    Columns(columns::ColumnsDialog),
    Input { kind: InputKind, title: String, label: String, text: String, first: bool, error: Option<String> },
    Transfer { mv: bool, sources: Vec<PathBuf>, dest: String, overwrite: bool, first: bool },
    ConfirmDelete { sources: Vec<PathBuf>, permanent: bool },
    Preview(Box<preview::Preview>),
    Editor { path: PathBuf, text: String, original: String, confirm_close: bool },
    Message { title: String, text: String },
    Unzip { archives: Vec<PathBuf>, dest: String, subfolder: bool, overwrite: bool, first: bool },
    ConfirmQuit,
    Find(Box<find::FindDialog>),
    MultiRename(Box<rename::RenameDialog>),
    Connect(Box<remote::ConnectDialog>),
    Update(Box<updates::UpdateDialog>),
    Convert(Box<convert::ConvertDialog>),
}

/// What Ctrl+Z takes back.
enum Undo {
    /// Items the last recycle moved to the bin.
    Recycle(Vec<PathBuf>),
    /// (old, new) paths of the last group rename.
    Rename(Vec<(PathBuf, PathBuf)>),
    /// (from, to) paths of the items the last move put elsewhere.
    Move(Vec<(PathBuf, PathBuf)>),
}

pub struct Side {
    tabs: Vec<Panel>,
    cur: usize,
    /// Horizontal scroll of the tab strip when the tabs don't fit.
    tab_scroll: f32,
    /// Tab that was current last frame; when it changes, scroll it into view.
    last_cur: usize,
}

impl Side {
    fn new(p: Panel) -> Side {
        Side { tabs: vec![p], cur: 0, tab_scroll: 0.0, last_cur: usize::MAX }
    }
}

impl Side {
    fn panel(&self) -> &Panel {
        &self.tabs[self.cur]
    }
    fn panel_mut(&mut self) -> &mut Panel {
        &mut self.tabs[self.cur]
    }
}

#[derive(Default)]
struct PaneOut {
    clicked: bool,
    actions: Vec<Action>,
    /// Files dragged out of this pane by their name (file drag and drop).
    drag_start: Option<Vec<PathBuf>>,
    /// Where things can be dropped in this pane (see `drag::DropZone`).
    zone: drag::DropZone,
    /// A column was resized and the drag has ended: persist the widths.
    cols_changed: bool,
}

pub struct QuokkaApp {
    sides: [Side; 2],
    active: usize,
    /// Screen rects of the panes drawn last frame (`None` when a pane is hidden),
    /// so mouse side buttons can act on the pane under the pointer.
    pane_rects: [Option<Rect>; 2],
    settings: Settings,
    modal: Modal,
    queue: Queue,
    /// Expanded queue panel is shown (Ctrl+J).
    queue_open: bool,
    /// Quit was confirmed; close as soon as the running task has stopped.
    quitting: bool,
    allow_close: bool,
    toast: Option<Toast>,
    /// The last action Ctrl+Z / «Отменить» can take back.
    undo: Option<Undo>,
    /// Downloaded copies of server files to open once their copy job finishes.
    open_after: Vec<PathBuf>,
    /// Servers whose last tab was closed; their connection is closed once the
    /// queue no longer uses them (see `release_idle_sites`).
    idle_sites: Vec<quokka_domain::remote::Site>,
    drives: Vec<PathBuf>,
    /// Kind, label and (total, free) bytes per drive, read in the background for the
    /// sidebar (a disconnected network drive can take seconds to answer).
    drive_info: Arc<Mutex<HashMap<PathBuf, DriveInfo>>>,
    /// Drives being read right now: at most one read per drive at a time.
    drive_busy: Arc<Mutex<HashSet<PathBuf>>>,
    /// When each drive was last read (the hovered one is re-read every second).
    drive_read_at: HashMap<PathBuf, std::time::Instant>,
    /// Notices drives being plugged in or removed.
    drive_watch: Option<quokka_infra::drives::DriveWatch>,
    /// The infrastructure adapters every tab works with.
    services: Services,
    actions: Vec<Action>,
    search_id: Id,
    logo: Option<egui::TextureHandle>,
    ctx: egui::Context,
    /// Sidebar entry being dragged to a new position.
    side_drag: Option<usize>,
    icon_cache: IconCache,
    file_icons: crate::file_icons::FileIcons,
    /// Last file search (Alt+F7): kept with its results while the dialog is closed.
    find: Option<Box<find::FindDialog>>,
    /// Reopen the search dialog once the dialog shown on top of it (viewer) closes.
    resume_find: bool,
    /// Files being dragged with the mouse inside the window.
    file_drag: Option<drag::FileDrag>,
    /// Ctrl+Q: the pane that shows the file under the cursor instead of a folder.
    quick_view: Option<quickview::QuickView>,
    /// Drop targets of both panes, as drawn last.
    zones: [Option<drag::DropZone>; 2],
    /// Native window handle, for dragging files out to other apps.
    hwnd: isize,
    /// A drag to another app has ended: its mouse-up never reached egui, send one.
    release_pointer: bool,
    /// Set when a Ctrl+V press has pasted; further paste signals of the same
    /// physical press are dropped until V is released (see [`dedupe_paste`]).
    paste_latch: Option<std::time::Instant>,
    /// The window is hooked for the tray icon and the single-instance hand-over.
    tray_ready: bool,
    /// The user asked to quit (F10, tray «Выход»): closing must not just hide to the tray.
    exit_requested: bool,
    /// Results of the update check and download threads.
    update_inbox: updates::Inbox,
    /// A newer release found by the start-up check, shown when no dialog is open.
    update_offer: Option<quokka_infra::update::Release>,
}

/// The UI's implementation of the core "redraw" signal.
pub(crate) fn waker(ctx: &egui::Context) -> Waker {
    let ctx = ctx.clone();
    Waker::new(move || ctx.request_repaint())
}

impl QuokkaApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start: Option<PathBuf>, updated: bool) -> Self {
        let home = config::home();
        let settings = Settings::load();
        theme::apply(&cc.egui_ctx, &settings.appearance);
        hotkeys::install(hotkeys::Keymap::with_overrides(&settings.hotkeys));
        let services = quokka_infra::services(waker(&cc.egui_ctx));
        quokka_infra::index::set_enabled(settings.search_index);
        quokka_infra::fsops::set_fast_copy(settings.fast_copy);
        let drives = services.fs.drives();
        let right_start = drives.first().cloned().unwrap_or_else(|| home.clone());
        let mk = |path: PathBuf| {
            let mut p = Panel::new(path, settings.show_hidden, services.clone());
            p.filter_regex = settings.regex;
            p.filter_case = settings.case_sensitive;
            p
        };
        let mut sides = [Side::new(mk(home.clone())), Side::new(mk(right_start))];
        let mut active = 0;
        if settings.restore_session {
            let sess = &settings.session;
            for (pane, side) in sides.iter_mut().enumerate() {
                let tabs: Vec<Panel> = sess.tabs[pane].iter().map(|p| mk(restorable(p))).collect();
                if !tabs.is_empty() {
                    side.cur = sess.cur[pane].min(tabs.len() - 1);
                    side.tabs = tabs;
                }
            }
            active = sess.active.min(1);
        }
        // a folder given on the command line opens in a new tab of the left pane
        if let Some(start) = start {
            let side = &mut sides[0];
            side.tabs.push(mk(start));
            side.cur = side.tabs.len() - 1;
            active = 0;
        }
        let mut app = QuokkaApp {
            sides,
            active,
            pane_rects: [None, None],
            settings,
            modal: Modal::None,
            queue: Queue::default(),
            queue_open: false,
            idle_sites: Vec::new(),
            quitting: false,
            allow_close: false,
            toast: None,
            undo: None,
            open_after: Vec::new(),
            drive_watch: Some(quokka_infra::drives::DriveWatch::start(std::time::Duration::from_millis(700), {
                let waker = services.waker.clone();
                move || waker.wake()
            })),
            drives,
            drive_info: Default::default(),
            drive_busy: Default::default(),
            drive_read_at: HashMap::new(),
            services,
            actions: Vec::new(),
            search_id: Id::unique("search-box"),
            logo: logo::texture(&cc.egui_ctx, 128),
            ctx: cc.egui_ctx.clone(),
            side_drag: None,
            icon_cache: IconCache::new(),
            file_icons: crate::file_icons::FileIcons::new(&cc.egui_ctx),
            find: None,
            resume_find: false,
            file_drag: None,
            quick_view: None,
            zones: [None, None],
            hwnd: 0,
            release_pointer: false,
            paste_latch: None,
            tray_ready: false,
            exit_requested: false,
            update_inbox: Default::default(),
            update_offer: None,
        };
        app.refresh_drive_space();
        if updated {
            app.toast(trf!("Another Commander обновлён до версии {}", "Another Commander has been updated to version {}", "Another Commander оновлено до версії {}", env!("CARGO_PKG_VERSION")), false);
        }
        app.auto_check_updates();
        app
    }

    fn ap(&mut self) -> &mut Panel {
        self.sides[self.active].panel_mut()
    }

    fn ap_ref(&self) -> &Panel {
        self.sides[self.active].panel()
    }

    /// Default target for F5/F6-like operations: the other panel's folder, or the
    /// active one when the other shows «This PC» (or only one panel is visible).
    fn dest_dir(&self) -> PathBuf {
        let other = self.other_path();
        if other.as_os_str().is_empty() {
            self.ap_ref().path.clone()
        } else {
            other
        }
    }

    fn other_path(&self) -> PathBuf {
        self.sides[1 - self.active].panel().path.clone()
    }

    /// Folders a new archive or converted images can be written to: the active
    /// panel's and, when it is a different local folder, the other panel's.
    fn output_dirs(&self) -> (PathBuf, Option<PathBuf>) {
        let here = self.ap_ref().path.clone();
        let other = self.other_path();
        let usable = !other.as_os_str().is_empty()
            && other != here
            && !is_remote(&other)
            && quokka_infra::archive::location(&other).is_none();
        (here, usable.then_some(other))
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some(Toast::new(text, error));
    }

    fn report(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.toast(e, true);
        }
    }

    /// Whether tab `tab` of side `side` is on screen now.
    fn shown(&self, side: usize, tab: usize) -> bool {
        self.sides[side].cur == tab && (self.settings.dual || side == self.active)
    }

    /// Refresh the tabs on screen; the others refresh when they are next shown.
    fn reload_all(&mut self) {
        for si in 0..2 {
            for ti in 0..self.sides[si].tabs.len() {
                let shown = self.shown(si, ti);
                let p = &mut self.sides[si].tabs[ti];
                if shown {
                    p.reload();
                } else {
                    p.stale = true;
                }
            }
        }
    }

    /// Refresh only the tabs showing one of `dirs` (plus search results and
    /// «This PC», whose rows can come from anywhere).
    fn reload_dirs(&mut self, dirs: &[PathBuf]) {
        let key = |p: &std::path::Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
        let dirs: Vec<String> = dirs.iter().map(|d| key(d)).collect();
        for si in 0..2 {
            for ti in 0..self.sides[si].tabs.len() {
                let shown = self.shown(si, ti);
                let p = &mut self.sides[si].tabs[ti];
                if !(p.results.is_some() || p.is_pc() || dirs.contains(&key(&p.path))) {
                    continue;
                }
                if shown {
                    p.reload();
                } else {
                    p.stale = true;
                }
            }
        }
    }

    /// Open tabs of both panes, as saved for the next start.
    fn session(&self) -> config::Session {
        config::Session {
            tabs: [0, 1].map(|i| self.sides[i].tabs.iter().map(|p| p.path.clone()).collect()),
            cur: [self.sides[0].cur, self.sides[1].cur],
            active: self.active,
        }
    }

    /// Save the open tabs when they changed (cheap to compare every frame).
    fn save_session(&mut self) {
        let sess = self.session();
        if sess != self.settings.session {
            self.settings.session = sess;
            if self.settings.restore_session {
                self.save_settings();
            }
        }
    }

    /// Show `path` in the active pane: its tab if one shows it, otherwise a new tab.
    fn open_in_new_tab(&mut self, path: PathBuf) {
        let side = &mut self.sides[self.active];
        if let Some(i) = side.tabs.iter().position(|p| p.path == path && p.results.is_none()) {
            side.cur = i;
            return;
        }
        let mut p = Panel::new(path, self.settings.show_hidden, self.services.clone());
        p.filter_regex = self.settings.regex;
        p.filter_case = self.settings.case_sensitive;
        side.tabs.insert(side.cur + 1, p);
        side.cur += 1;
    }

    /// Replace the folder of the other pane's current tab with `path` (no new tab);
    /// the focus stays where it was. In single-pane mode the second pane is shown.
    fn open_in_other_pane(&mut self, from: usize, path: PathBuf) {
        let to = 1 - from.min(1);
        if !self.settings.dual {
            self.settings.dual = true;
            self.save_settings();
        }
        if let Some(q) = &self.quick_view {
            if q.side == to {
                self.quick_view = None;
            }
        }
        if self.sides[to].panel().path == path && self.sides[to].panel().results.is_none() {
            return;
        }
        if let Err(e) = self.sides[to].panel_mut().navigate(path) {
            self.toast(e, true);
        }
    }

    /// Tray icon, close-to-tray and folders handed over by another launch.
    fn tray_frame(&mut self, ctx: &egui::Context) {
        if !self.tray_ready && self.hwnd != 0 {
            crate::tray::install(self.hwnd, ctx);
            self.tray_ready = true;
        }
        crate::tray::set_icon(self.settings.tray_icon || self.settings.close_to_tray);
        let events = crate::tray::take_events();
        for path in events.open {
            self.open_in_new_tab(path);
        }
        if events.quit {
            self.exit_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // ───────────────────────────── input ─────────────────────────────

    // ───────────────────────────── actions ─────────────────────────────

    // ───────────────────────────── layout ─────────────────────────────

    fn fkey_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("fkeys")
            .exact_size(52.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(CARD())
                    .stroke(Stroke::new(1.0, BORDER()))
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| {
                let avail = ui.available_rect_before_wrap();
                let gap = 6.0;
                let w = (avail.width() - gap * 11.0) / 12.0;
                let painter = ui.painter().clone();
                // each button shows what its F-key does now (it may have been reassigned)
                let short: Vec<(Action, &str)> = fkeys().into_iter().map(|(_, l, a)| (a, l)).collect();
                let slots: Vec<Option<(String, Action)>> = fkeys().iter().map(|(key, _, _)| {
                    hotkeys::with(|m| {
                        let i = m.owner(&hotkeys::Combo::new(false, false, false, *key))?;
                        let a = m.commands[i].action.clone();
                        let label = short.iter().find(|(sa, _)| *sa == a).map_or(m.commands[i].name, |(_, l)| *l);
                        Some((label.to_string(), a))
                    })
                }).collect();
                for (i, slot) in slots.into_iter().enumerate() {
                    let Some((label, a)) = slot else { continue };
                    let r = Rect::from_min_size(pos2(avail.left() + i as f32 * (w + gap), avail.top()), vec2(w, avail.height()));
                    let resp = ui.interact(r, Id::unique(("fkey", i)), Sense::click());
                    if resp.hovered() {
                        painter.rect_filled(r, rad(8.0), HOVER());
                    }
                    let col = fkey_color(i);
                    let badge = Rect::from_min_size(pos2(r.left() + 4.0, r.center().y - 12.0), vec2(36.0, 24.0));
                    painter.rect_filled(badge, rad(6.0), mix(col, CARD(), 0.84));
                    painter.text(badge.center(), Align2::CENTER_CENTER, format!("F{}", i + 1), semibold(13.0), mix(col, Color32::BLACK, 0.1));
                    let on = match a {
                        Action::ToggleHidden => Some(self.settings.show_hidden),
                        Action::ToggleDual => Some(self.settings.dual),
                        _ => None,
                    };
                    painter.with_clip_rect(r.shrink2(vec2(2.0, 0.0))).text(
                        pos2(badge.right() + 7.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &label,
                        regular(13.5),
                        TEXT(),
                    );
                    if on == Some(true) {
                        painter.circle_filled(pos2(r.right() - 7.0, r.center().y), 3.0, BLUE());
                    }
                    if resp.clicked() {
                        self.actions.push(a);
                    }
                }
            });
    }

    // ───────────────────────────── overlays ─────────────────────────────

}

impl eframe::App for QuokkaApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // egui-winit swallows Ctrl+V when the native clipboard has files but no
        // text. Recover it from the native key state. Key-up also catches taps
        // that were released before this frame, including on a Cyrillic layout.
        let down = raw.focused && crate::clipboard::paste_down();
        let typing = self.text_focus(ctx);
        let allow = self.idle() && !typing;
        dedupe_paste(&mut raw.events, down, typing, allow, &mut self.paste_latch, std::time::Instant::now());
        if down || self.paste_latch.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        if std::mem::take(&mut self.release_pointer) {
            raw.events.push(egui::Event::PointerButton {
                pos: pos2(-1.0, -1.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
            raw.events.push(egui::Event::PointerGone);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        begin_row_clicks(ctx);
        if self.hwnd == 0 {
            self.hwnd = crate::dnd::window_handle(frame);
        }
        self.tray_frame(ctx);
        let close = ctx.input(|i| i.viewport().close_requested());
        if close && !self.allow_close && self.settings.close_to_tray && !self.exit_requested && crate::tray::icon_shown() {
            // the window cross hides to the tray; F10 and «Выход» in the tray menu quit
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.save_session();
            crate::tray::hide_window();
        } else if close && !self.allow_close && self.queue.is_active() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if matches!(self.modal, Modal::None) {
                self.modal = Modal::ConfirmQuit;
            } else {
                self.toast(tr!("Идут операции — закройте диалог, чтобы выйти", "Operations are running — close the dialog to exit", "Тривають операції — закрийте діалог, щоб вийти"), true);
            }
        }
        if close {
            self.exit_requested = false;
        }
        self.poll_queue(ctx);
        self.poll_updates();
        self.poll_drives();
        let opening = ctx.data(|d| d.get_temp::<OpenFeedback>(open_feedback_id()));
        if let Some(opening) = opening {
            if ctx.input(|i| i.time) - opening.started >= OPEN_FEEDBACK_SECS {
                ctx.data_mut(|d| d.remove::<OpenFeedback>(open_feedback_id()));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        for si in 0..2 {
            for ti in 0..self.sides[si].tabs.len() {
                let shown = self.shown(si, ti);
                self.sides[si].tabs[ti].poll(shown);
            }
        }
        if self.quitting && !self.queue.is_active() {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.idle() {
            self.handle_keys(ctx);
            // Keyboard commands run before drawing, so this very frame shows the moved
            // cursor. Deferred to the end of the frame they used to show up only on the
            // next input event: egui removes a consumed key from the frame's events and
            // then sees no reason to paint again, so the list lagged a key press behind.
            for a in std::mem::take(&mut self.actions) {
                self.run(a, ctx);
            }
        }
        self.menu_bar(ui);
        self.fkey_bar(ui);
        self.sidebar(ui);
        self.central(ui);
        self.drag_and_drop(ctx);
        self.modal_ui(ctx);
        self.queue_ui(ctx);
        self.toast_ui(ctx);
        backdrop(ctx, !matches!(self.modal, Modal::None));
        let actions = std::mem::take(&mut self.actions);
        if !actions.is_empty() {
            // the result of clicks and menu commands is drawn in the next frame
            ctx.request_repaint();
        }
        for a in actions {
            self.run(a, ctx);
        }
        self.focus_policy(ctx);
        self.save_session();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_session();
        crate::tray::set_icon(false);
    }
}

/// Folder to reopen for a saved tab: the nearest one that still exists. Network paths
/// are kept as they are — checking a dead share could hang the start.
fn restorable(path: &std::path::Path) -> PathBuf {
    if path.as_os_str().is_empty() || path.to_string_lossy().starts_with(r"\\") {
        return path.to_path_buf();
    }
    if quokka_infra::archive::location(path).is_some() { return path.to_path_buf(); }
    if is_remote(path) { return PathBuf::new(); }
    path.ancestors().find(|p| p.is_dir()).map(PathBuf::from).unwrap_or_default()
}

// ───────────────────────────── pane ─────────────────────────────

// ───────────────────────────── widgets ─────────────────────────────

// ───────────────────────────── JetBrains-style widgets ─────────────────────────────

// ───────────────────────────── operation queue ─────────────────────────────

// ───────────────────────────── animation ─────────────────────────────

// ───────────────────────────── viewer / editor loading ─────────────────────────────

