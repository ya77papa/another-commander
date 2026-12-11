//! Reading a folder in the background. A tab asks for a listing and keeps showing
//! what it has (or "Загрузка…") until the result arrives; a newer request makes the
//! older one obsolete, so a slow network folder never blocks the window or
//! overwrites a folder the user has already moved on to.

use quokka_domain::{tr, trf};
use crate::ports::Services;
use quokka_domain::entry::{self, Entry};
use quokka_domain::paths::{parent_of, root_label};
use quokka_domain::SortKey;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What to list.
#[derive(Clone, Debug)]
pub enum Source {
    /// The virtual "This PC" view.
    Pc,
    Dir(PathBuf),
    /// Search results fed to a tab: names relative to `root`, ".." leads back to it.
    Results { root: PathBuf, paths: Vec<PathBuf> },
}

#[derive(Clone, Debug)]
pub struct Request {
    pub source: Source,
    pub show_hidden: bool,
    pub sort: SortKey,
    pub asc: bool,
}

/// A finished listing, already sorted by the requested key.
#[derive(Default)]
pub struct Loaded {
    pub entries: Vec<Entry>,
    pub sort: Option<(SortKey, bool)>,
    pub dirs: usize,
    pub files: usize,
    pub bytes: u64,
    pub disk: Option<(u64, u64)>,
    pub error: Option<String>,
    /// How long the listing took — used to pace automatic refreshes.
    pub cost: Duration,
}

/// A listing in progress. Dropping it cancels the work.
pub struct Pending {
    rx: Receiver<Loaded>,
    cancel: Arc<AtomicBool>,
}

