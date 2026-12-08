use phoenix_app::format::{format_date, format_size, or_dash};
use phoenix_core::date::Date;

#[test]
fn sizes_use_binary_units_and_a_decimal_comma() {
    assert_eq!(format_size(0), "0 B");
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(1536), "1,5 KB");
    assert_eq!(format_size(5 * 1024 * 1024), "5,0 MB");
    assert_eq!(format_size(188_871_237_222), "175,9 GB");
    assert_eq!(format_size(3 * 1024u64.pow(4)), "3,0 TB");
}

#[test]
fn dates_are_day_month_year() {
    assert_eq!(format_date(Date::new(2026, 11, 3).unwrap()), "03/11/2026");
}

#[test]
fn unknown_values_show_a_dash() {
    assert_eq!(or_dash(None::<u64>, format_size), "—");
    assert_eq!(or_dash(Some(2048u64), format_size), "2,0 KB");
}
