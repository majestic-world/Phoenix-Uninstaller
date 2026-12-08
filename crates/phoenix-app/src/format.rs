//! pt-BR formatting for sizes, dates and counts.

use phoenix_core::date::Date;

const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];

/// Binary units with one decimal and a decimal comma: `175,9 GB`.
pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while unit + 1 < UNITS.len() && (value * 10.0).round() / 10.0 >= 1024.0 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit]).replacen('.', ",", 1)
}

/// `dd/mm/aaaa`.
pub fn format_date(date: Date) -> String {
    format!("{:02}/{:02}/{}", date.day(), date.month(), date.year())
}

/// Formats a known value, or shows `—` for an unknown one.
pub fn or_dash<T>(value: Option<T>, format: impl Fn(T) -> String) -> String {
    value.map_or_else(|| "—".to_owned(), format)
}

/// `1 programa`, `2 programas`: the quantity followed by the inflected noun phrase.
pub fn plural(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}
