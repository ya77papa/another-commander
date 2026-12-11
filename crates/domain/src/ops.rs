//! What a background file operation should do, independent of how it is carried out.

use crate::trf;
use crate::format::items_text;
use crate::imgconv::ConvertOptions;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub enum OpSpec {
    Copy { sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool },
    Move { sources: Vec<PathBuf>, dest: PathBuf, overwrite: bool },
    Delete { sources: Vec<PathBuf> },
    Recycle { sources: Vec<PathBuf> },
    /// Restore items sent to the Recycle Bin (by their original paths).
    Restore { originals: Vec<PathBuf> },
    /// Undo of a move: put each `(current, original)` item back at its original path.
    MoveBack { pairs: Vec<(PathBuf, PathBuf)> },
    Zip { sources: Vec<PathBuf>, dest: PathBuf },
    Unzip { archive: PathBuf, dest: PathBuf, overwrite: bool },
    /// Convert images (folders are searched recursively). With `dest` the results go
    /// there, keeping the folder structure below each selected folder; without it each
    /// result is written next to its source.
    ConvertImages { sources: Vec<PathBuf>, dest: Option<PathBuf>, options: ConvertOptions },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpKind {
    Copy,
    Move,
    Delete,
    Archive,
    Convert,
}

fn what(sources: &[PathBuf]) -> String {
    match sources {
        [one] => format!("«{}»", file_name(one)),
        _ => items_text(sources.len() as u64),
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

fn folder(p: &Path) -> String {
    let s = file_name(p);
    if s.is_empty() {
        p.display().to_string()
    } else {
        s
    }
}

impl OpSpec {
    pub fn title(&self) -> String {
        match self {
            OpSpec::Copy { sources, dest, .. } => trf!("Копирование {} в «{}»", "Copying {} to “{}”", "Копіювання {} до «{}»", what(sources), folder(dest)),
            OpSpec::Move { sources, dest, .. } => trf!("Перемещение {} в «{}»", "Moving {} to “{}”", "Переміщення {} до «{}»", what(sources), folder(dest)),
            OpSpec::Delete { sources } => trf!("Удаление {}", "Deleting {}", "Видалення {}", what(sources)),
            OpSpec::Recycle { sources } => trf!("В корзину: {}", "To Recycle Bin: {}", "До кошика: {}", what(sources)),
            OpSpec::Restore { originals } => trf!("Восстановление {} из корзины", "Restoring {} from Recycle Bin", "Відновлення {} з кошика", what(originals)),
            OpSpec::MoveBack { pairs } => {
                let originals: Vec<PathBuf> = pairs.iter().map(|(_, o)| o.clone()).collect();
                trf!("Отмена перемещения {}", "Undoing move of {}", "Скасування переміщення {}", what(&originals))
            }
            OpSpec::Zip { sources, dest } => trf!("Архивация {} в «{}»", "Zipping {} to “{}”", "Архівування {} до «{}»", what(sources), file_name(dest)),
            OpSpec::Unzip { archive, dest, .. } => trf!("Распаковка «{}» в «{}»", "Extracting “{}” to “{}”", "Розпакування «{}» до «{}»", file_name(archive), folder(dest)),
            OpSpec::ConvertImages { sources, dest: Some(dest), options } => {
                trf!("Конвертация {} в {} → «{}»", "Converting {} to {} → “{}”", "Конвертування {} у {} → «{}»", what(sources), options.describe(), folder(dest))
            }
            OpSpec::ConvertImages { sources, dest: None, options } => {
                trf!("Конвертация {} в {}", "Converting {} to {}", "Конвертування {} у {}", what(sources), options.describe())
            }
        }
    }

    pub fn kind(&self) -> OpKind {
        match self {
            OpSpec::Copy { .. } => OpKind::Copy,
            OpSpec::Move { .. } => OpKind::Move,
            OpSpec::Delete { .. } | OpSpec::Recycle { .. } => OpKind::Delete,
            OpSpec::Restore { .. } | OpSpec::MoveBack { .. } => OpKind::Move,
            OpSpec::Zip { .. } | OpSpec::Unzip { .. } => OpKind::Archive,
            OpSpec::ConvertImages { .. } => OpKind::Convert,
        }
    }

    /// Folders whose listing this operation can change: where the sources were and
    /// where the results go. Used to refresh only the affected tabs.
    pub fn touched_dirs(&self) -> Vec<PathBuf> {
        let parents = |v: &[PathBuf]| v.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect::<Vec<_>>();
        let mut out = match self {
            OpSpec::Copy { dest, .. } => vec![dest.clone()],
            OpSpec::Move { sources, dest, .. } => {
                let mut v = parents(sources);
                v.push(dest.clone());
                v
            }
            OpSpec::Delete { sources } | OpSpec::Recycle { sources } => parents(sources),
            OpSpec::Restore { originals } => parents(originals),
            OpSpec::MoveBack { pairs } => {
                let all: Vec<PathBuf> = pairs.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect();
                parents(&all)
            }
            OpSpec::Zip { dest, .. } => parents(std::slice::from_ref(dest)),
            OpSpec::Unzip { dest, .. } | OpSpec::ConvertImages { dest: Some(dest), .. } => vec![dest.clone()],
            // results land next to the files, inside the selected folders and their subfolders
            OpSpec::ConvertImages { sources, dest: None, .. } => {
                let mut v = parents(sources);
                v.extend(sources.iter().filter(|s| s.is_dir()).cloned());
                v
            }
        };
        // a destination that did not exist yet is created inside its parent
        let extra: Vec<PathBuf> = out.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
        out.extend(extra);
        out.sort();
        out.dedup();
        out
    }

    /// Every path this operation reads or writes (sources, destinations, archives).
    pub fn paths(&self) -> Vec<&Path> {
        let mut out: Vec<&Path> = Vec::new();
        match self {
            OpSpec::Copy { sources, dest, .. } | OpSpec::Move { sources, dest, .. } | OpSpec::Zip { sources, dest } => {
                out.extend(sources.iter().map(PathBuf::as_path));
                out.push(dest);
            }
            OpSpec::Delete { sources } | OpSpec::Recycle { sources } => out.extend(sources.iter().map(PathBuf::as_path)),
            OpSpec::Restore { originals } => out.extend(originals.iter().map(PathBuf::as_path)),
            OpSpec::MoveBack { pairs } => out.extend(pairs.iter().flat_map(|(a, b)| [a.as_path(), b.as_path()])),
            OpSpec::Unzip { archive, dest, .. } => out.extend([archive.as_path(), dest.as_path()]),
            OpSpec::ConvertImages { sources, dest, .. } => {
                out.extend(sources.iter().map(PathBuf::as_path));
                out.extend(dest.as_deref());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cover_sources_and_destination() {
        let spec = OpSpec::Copy { sources: vec![PathBuf::from("sftp://u@h/a.txt")], dest: PathBuf::from("C:/x"), overwrite: false };
        assert_eq!(spec.paths(), vec![Path::new("sftp://u@h/a.txt"), Path::new("C:/x")]);
    }

    #[test]
    fn touched_dirs_cover_sources_and_destination() {
        let spec = OpSpec::Move {
            sources: vec![PathBuf::from("/a/x.txt"), PathBuf::from("/a/y.txt")],
            dest: PathBuf::from("/b/new"),
            overwrite: false,
        };
        let dirs = spec.touched_dirs();
        assert!(dirs.contains(&PathBuf::from("/a")));
        assert!(dirs.contains(&PathBuf::from("/b/new")));
        assert!(dirs.contains(&PathBuf::from("/b")));
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn kinds() {
        let s = vec![p("/a/x")];
        assert_eq!(OpSpec::Copy { sources: s.clone(), dest: p("/b"), overwrite: false }.kind(), OpKind::Copy);
        assert_eq!(OpSpec::Move { sources: s.clone(), dest: p("/b"), overwrite: false }.kind(), OpKind::Move);
        assert_eq!(OpSpec::Recycle { sources: s.clone() }.kind(), OpKind::Delete);
        assert_eq!(OpSpec::Delete { sources: s.clone() }.kind(), OpKind::Delete);
        assert_eq!(OpSpec::Restore { originals: s.clone() }.kind(), OpKind::Move);
        assert_eq!(OpSpec::MoveBack { pairs: vec![(p("/b/x"), p("/a/x"))] }.kind(), OpKind::Move);
        assert_eq!(OpSpec::Zip { sources: s.clone(), dest: p("/b/x.zip") }.kind(), OpKind::Archive);
        assert_eq!(OpSpec::Unzip { archive: p("/b/x.zip"), dest: p("/c"), overwrite: false }.kind(), OpKind::Archive);
        assert_eq!(OpSpec::ConvertImages { sources: s, dest: None, options: ConvertOptions::default() }.kind(), OpKind::Convert);
    }

    #[test]
    fn titles_name_one_item_and_count_many() {
        let one = OpSpec::Copy { sources: vec![p("/a/x.txt")], dest: p("/b/dst"), overwrite: false };
        assert_eq!(one.title(), "Копирование «x.txt» в «dst»");
        let many = OpSpec::Delete { sources: vec![p("/a/1"), p("/a/2"), p("/a/3"), p("/a/4"), p("/a/5")] };
        assert_eq!(many.title(), "Удаление 5 элементов");
        let zip = OpSpec::Zip { sources: vec![p("/a/1"), p("/a/2")], dest: p("/b/out.zip") };
        assert_eq!(zip.title(), "Архивация 2 элемента в «out.zip»");
        let root = OpSpec::Move { sources: vec![p("/a/x")], dest: p("/"), overwrite: false };
        assert!(root.title().ends_with("в «/»"), "a root is shown by its path: {}", root.title());
    }

    #[test]
    fn touched_dirs_per_operation() {
        let del = OpSpec::Recycle { sources: vec![p("/a/x"), p("/a/y")] };
        assert_eq!(del.touched_dirs(), vec![p("/"), p("/a")]);
        let zip = OpSpec::Zip { sources: vec![p("/a/x")], dest: p("/b/out.zip") };
        assert!(zip.touched_dirs().contains(&p("/b")));
        assert!(!zip.touched_dirs().contains(&p("/a")), "sources are only read");
        let back = OpSpec::MoveBack { pairs: vec![(p("/b/x"), p("/a/x"))] };
        let dirs = back.touched_dirs();
        assert!(dirs.contains(&p("/a")) && dirs.contains(&p("/b")));
        let sorted = { let mut d = dirs.clone(); d.sort(); d.dedup(); d };
        assert_eq!(dirs, sorted, "sorted and without duplicates");
    }

    #[test]
    fn paths_of_unzip_and_move_back() {
        let unzip = OpSpec::Unzip { archive: p("/a/x.zip"), dest: p("/b"), overwrite: true };
        assert_eq!(unzip.paths(), vec![Path::new("/a/x.zip"), Path::new("/b")]);
        let back = OpSpec::MoveBack { pairs: vec![(p("/b/x"), p("/a/x")), (p("/b/y"), p("/a/y"))] };
        assert_eq!(back.paths().len(), 4);
        let conv = OpSpec::ConvertImages { sources: vec![p("/a/x.png")], dest: None, options: ConvertOptions::default() };
        assert_eq!(conv.paths(), vec![Path::new("/a/x.png")]);
    }
}
