//! Ctrl+C / Ctrl+X / Ctrl+V with files: turning clipboard events into actions and operations.

use quokka_domain::{tr, trf};
use super::*;

pub(super) fn clipboard_actions(events: &mut Vec<egui::Event>, modifiers: Modifiers) -> Vec<Action> {
    let mut actions = Vec::new();
    let shift_del = hotkeys::with(|m| m.action_for(&hotkeys::Combo::new(false, false, true, Key::Delete)));
    events.retain(|event| {
        let action = match event {
            egui::Event::Copy => Some(Action::ClipboardCopy),
            // On Windows egui-winit turns Shift+Del (a legacy "cut" shortcut) into
            // `Event::Cut` and drops the key event, so the Shift+Delete binding never fires.
            // In the file list Shift+Del means "delete permanently", like in Explorer.
            // It does whatever Shift+Del is assigned to (by default "delete permanently").
            egui::Event::Cut if modifiers.shift && !modifiers.command => shift_del.clone(),
            egui::Event::Cut => Some(Action::ClipboardCut),
            egui::Event::Paste(_) => Some(Action::ClipboardPaste),
            egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.command => match key {
                Key::C => Some(Action::ClipboardCopy),
                Key::X => Some(Action::ClipboardCut),
                Key::V => Some(Action::ClipboardPaste),
                _ => None,
            },
            _ => None,
        };
        if let Some(action) = action {
            if !actions.contains(&action) { actions.push(action); }
            false
        } else {
            true
        }
    });
    actions
}

/// Turn every signal of one physical Ctrl+V press into exactly one paste.
///
/// A press reaches us several ways: egui's `Paste` (clipboard has text), a
/// `Key::V` press (e.g. Cyrillic layout), and the native key state polled with
/// `GetAsyncKeyState` (files-only clipboard, where egui-winit swallows Ctrl+V).
/// The polled state runs ahead of the window messages, so these signals land in
/// different frames and used to paste the files twice. After the first paste
/// the latch drops the rest until V is up and its key-up event has arrived
/// (or, if that event never comes, a short timeout has passed).
pub(super) fn dedupe_paste(
    events: &mut Vec<egui::Event>,
    down: bool,
    typing: bool,
    allow: bool,
    latch: &mut Option<std::time::Instant>,
    now: std::time::Instant,
) {
    let is_press = |e: &egui::Event| match e {
        egui::Event::Paste(_) => true,
        egui::Event::Key { key: Key::V, pressed: true, modifiers, .. } => modifiers.command,
        _ => false,
    };
    let v_up = events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::V, pressed: false, .. }));
    if !typing {
        let released = events.iter().any(|e| matches!(e,
            egui::Event::Key { key: Key::V, pressed: false, modifiers, .. } if modifiers.command));
        let native = events.iter().any(is_press);
        if latch.is_some() {
            events.retain(|e| !is_press(e));
        } else if down || released || native {
            if allow && !native {
                events.push(egui::Event::Paste(String::new()));
            }
            if allow || native {
                *latch = Some(now);
            }
        }
    }
    if let Some(at) = *latch {
        let settled = v_up || now.duration_since(at) > std::time::Duration::from_millis(300);
        if !down && settled && !events.iter().any(is_press) {
            *latch = None;
        }
    }
}

