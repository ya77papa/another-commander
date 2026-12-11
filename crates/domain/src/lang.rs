//! Interface language. One process-wide setting read by the [`tr!`](crate::tr) and
//! [`trf!`](crate::trf) macros, so every crate can pick the right text without
//! threading the language through every call.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Ru,
    En,
    Uk,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Uk, Lang::En, Lang::Ru];

    /// Key stored in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
            Lang::Uk => "uk",
        }
    }

    pub fn from_key(s: &str) -> Option<Lang> {
        match s {
            "ru" => Some(Lang::Ru),
            "en" => Some(Lang::En),
            "uk" => Some(Lang::Uk),
            _ => None,
        }
    }

    /// Name of the language in that language, for the settings list.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Ru => "Русский",
            Lang::En => "English",
            Lang::Uk => "Українська",
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn get() -> Lang {
    match current() {
        1 => Lang::En,
        2 => Lang::Uk,
        _ => Lang::Ru,
    }
}

/// `Lang as u8` of the current interface language.
#[inline]
pub fn current() -> u8 {
    CURRENT.load(Ordering::Relaxed)
}

#[inline]
pub fn is_en() -> bool {
    current() == Lang::En as u8
}

#[inline]
pub fn is_uk() -> bool {
    current() == Lang::Uk as u8
}

/// `tr!("Русский", "English", "Українська")` — the literal for the current interface
/// language.
#[macro_export]
macro_rules! tr {
    ($ru:literal, $en:literal, $uk:literal $(,)?) => {
        match $crate::lang::current() {
            1 => $en,
            2 => $uk,
            _ => $ru,
        }
    };
}

/// `trf!("Скопировано {n}", "Copied {n}", "Скопійовано {n}", ...)` — `format!` with the
/// format string for the current interface language. All strings must use the same
/// arguments.
#[macro_export]
macro_rules! trf {
    ($ru:literal, $en:literal, $uk:literal $(, $($arg:tt)*)?) => {
        match $crate::lang::current() {
            1 => ::std::format!($en $(, $($arg)*)?),
            2 => ::std::format!($uk $(, $($arg)*)?),
            _ => ::std::format!($ru $(, $($arg)*)?),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    // `set` is not called here: the language is process-wide and other tests rely on
    // the Russian default
    #[test]
    fn keys_round_trip() {
        for l in Lang::ALL {
            assert_eq!(Lang::from_key(l.key()), Some(l));
            assert!(!l.native_name().is_empty());
        }
        assert_eq!(Lang::from_key("de"), None);
        assert_eq!(Lang::from_key("EN"), None, "keys are exact");
        assert_eq!(Lang::default(), Lang::Ru);
        assert_eq!(get(), Lang::Ru);
        assert_eq!(tr!("да", "yes", "так"), "да");
        assert_eq!(trf!("{} из {}", "{} of {}", "{} з {}", 1, 2), "1 из 2");
    }
}
