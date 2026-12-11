//! Name index of the local fixed drives, so a whole-drive search (Alt+F7) answers at
//! once instead of walking the disk.
//!
//! Each drive is read once in the background by several threads, kept in memory as a
//! flat list of entries (parent, name, flags, size, time) and saved to
//! `%LOCALAPPDATA%\Another Commander\index\<letter>.bin`, so the next start has results right away.
//! The drive is then watched recursively (ReadDirectoryChangesW through `notify`):
//! every reported path makes its folder be re-read and reconciled with the index. When
//! Windows drops events (buffer overflow) the drive is read again in full, at most once
//! every few minutes. After a start from the saved file the drive is also re-read once,
//! to catch what changed while Another Commander was closed; until then hits are checked on disk.

use crate::search::{Hit, Kinds, NameMatcher, Query};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, LazyLock, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DIR: u8 = 1;
const HIDDEN: u8 = 2;
const DEAD: u8 = 4;
const LINK: u8 = 8;

#[derive(Clone, Copy, Debug)]
struct Node {
    parent: u32,
    name_off: u32,
    name_len: u16,
    flags: u8,
    size: u64,
    /// Seconds since the Unix epoch (0 — unknown).
    mtime: i64,
}

/// One entry of a folder as read from disk.
#[derive(Clone, Debug)]
struct RawEntry {
    name: String,
    flags: u8,
    size: u64,
    mtime: i64,
}

/// The index of one drive (or, in tests, of any folder).
#[derive(Default)]
pub(crate) struct VolData {
    root: PathBuf,
    nodes: Vec<Node>,
    names: String,
    children: HashMap<u32, Vec<u32>>,
    /// Lower-case path of every live folder → its node.
    dirs: HashMap<String, u32>,
    alive: u64,
}