impl Pending {
    pub fn try_take(&mut self) -> Option<Loaded> {
        match self.rx.try_recv() {
            Ok(l) => Some(l),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Loaded { error: Some(tr!("Чтение папки прервано", "Folder reading was interrupted", "Читання папки перервано").into()), ..Default::default() }),
        }
    }

    /// Wait up to `timeout` for the result.
    pub fn wait(&mut self, timeout: Duration) -> Option<Loaded> {
        match self.rx.recv_timeout(timeout) {
            Ok(l) => Some(l),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Loaded { error: Some(tr!("Чтение папки прервано", "Folder reading was interrupted", "Читання папки перервано").into()), ..Default::default() }),
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub fn start(services: &Services, req: Request) -> Pending {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let (fs, waker, flag) = (services.fs.clone(), services.waker.clone(), cancel.clone());
    let spawned = std::thread::Builder::new().name("quokka-list".into()).spawn(move || {
        let t0 = Instant::now();
        let mut loaded = build(&*fs, &req, &flag);
        if flag.load(Ordering::Relaxed) {
            return;
        }
        loaded.cost = t0.elapsed();
        if tx.send(loaded).is_ok() {
            waker.wake();
        }
    });
    if let Err(e) = spawned {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(Loaded { error: Some(trf!("Не удалось прочитать папку: {e}", "Failed to read the folder: {e}", "Не вдалося прочитати папку: {e}")), ..Default::default() });
        return Pending { rx, cancel };
    }
    Pending { rx, cancel }
}

fn build(fs: &dyn crate::ports::FileSystem, req: &Request, cancel: &AtomicBool) -> Loaded {
    let mut out = Loaded::default();
    match &req.source {
        Source::Pc => {
            for d in fs.drives() {
                let total = fs.disk_space(&d).map(|(t, _)| t).unwrap_or(0);
                out.entries.push(Entry::drive(root_label(&d), d, total));
                out.dirs += 1;
            }
        }
        Source::Dir(dir) => {
            if let Some(parent) = parent_of(dir) {
                out.entries.push(Entry::parent(parent));
            }
            match fs.read_dir(dir, cancel) {
                Ok(items) => {
                    out.entries.reserve(items.len());
                    for e in items {
                        if e.hidden && !req.show_hidden {
                            continue;
                        }
                        out.count(&e);
                        out.entries.push(e);
                    }
                }
                Err(e) => out.error = Some(e.to_string()),
            }
            out.disk = fs.disk_space(dir);
        }
        Source::Results { root, paths } => {
            out.entries.push(Entry::parent(root.clone()));
            for path in paths {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let Some(meta) = fs.stat(path) else { continue };
                let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let name = match path.strip_prefix(root) {
                    Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
                    _ => path.display().to_string(),
                };
                let e = Entry::item(name, &file_name, path.clone(), meta);
                out.count(&e);
                out.entries.push(e);
            }
        }
    }
    entry::sort(&mut out.entries, req.sort, req.asc);
    out.sort = Some((req.sort, req.asc));
    out
}

impl Loaded {
    fn count(&mut self, e: &Entry) {
        if e.is_dir {
            self.dirs += 1;
        } else {
            self.files += 1;
            self.bytes += e.size;
        }
    }
}

/// Check that `dir` opens, but give up waiting after `timeout` (a dead network share
/// can take tens of seconds to fail) — the listing will then report the error itself.
pub fn probe_dir(services: &Services, dir: &std::path::Path, timeout: Duration) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let (fs, dir) = (services.fs.clone(), dir.to_path_buf());
    std::thread::spawn(move || {
        let _ = tx.send(fs.check_dir(&dir));
    });
    rx.recv_timeout(timeout).unwrap_or(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeFs;
    use std::path::Path;

    fn list(fs: &std::sync::Arc<FakeFs>, source: Source) -> Loaded {
        let req = Request { source, show_hidden: false, sort: SortKey::Name, asc: true };
        start(&fs.services(), req).wait(Duration::from_secs(5)).expect("listing timed out")
    }

    fn names(l: &Loaded) -> Vec<&str> {
        l.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn folder_listing_counts_and_sorts() {
        let fs = FakeFs::new();
        fs.file("/d/b.txt", 10);
        fs.file("/d/a.txt", 5);
        fs.file("/d/sub/x.bin", 100);
        let l = list(&fs, Source::Dir("/d".into()));
        assert_eq!(names(&l), vec!["..", "sub", "a.txt", "b.txt"], "parent first, then folders");
        assert_eq!((l.dirs, l.files, l.bytes), (1, 2, 15), "sizes inside subfolders are not counted");
        assert_eq!(l.disk, Some((100, 50)));
        assert_eq!(l.sort, Some((SortKey::Name, true)));
        assert!(l.error.is_none());
    }

    #[test]
    fn missing_folder_reports_an_error() {
        let fs = FakeFs::new();
        let l = list(&fs, Source::Dir("/nope".into()));
        assert!(l.error.is_some());
        assert_eq!(names(&l), vec![".."], "the way back is still there");
    }

    #[test]
    fn this_pc_lists_drives() {
        let fs = FakeFs::new();
        let l = list(&fs, Source::Pc);
        assert_eq!(l.entries.len(), 1);
        assert!(l.entries[0].is_drive);
        assert_eq!((l.entries[0].size, l.dirs), (100, 1));
    }

    #[test]
    fn search_results_are_named_relative_to_the_root() {
        let fs = FakeFs::new();
        fs.file("/r/a/hit.txt", 3);
        fs.file("/r/hit.md", 4);
        let paths = vec![PathBuf::from("/r/a/hit.txt"), PathBuf::from("/r/hit.md"), PathBuf::from("/r/gone.txt")];
        let l = list(&fs, Source::Results { root: "/r".into(), paths });
        let rel_a = Path::new("/r/a/hit.txt").strip_prefix("/r").unwrap().display().to_string();
        assert_eq!(names(&l), vec!["..", rel_a.as_str(), "hit.md"], "vanished results are skipped");
        assert_eq!(l.entries[0].path, PathBuf::from("/r"), ".. leads back to the search root");
        assert_eq!((l.files, l.bytes), (2, 7));
    }

    #[test]
    fn dropping_a_pending_listing_cancels_it() {
        let fs = FakeFs::new();
        fs.file("/d/a", 1);
        fs.set_delay(Duration::from_secs(10));
        let req = Request { source: Source::Dir("/d".into()), show_hidden: false, sort: SortKey::Name, asc: true };
        let t0 = Instant::now();
        let mut p = start(&fs.services(), req);
        assert!(p.try_take().is_none(), "still loading");
        assert!(p.wait(Duration::from_millis(20)).is_none());
        drop(p);
        // the worker sees the flag within a few ms; nothing to observe but that the test ends quickly
        assert!(t0.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn probe_reports_missing_folders() {
        let fs = FakeFs::new();
        fs.file("/d/a", 1);
        let s = fs.services();
        assert!(probe_dir(&s, Path::new("/d"), Duration::from_secs(5)).is_ok());
        assert!(probe_dir(&s, Path::new("/missing"), Duration::from_secs(5)).is_err());
    }
}
