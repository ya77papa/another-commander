//! Human-readable formatting of counts, sizes, dates and binary data.

use std::time::SystemTime;

/// Russian and Ukrainian plural form: 1 файл, 2 файла, 5 файлов.
pub fn plural<'a>(n: u64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    }
}

/// "5 элементов" / "5 items" / "5 елементів"
pub fn items_text(n: u64) -> String {
    match crate::lang::get() {
        crate::lang::Lang::En => format!("{n} {}", if n == 1 { "item" } else { "items" }),
        crate::lang::Lang::Uk => format!("{n} {}", plural(n, "елемент", "елементи", "елементів")),
        crate::lang::Lang::Ru => format!("{n} {}", plural(n, "элемент", "элемента", "элементов")),
    }
}

pub fn format_size(b: u64) -> String {
    let units: [&str; 5] =
        if crate::lang::is_en() { ["KB", "MB", "GB", "TB", "PB"] } else { ["КБ", "МБ", "ГБ", "ТБ", "ПБ"] }; // same in Ukrainian
    if b < 1024 {
        return if crate::lang::is_en() { format!("{b} B") } else { format!("{b} Б") };
    }
    let mut v = b as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v >= 100.0 {
        format!("{:.0} {}", v, units[i])
    } else if v >= 10.0 {
        format!("{:.1} {}", v, units[i])
    } else {
        format!("{:.2} {}", v, units[i])
    }
}

pub fn format_time(t: Option<SystemTime>) -> String {
    match t {
        Some(t) => chrono::DateTime::<chrono::Local>::from(t).format("%d.%m.%Y  %H:%M").to_string(),
        None => "—".into(),
    }
}

pub fn hex_dump(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 4);
    for (row, chunk) in data.chunks(16).enumerate() {
        out.push_str(&format!("{:08X}  ", row * 16));
        for i in 0..16 {
            match chunk.get(i) {
                Some(b) => out.push_str(&format!("{b:02X} ")),
                None => out.push_str("   "),
            }
            if i == 7 {
                out.push(' ');
            }
        }
        out.push(' ');
        for &b in chunk {
            out.push(if (0x20..0x7f).contains(&b) { b as char } else { '.' });
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_plural_forms() {
        let f = |n| plural(n, "файл", "файла", "файлов");
        for n in [1, 21, 101, 1001] {
            assert_eq!(f(n), "файл", "{n}");
        }
        for n in [2, 3, 4, 22, 34, 102] {
            assert_eq!(f(n), "файла", "{n}");
        }
        for n in [0, 5, 11, 12, 13, 14, 19, 20, 111, 112, 114] {
            assert_eq!(f(n), "файлов", "{n}");
        }
    }

    // the interface language defaults to Russian and no test in this crate changes it
    #[test]
    fn sizes_use_three_significant_digits() {
        assert_eq!(format_size(0), "0 Б");
        assert_eq!(format_size(1023), "1023 Б");
        assert_eq!(format_size(1024), "1.00 КБ");
        assert_eq!(format_size(1536), "1.50 КБ");
        assert_eq!(format_size(10 * 1024), "10.0 КБ");
        assert_eq!(format_size(100 * 1024), "100 КБ");
        assert_eq!(format_size(1024 * 1024), "1.00 МБ");
        assert_eq!(format_size(5 * 1024u64.pow(3)), "5.00 ГБ");
        assert_eq!(format_size(2 * 1024u64.pow(4)), "2.00 ТБ");
        assert_eq!(format_size(2048 * 1024u64.pow(5)), "2048 ПБ", "no unit past PB");
        assert_eq!(items_text(1), "1 элемент");
        assert_eq!(items_text(3), "3 элемента");
        assert_eq!(items_text(11), "11 элементов");
    }

    #[test]
    fn missing_time_is_a_dash() {
        assert_eq!(format_time(None), "—");
        assert!(!format_time(Some(SystemTime::now())).is_empty());
    }

    #[test]
    fn hex_dump_rows() {
        assert_eq!(hex_dump(&[]), "");
        let one = hex_dump(b"Hi\n");
        assert_eq!(one, format!("00000000  48 69 0A {}  Hi.\n", " ".repeat(3 * 13 + 1 - 1)));
        let data: Vec<u8> = (0u8..17).collect();
        let dump = hex_dump(&data);
        let lines: Vec<&str> = dump.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("00000000  00 01 02 03 04 05 06 07  08 09"));
        assert!(lines[1].starts_with("00000010  10 "));
        assert_eq!(lines[0].len(), lines[1].len() + 15, "short last row is padded up to the text column");
    }
}