/// Lower-case path with `\` separators and no trailing separator (except a bare root).
fn key_of(path: &Path) -> String {
    let mut s = path.to_string_lossy().replace('/', "\\").to_lowercase();
    if s.len() == 2 && s.ends_with(':') {
        s.push('\\');
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    if s.len() > 1 && s.ends_with('\\') && !s.ends_with(":\\") {
        s.pop();
    }
    s
}

fn child_key(parent: &str, name: &str) -> String {
    let name = name.to_lowercase();
    if parent.ends_with('\\') { format!("{parent}{name}") } else { format!("{parent}\\{name}") }
}

fn unix_secs(t: Option<SystemTime>) -> i64 {
    match t.map(|t| t.duration_since(UNIX_EPOCH)) {
        Some(Ok(d)) => d.as_secs() as i64,
        Some(Err(e)) => -(e.duration().as_secs() as i64),
        None => 0,
    }
}

fn to_time(secs: i64) -> Option<SystemTime> {
    match secs {
        0 => None,
        s if s > 0 => UNIX_EPOCH.checked_add(Duration::from_secs(s as u64)),
        s => UNIX_EPOCH.checked_sub(Duration::from_secs(s.unsigned_abs())),
    }
}

#[cfg(windows)]
fn hidden_attr(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x2 != 0
}

#[cfg(not(windows))]
fn hidden_attr(_m: &fs::Metadata) -> bool {
    false
}

/// Entries of a folder, without following links (as the search walk sees them).
fn read_listing(dir: &Path) -> io::Result<Vec<RawEntry>> {
    let mut out = Vec::new();
    for de in fs::read_dir(dir)?.flatten() {
        let Ok(m) = de.metadata() else { continue };
        let name = de.file_name().to_string_lossy().into_owned();
        if name.len() > u16::MAX as usize {
            continue;
        }
        let ft = m.file_type();
        let mut flags = 0;
        if ft.is_symlink() {
            flags |= LINK;
            // a link to a folder is listed as a folder but never entered
            if fs::metadata(de.path()).is_ok_and(|t| t.is_dir()) {
                flags |= DIR;
            }
        } else if ft.is_dir() {
            flags |= DIR;
        }
        if name.starts_with('.') || hidden_attr(&m) {
            flags |= HIDDEN;
        }
        let size = if flags & DIR != 0 { 0 } else { m.len() };
        out.push(RawEntry { name, flags, size, mtime: unix_secs(m.modified().ok()) });
    }
    Ok(out)
}

impl VolData {
    fn new(root: &Path) -> VolData {
        let mut v = VolData { root: root.to_path_buf(), ..Default::default() };
        v.nodes.push(Node { parent: 0, name_off: 0, name_len: 0, flags: DIR, size: 0, mtime: 0 });
        v.children.insert(0, Vec::new());
        v.dirs.insert(key_of(root), 0);
        v
    }

    fn name(&self, i: u32) -> &str {
        let n = &self.nodes[i as usize];
        &self.names[n.name_off as usize..n.name_off as usize + n.name_len as usize]
    }

    fn path_of(&self, mut i: u32) -> PathBuf {
        let mut parts = Vec::new();
        while i != 0 {
            parts.push(self.name(i));
            i = self.nodes[i as usize].parent;
        }
        let mut p = self.root.clone();
        for part in parts.iter().rev() {
            p.push(part);
        }
        p
    }

    pub(crate) fn len(&self) -> u64 {
        self.alive
    }

    fn add(&mut self, parent: u32, parent_key: &str, e: &RawEntry) -> u32 {
        let idx = self.nodes.len() as u32;
        let off = self.names.len() as u32;
        self.names.push_str(&e.name);
        self.nodes.push(Node { parent, name_off: off, name_len: e.name.len() as u16, flags: e.flags, size: e.size, mtime: e.mtime });
        self.alive += 1;
        if e.flags & DIR != 0 && e.flags & LINK == 0 {
            self.dirs.insert(child_key(parent_key, &e.name), idx);
            self.children.insert(idx, Vec::new());
        }
        idx
    }

    /// Mark an entry and everything below it as gone.
    fn kill(&mut self, idx: u32, key: &str) {
        let mut stack = vec![(idx, key.to_string())];
        while let Some((i, k)) = stack.pop() {
            let n = &mut self.nodes[i as usize];
            if n.flags & DEAD != 0 {
                continue;
            }
            n.flags |= DEAD;
            self.alive = self.alive.saturating_sub(1);
            if let Some(kids) = self.children.remove(&i) {
                self.dirs.remove(&k);
                for c in kids {
                    let ck = child_key(&k, self.name(c));
                    stack.push((c, ck));
                }
            }
        }
    }

    /// Bring the children of folder `dir` in line with `entries` read from disk.
    /// Returns the folders that are new and still have to be read.
    fn apply_listing(&mut self, dir: u32, dir_key: &str, dir_path: &Path, entries: Vec<RawEntry>) -> Vec<(u32, PathBuf)> {
        let old: Vec<u32> = self.children.get(&dir).cloned().unwrap_or_default();
        let mut by_name: HashMap<String, u32> = old.iter().map(|&c| (self.name(c).to_lowercase(), c)).collect();
        let mut kids = Vec::with_capacity(entries.len());
        let mut new_dirs = Vec::new();
        for e in entries {
            let lower = e.name.to_lowercase();
            if let Some(i) = by_name.remove(&lower) {
                let n = &mut self.nodes[i as usize];
                let same_kind = (n.flags & (DIR | LINK)) == (e.flags & (DIR | LINK));
                if same_kind && self.names[n.name_off as usize..n.name_off as usize + n.name_len as usize] == e.name {
                    n.flags = e.flags;
                    n.size = e.size;
                    n.mtime = e.mtime;
                    kids.push(i);
                    continue;
                }
                let k = child_key(dir_key, &e.name);
                self.kill(i, &k);
            }
            let i = self.add(dir, dir_key, &e);
            if e.flags & DIR != 0 && e.flags & LINK == 0 {
                new_dirs.push((i, dir_path.join(&e.name)));
            }
            kids.push(i);
        }
        for (lower, i) in by_name {
            let k = child_key(dir_key, &lower);
            self.kill(i, &k);
        }
        self.children.insert(dir, kids);
        new_dirs
    }

    /// Read `root` from scratch with `threads` readers.
    pub(crate) fn scan(root: &Path, threads: usize, stop: &AtomicBool) -> VolData {
        let mut v = VolData::new(root);
        struct Queue {
            jobs: VecDeque<(u32, PathBuf)>,
            closed: bool,
        }
        let q = Arc::new((Mutex::new(Queue { jobs: VecDeque::from([(0, root.to_path_buf())]), closed: false }), Condvar::new()));
        let (tx, rx) = mpsc::channel::<(u32, PathBuf, io::Result<Vec<RawEntry>>)>();
        let mut outstanding = 1usize;
        thread::scope(|s| {
            for _ in 0..threads.max(1) {
                let q = q.clone();
                let tx = tx.clone();
                s.spawn(move || loop {
                    let job = {
                        let (lock, cv) = &*q;
                        let mut g = lock.lock().unwrap();
                        loop {
                            if let Some(j) = g.jobs.pop_front() {
                                break Some(j);
                            }
                            if g.closed {
                                break None;
                            }
                            g = cv.wait(g).unwrap();
                        }
                    };
                    let Some((idx, path)) = job else { return };
                    let r = if stop.load(Ordering::Relaxed) { Ok(Vec::new()) } else { read_listing(&path) };
                    if tx.send((idx, path, r)).is_err() {
                        return;
                    }
                });
            }
            drop(tx);
            while outstanding > 0 {
                let Ok((idx, path, r)) = rx.recv() else { break };
                outstanding -= 1;
                if let Ok(entries) = r {
                    let key = key_of(&path);
                    let new_dirs = v.apply_listing(idx, &key, &path, entries);
                    if !new_dirs.is_empty() {
                        outstanding += new_dirs.len();
                        let (lock, cv) = &*q;
                        lock.lock().unwrap().jobs.extend(new_dirs);
                        cv.notify_all();
                    }
                }
            }
            let (lock, cv) = &*q;
            lock.lock().unwrap().closed = true;
            cv.notify_all();
        });
        v
    }

    /// Re-read the folder at `path` (or its nearest indexed parent) and the new
    /// folders below it.
    pub(crate) fn refresh(&mut self, path: &Path) {
        let mut p = path.to_path_buf();
        let start = loop {
            if let Some(&i) = self.dirs.get(&key_of(&p)) {
                break i;
            }
            match p.parent() {
                Some(up) if up != p => p = up.to_path_buf(),
                _ => return,
            }
        };
        let mut todo = vec![(start, p)];
        while let Some((idx, dir)) = todo.pop() {
            let key = key_of(&dir);
            match read_listing(&dir) {
                Ok(entries) => todo.extend(self.apply_listing(idx, &key, &dir, entries)),
                Err(_) if idx != 0 && !dir.exists() => {
                    // gone together with its parent's entry; the parent's own event removes it
                    self.kill(idx, &key);
                }
                Err(_) => {}
            }
        }
    }

    /// Search the part of the index below `root` the way the disk walk of
    /// [`crate::search`] would, pushing hits to `out`.
    pub(crate) fn query(&self, root: u32, q: &Query, names: &NameMatcher, cancel: &AtomicBool, out: &mut Vec<Hit>) -> (u64, u64) {
        let (mut files, mut dirs) = (0u64, 0u64);
        for i in 1..self.nodes.len() as u32 {
            if i % 65536 == 0 && cancel.load(Ordering::Relaxed) {
                break;
            }
            let n = self.nodes[i as usize];
            if n.flags & DEAD != 0 {
                continue;
            }
            let is_dir = n.flags & DIR != 0;
            if is_dir { dirs += 1 } else { files += 1 }
            if !q.hidden && n.flags & HIDDEN != 0 {
                continue;
            }
            let name = self.name(i);
            let wanted = if is_dir {
                q.kinds != Kinds::Files && names.matches(name) && !names.dir_excluded(name)
            } else {
                q.kinds != Kinds::Dirs && names.matches(name) && !names.file_excluded(name)
            };
            if !wanted || !crate::search::meta_ok(q, is_dir, n.size, to_time(n.mtime)) {
                continue;
            }
            // the walk only reaches entries below `root` through visible, not excluded folders
            let mut depth = 0usize;
            let mut a = n.parent;
            let mut inside = false;
            loop {
                if a == root {
                    inside = true;
                    break;
                }
                if a == 0 {
                    break;
                }
                let an = &self.nodes[a as usize];
                if an.flags & DEAD != 0 || (!q.hidden && an.flags & HIDDEN != 0) || names.dir_excluded(self.name(a)) {
                    break;
                }
                depth += 1;
                a = an.parent;
            }
            if !inside || q.depth.is_some_and(|d| depth > d) {
                continue;
            }
            out.push(Hit { path: self.path_of(i), inner: None, is_dir, size: n.size, modified: to_time(n.mtime), snippet: None });
        }
        (files, dirs)
    }

    // ───────────────────────────── saved copy ─────────────────────────────

    fn save(&self, path: &Path) -> io::Result<()> {
        let mut buf = Vec::with_capacity(self.nodes.len() * 27 + self.names.len() + 64);
        buf.extend_from_slice(b"QKIDX\x01");
        let root = self.root.to_string_lossy();
        buf.extend_from_slice(&(root.len() as u32).to_le_bytes());
        buf.extend_from_slice(root.as_bytes());
        buf.extend_from_slice(&(self.names.len() as u32).to_le_bytes());
        buf.extend_from_slice(self.names.as_bytes());
        buf.extend_from_slice(&(self.nodes.len() as u32).to_le_bytes());
        for n in &self.nodes {
            buf.extend_from_slice(&n.parent.to_le_bytes());
            buf.extend_from_slice(&n.name_off.to_le_bytes());
            buf.extend_from_slice(&n.name_len.to_le_bytes());
            buf.push(n.flags);
            buf.extend_from_slice(&n.size.to_le_bytes());
            buf.extend_from_slice(&n.mtime.to_le_bytes());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&buf)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    }

    fn load(path: &Path, root: &Path) -> io::Result<VolData> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "bad index file");
        let mut data = Vec::new();
        fs::File::open(path)?.read_to_end(&mut data)?;
        let mut at = 0usize;
        let mut take = |n: usize| -> io::Result<&[u8]> {
            let s = data.get(at..at + n).ok_or_else(bad)?;
            at += n;
            Ok(s)
        };
        if take(6)? != b"QKIDX\x01" {
            return Err(bad());
        }
        let u32_of = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let rl = u32_of(take(4)?) as usize;
        let saved_root = String::from_utf8(take(rl)?.to_vec()).map_err(|_| bad())?;
        if key_of(Path::new(&saved_root)) != key_of(root) {
            return Err(bad());
        }
        let nl = u32_of(take(4)?) as usize;
        let names = String::from_utf8(take(nl)?.to_vec()).map_err(|_| bad())?;
        let count = u32_of(take(4)?) as usize;
        let mut v = VolData { root: root.to_path_buf(), names, ..Default::default() };
        v.nodes.reserve(count);
        for _ in 0..count {
            let b = take(27)?;
            v.nodes.push(Node {
                parent: u32_of(&b[0..4]),
                name_off: u32_of(&b[4..8]),
                name_len: u16::from_le_bytes([b[8], b[9]]),
                flags: b[10],
                size: u64::from_le_bytes(b[11..19].try_into().unwrap()),
                mtime: i64::from_le_bytes(b[19..27].try_into().unwrap()),
            });
        }
        if v.nodes.is_empty() {
            return Err(bad());
        }
        // folder keys: parents always come before their children
        let mut keys: Vec<Option<String>> = vec![None; v.nodes.len()];
        keys[0] = Some(key_of(root));
        v.children.insert(0, Vec::new());
        v.dirs.insert(key_of(root), 0);
        for i in 1..v.nodes.len() {
            let n = v.nodes[i];
            let end = n.name_off as usize + n.name_len as usize;
            if n.parent as usize >= i || end > v.names.len() || !v.names.is_char_boundary(n.name_off as usize) || !v.names.is_char_boundary(end) {
                return Err(bad());
            }
            if n.flags & DEAD != 0 {
                continue;
            }
            let Some(pk) = keys[n.parent as usize].clone() else { continue };
            v.alive += 1;
            v.children.entry(n.parent).or_default().push(i as u32);
            if n.flags & DIR != 0 && n.flags & LINK == 0 {
                let k = child_key(&pk, &v.names[n.name_off as usize..end]);
                v.dirs.insert(k.clone(), i as u32);
                v.children.entry(i as u32).or_default();
                keys[i] = Some(k);
            }
        }
        Ok(v)
    }
}