pub(super) fn clipboard_operation(files: crate::clipboard::Files, dest: &std::path::Path) -> Result<OpSpec, String> {
    if dest.as_os_str().is_empty() || !dest.is_dir() {
        return Err(tr!("Откройте папку для вставки файлов", "Open a folder to paste files", "Відкрийте папку для вставлення файлів").into());
    }
    let dest = fs::canonicalize(dest).map_err(|e| trf!("Не удалось открыть папку: {e}", "Failed to open the folder: {e}", "Не вдалося відкрити папку: {e}"))?;
    let mut sources = Vec::new();
    for path in files.paths {
        let source = fs::canonicalize(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if source.is_dir() && dest.starts_with(&source) {
            return Err(tr!("Нельзя вставить папку в саму себя или в её подпапку", "Cannot paste a folder into itself or its subfolder", "Не можна вставити папку саму в себе або в її підпапку").into());
        }
        if files.cut && source.parent() == Some(dest.as_path()) { continue; }
        if !sources.contains(&source) { sources.push(source); }
    }
    if sources.is_empty() { return Err(tr!("Нет файлов для вставки в эту папку", "No files to paste into this folder", "Немає файлів для вставлення в цю папку").into()); }
    Ok(if files.cut {
        OpSpec::Move { sources, dest, overwrite: false }
    } else {
        OpSpec::Copy { sources, dest, overwrite: false }
    })
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;

    #[test]
    fn native_clipboard_events_are_consumed_once() {
        let key = egui::Event::Key { key: Key::C, physical_key: Some(Key::C), pressed: true,
            repeat: false, modifiers: Modifiers::COMMAND };
        let mut events = vec![egui::Event::Copy, key, egui::Event::Cut,
            egui::Event::Paste(String::new()), egui::Event::Text("текст".into())];
        assert_eq!(clipboard_actions(&mut events, Modifiers::COMMAND), vec![Action::ClipboardCopy, Action::ClipboardCut, Action::ClipboardPaste]);
        assert!(matches!(events.as_slice(), [egui::Event::Text(_)]));
        assert!(clipboard_actions(&mut events, Modifiers::NONE).is_empty());
    }

    #[test]
    fn shift_delete_cut_event_means_permanent_delete() {
        // egui-winit on Windows reports Shift+Del as `Event::Cut` with no key event
        let mut events = vec![egui::Event::Cut];
        assert_eq!(clipboard_actions(&mut events, Modifiers::SHIFT), vec![Action::DeletePermanent]);
        assert!(events.is_empty());
        // Ctrl+Shift+X is still a cut
        let mut events = vec![egui::Event::Cut];
        assert_eq!(clipboard_actions(&mut events, Modifiers::COMMAND | Modifiers::SHIFT), vec![Action::ClipboardCut]);
    }

    #[test]
    fn one_ctrl_v_press_pastes_once() {
        use std::time::{Duration, Instant};
        let key = |pressed| egui::Event::Key { key: Key::V, physical_key: None, pressed,
            repeat: false, modifiers: Modifiers::COMMAND };
        let pastes = |ev: &[egui::Event]| ev.iter().filter(|e| matches!(e,
            egui::Event::Paste(_) | egui::Event::Key { pressed: true, .. })).count();
        let t = Instant::now();
        let mut latch = None;
        // Polled key state sees the press first: one injected paste.
        let mut ev = vec![];
        dedupe_paste(&mut ev, true, false, true, &mut latch, t);
        assert_eq!(pastes(&ev), 1);
        // The window message for the same press arrives a frame later: dropped.
        let mut ev = vec![key(true)];
        dedupe_paste(&mut ev, true, false, true, &mut latch, t + Duration::from_millis(16));
        assert_eq!(pastes(&ev), 0);
        // Key state already up, key-up still pending: nothing.
        let mut ev = vec![];
        dedupe_paste(&mut ev, false, false, true, &mut latch, t + Duration::from_millis(32));
        assert_eq!(pastes(&ev), 0);
        // Key-up arrives: no second paste, latch released.
        let mut ev = vec![key(false)];
        dedupe_paste(&mut ev, false, false, true, &mut latch, t + Duration::from_millis(48));
        assert_eq!(pastes(&ev), 0);
        assert!(latch.is_none());
        // The next press pastes again.
        let mut ev = vec![key(true)];
        dedupe_paste(&mut ev, true, false, true, &mut latch, t + Duration::from_millis(500));
        assert_eq!(pastes(&ev), 1);
    }

    #[test]
    fn paste_targets_current_folder_and_keeps_sources_until_execution() {
        let root = std::env::temp_dir().join(format!("quokka-clipboard-{}", std::process::id()));
        fs::create_dir_all(root.join("source/папка/child")).unwrap();
        fs::create_dir_all(root.join("dest")).unwrap();
        let source = root.join("source/файл.txt");
        fs::write(&source, "данные").unwrap();
        let files = |cut| crate::clipboard::Files { paths: vec![source.clone()], cut };
        let copy = clipboard_operation(files(false), &root.join("dest")).unwrap();
        assert!(matches!(&copy, OpSpec::Copy { dest, overwrite: false, .. } if *dest == fs::canonicalize(root.join("dest")).unwrap()));
        let mv = clipboard_operation(files(true), &root.join("dest")).unwrap();
        assert!(matches!(mv, OpSpec::Move { overwrite: false, .. }));
        assert_eq!(fs::read_to_string(&source).unwrap(), "данные");
        // Copying into the same folder reaches fsops' unique-copy-name handling.
        assert!(clipboard_operation(files(false), &root.join("source")).is_ok());
        assert!(clipboard_operation(files(true), &root.join("source")).is_err());
        assert!(clipboard_operation(files(false), std::path::Path::new("")).is_err());
        assert!(clipboard_operation(files(false), &source).is_err());
        assert!(clipboard_operation(crate::clipboard::Files {
            paths: vec![root.join("source/папка")], cut: false,
        }, &root.join("source/папка/child")).is_err());
        fs::create_dir_all(root.join("moved")).unwrap();
        let mut queue = Queue::default();
        queue.push(copy);
        queue.push(clipboard_operation(crate::clipboard::Files {
            paths: vec![source.clone()], cut: true,
        }, &root.join("moved")).unwrap());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut finished = Vec::new();
        while queue.is_active() {
            finished.extend(queue.poll(&StdFileOps, &Waker::noop()));
            assert!(std::time::Instant::now() < deadline, "clipboard operations timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(finished.len(), 2);
        assert!(finished.iter().all(|f| f.result.is_ok()));
        assert!(!source.exists());
        assert_eq!(fs::read_to_string(root.join("dest/файл.txt")).unwrap(), "данные");
        assert_eq!(fs::read_to_string(root.join("moved/файл.txt")).unwrap(), "данные");
        fs::remove_dir_all(root).unwrap();
    }
}