// ───────────────────────────── the live index ─────────────────────────────

struct Volume {
    root: PathBuf,
    data: RwLock<VolData>,
    /// Loaded from the saved file and not yet re-read: hits are checked on disk.
    stale: AtomicBool,
    ready: AtomicBool,
    /// Paths reported changed since the last pass.
    pending: Mutex<HashSet<PathBuf>>,
    rescan: AtomicBool,
}

struct Running {
    stop: Arc<AtomicBool>,
}

struct Index {
    volumes: RwLock<Vec<Arc<Volume>>>,
    running: Mutex<Option<Running>>,
    scanning: AtomicU64,
}

static INDEX: LazyLock<Index> = LazyLock::new(|| Index { volumes: RwLock::new(Vec::new()), running: Mutex::new(None), scanning: AtomicU64::new(0) });

/// State of the index for the settings page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub enabled: bool,
    /// Entries known on all drives.
    pub items: u64,
    /// Drives being read right now.
    pub scanning: u64,
    pub drives: usize,
}

pub fn status() -> Status {
    let enabled = INDEX.running.lock().unwrap().is_some();
    let vols = INDEX.volumes.read().unwrap();
    Status {
        enabled,
        items: vols.iter().filter(|v| v.ready.load(Ordering::Relaxed)).map(|v| v.data.read().unwrap().len()).sum(),
        scanning: INDEX.scanning.load(Ordering::Relaxed),
        drives: vols.len(),
    }
}

fn cache_file(root: &Path) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let letter: String = root.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if letter.is_empty() {
        return None;
    }
    Some(PathBuf::from(base).join("Another Commander").join("index").join(format!("{letter}.bin")))
}

/// Turn the index on or off; cheap when nothing changes.
pub fn set_enabled(on: bool) {
    let mut running = INDEX.running.lock().unwrap();
    match (on, running.is_some()) {
        (true, false) => {
            let stop = Arc::new(AtomicBool::new(false));
            let s = stop.clone();
            let _ = thread::Builder::new().name("ac-index".into()).spawn(move || manage(s));
            *running = Some(Running { stop });
        }
        (false, true) => {
            if let Some(r) = running.take() {
                r.stop.store(true, Ordering::Relaxed);
            }
            INDEX.volumes.write().unwrap().clear();
        }
        _ => {}
    }
}

fn fixed_drives() -> Vec<PathBuf> {
    if cfg!(windows) {
        crate::drives::roots(crate::drives::mask())
            .into_iter()
            .filter(|r| crate::drives::kind(r) == crate::drives::DriveKind::Fixed)
            .collect()
    } else {
        Vec::new()
    }
}

fn readers() -> usize {
    thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8)
}

/// The index thread: loads saved copies, watches the drives and keeps them current.
fn manage(stop: Arc<AtomicBool>) {
    let mut vols = Vec::new();
    for root in fixed_drives() {
        let vol = Arc::new(Volume {
            root: root.clone(),
            data: RwLock::new(VolData::new(&root)),
            stale: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            pending: Mutex::new(HashSet::new()),
            rescan: AtomicBool::new(true),
        });
        if let Some(saved) = cache_file(&root).and_then(|f| VolData::load(&f, &root).ok()) {
            *vol.data.write().unwrap() = saved;
            vol.stale.store(true, Ordering::Relaxed);
            vol.ready.store(true, Ordering::Relaxed);
        }
        vols.push(vol);
    }
    if stop.load(Ordering::Relaxed) {
        return;
    }
    *INDEX.volumes.write().unwrap() = vols.clone();

    // watchers live as long as this thread
    let mut watchers = Vec::new();
    for vol in &vols {
        let v = vol.clone();
        let w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
            Ok(ev) if matches!(ev.kind, notify::EventKind::Access(_)) => {}
            Ok(ev) if !ev.need_rescan() => {
                let mut p = v.pending.lock().unwrap();
                if p.len() > 200_000 {
                    v.rescan.store(true, Ordering::Relaxed);
                } else {
                    p.extend(ev.paths);
                }
            }
            _ => v.rescan.store(true, Ordering::Relaxed),
        });
        if let Ok(mut w) = w {
            use notify::Watcher as _;
            if w.watch(&vol.root, notify::RecursiveMode::Recursive).is_ok() {
                watchers.push(w);
            }
        }
    }

    let mut last_full: HashMap<PathBuf, Instant> = HashMap::new();
    let mut last_save: HashMap<PathBuf, Instant> = HashMap::new();
    let mut dirty: HashSet<PathBuf> = HashSet::new();
    while !stop.load(Ordering::Relaxed) {
        for vol in &vols {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let due = last_full.get(&vol.root).is_none_or(|t| t.elapsed() > Duration::from_secs(300));
            if vol.rescan.load(Ordering::Relaxed) && due {
                vol.rescan.store(false, Ordering::Relaxed);
                INDEX.scanning.fetch_add(1, Ordering::Relaxed);
                let fresh = VolData::scan(&vol.root, readers(), &stop);
                INDEX.scanning.fetch_sub(1, Ordering::Relaxed);
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                *vol.data.write().unwrap() = fresh;
                vol.stale.store(false, Ordering::Relaxed);
                vol.ready.store(true, Ordering::Relaxed);
                last_full.insert(vol.root.clone(), Instant::now());
                dirty.insert(vol.root.clone());
            }
            // changes reported meanwhile (also during a full read) go in now
            let paths: Vec<PathBuf> = std::mem::take(&mut *vol.pending.lock().unwrap()).into_iter().collect();
            if !paths.is_empty() {
                let mut dirs: HashSet<PathBuf> = HashSet::new();
                for p in paths {
                    dirs.insert(p.parent().map(Path::to_path_buf).unwrap_or(p));
                }
                let mut data = vol.data.write().unwrap();
                for d in dirs {
                    data.refresh(&d);
                }
                dirty.insert(vol.root.clone());
            }
            let save_due = last_save.get(&vol.root).is_none_or(|t| t.elapsed() > Duration::from_secs(600));
            if save_due && dirty.remove(&vol.root) && !vol.stale.load(Ordering::Relaxed) {
                if let Some(f) = cache_file(&vol.root) {
                    let _ = vol.data.read().unwrap().save(&f);
                }
                last_save.insert(vol.root.clone(), Instant::now());
            }
        }
        thread::sleep(Duration::from_millis(500));
    }
    drop(watchers);
}

/// The indexed drive and folder key of every start folder of `q`, when the index can
/// answer it: no text inside files, no archives, every folder on an indexed drive.
fn targets(q: &Query) -> Option<Vec<(Arc<Volume>, String)>> {
    if q.text.is_some() || q.archives {
        return None;
    }
    let vols = INDEX.volumes.read().unwrap().clone();
    let mut targets = Vec::new();
    for r in &q.roots {
        let key = key_of(r);
        let vol = vols.iter().find(|v| v.ready.load(Ordering::Relaxed) && v.data.read().unwrap().dirs.contains_key(&key))?;
        targets.push((vol.clone(), key));
    }
    (!targets.is_empty()).then_some(targets)
}

/// Whether [`search`] can answer `q`.
pub fn ready_for(q: &Query) -> bool {
    targets(q).is_some()
}

/// Answer a search from the index. `None` — walk the disk instead.
pub(crate) fn search(q: &Query, names: &NameMatcher, cancel: &AtomicBool) -> Option<(Vec<Hit>, u64, u64)> {
    let targets = targets(q)?;
    let (mut hits, mut files, mut dirs) = (Vec::new(), 0, 0);
    for (vol, key) in targets {
        let data = vol.data.read().unwrap();
        let Some(&root) = data.dirs.get(&key) else { return None };
        let mut found = Vec::new();
        let (f, d) = data.query(root, q, names, cancel, &mut found);
        drop(data);
        if vol.stale.load(Ordering::Relaxed) {
            // saved before this start: drop what is no longer there
            found.retain(|h| fs::symlink_metadata(&h.path).is_ok());
        }
        hits.extend(found);
        files += f;
        dirs += d;
    }
    hits.sort_by_cached_key(|h| h.path.to_string_lossy().to_lowercase());
    Some((hits, files, dirs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::Kinds;

    fn query(roots: Vec<PathBuf>) -> Query {
        Query {
            roots,
            mask: String::new(),
            mask_regex: false,
            mask_case: false,
            depth: None,
            kinds: Kinds::All,
            hidden: true,
            archives: false,
            text: None,
            size: None,
            newer_than: None,
            older_than: None,
        }
    }

    fn find(v: &VolData, root: &Path, f: impl FnOnce(&mut Query)) -> Vec<String> {
        let mut q = query(vec![root.to_path_buf()]);
        f(&mut q);
        let names = NameMatcher::new(&q.mask, q.mask_regex, q.mask_case).unwrap();
        let r = v.dirs[&key_of(root)];
        let mut out = Vec::new();
        v.query(r, &q, &names, &AtomicBool::new(false), &mut out);
        let mut n: Vec<String> = out.iter().map(|h| h.name()).collect();
        n.sort();
        n
    }

    fn tree(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quokka-index-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub/deep")).unwrap();
        fs::create_dir_all(dir.join("skip")).unwrap();
        fs::create_dir_all(dir.join(".hidden")).unwrap();
        fs::write(dir.join("a.txt"), "1").unwrap();
        fs::write(dir.join("b.log"), "22").unwrap();
        fs::write(dir.join("sub/c.txt"), vec![b'x'; 5000]).unwrap();
        fs::write(dir.join("sub/deep/d.txt"), "d").unwrap();
        fs::write(dir.join("skip/e.txt"), "e").unwrap();
        fs::write(dir.join(".hidden/f.txt"), "f").unwrap();
        dir
    }

    #[test]
    fn scan_and_query_like_the_walk() {
        let dir = tree("scan");
        let v = VolData::scan(&dir, 3, &AtomicBool::new(false));
        assert_eq!(v.len(), 10);
        assert_eq!(find(&v, &dir, |q| q.mask = "*.txt".into()), ["a.txt", "c.txt", "d.txt", "e.txt", "f.txt"]);
        assert_eq!(find(&v, &dir, |q| q.mask = "*.txt | skip\\".into()), ["a.txt", "c.txt", "d.txt", "f.txt"]);
        assert_eq!(find(&v, &dir, |q| {
            q.mask = "*.txt".into();
            q.hidden = false;
        }), ["a.txt", "c.txt", "d.txt", "e.txt"]);
        assert_eq!(find(&v, &dir, |q| {
            q.mask = "*.txt".into();
            q.depth = Some(0);
        }), ["a.txt"]);
        assert_eq!(find(&v, &dir, |q| {
            q.mask = "*.txt".into();
            q.depth = Some(1);
        }), ["a.txt", "c.txt", "e.txt", "f.txt"]);
        assert_eq!(find(&v, &dir, |q| q.kinds = Kinds::Dirs), [".hidden", "deep", "skip", "sub"]);
        assert_eq!(find(&v, &dir.join("sub"), |_| {}), ["c.txt", "d.txt", "deep"]);
        assert_eq!(find(&v, &dir, |q| q.size = Some((crate::search::SizeCmp::Greater, 4, 1024))), ["c.txt"]);
        let full = find(&v, &dir, |q| q.mask = "D.TXT".into());
        assert_eq!(full, ["d.txt"], "case-insensitive by default");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_follows_changes() {
        let dir = tree("refresh");
        let mut v = VolData::scan(&dir, 2, &AtomicBool::new(false));
        fs::remove_dir_all(dir.join("sub")).unwrap();
        fs::create_dir_all(dir.join("new/inner")).unwrap();
        fs::write(dir.join("new/inner/g.txt"), "g").unwrap();
        fs::write(dir.join("a.txt"), "longer now").unwrap();
        // a change deep inside a new folder: the nearest known folder is re-read
        v.refresh(&dir.join("new/inner"));
        assert_eq!(find(&v, &dir, |q| q.mask = "*.txt | .hidden\\ skip\\".into()), ["a.txt", "g.txt"]);
        assert!(!v.dirs.contains_key(&key_of(&dir.join("sub/deep"))), "removed folders leave the lookup");
        let a = find(&v, &dir, |q| q.size = Some((crate::search::SizeCmp::Greater, 5, 1)));
        assert_eq!(a, ["a.txt"], "size updated");
        assert_eq!(v.len(), 9, "four entries of sub/ gone, three of new/ added");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_copy_round_trips() {
        let dir = tree("save");
        let mut v = VolData::scan(&dir, 2, &AtomicBool::new(false));
        fs::remove_file(dir.join("b.log")).unwrap();
        v.refresh(&dir.join("b.log"));
        let file = dir.with_extension("bin");
        v.save(&file).unwrap();
        let w = VolData::load(&file, &dir).unwrap();
        assert_eq!(w.len(), v.len());
        assert_eq!(find(&w, &dir, |_| {}), find(&v, &dir, |_| {}));
        assert!(VolData::load(&file, &dir.join("sub")).is_err(), "another root is refused");
        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keys() {
        assert_eq!(key_of(Path::new("C:\\")), "c:\\");
        assert_eq!(key_of(Path::new("C:")), "c:\\");
        assert_eq!(key_of(Path::new("C:\\Users\\")), "c:\\users");
        assert_eq!(key_of(Path::new("c:/Users/Me")), "c:\\users\\me");
        assert_eq!(child_key("c:\\", "Users"), "c:\\users");
        assert_eq!(child_key("c:\\users", "Me"), "c:\\users\\me");
    }
}
