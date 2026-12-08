use phoenix_app::model::{DateFilter, ProgramList, SizeFilter, SortOrder};
use phoenix_core::date::Date;
use phoenix_core::env::{Hive, RegistryLocation, RegistryView};
use phoenix_core::inventory::{InstalledProgram, ProgramId, Size, SizeSource, UninstallCommand};

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

fn today() -> Date {
    Date::new(2026, 12, 8).unwrap()
}

fn program(name: &str, bytes: Option<u64>, date: Option<(i32, u8, u8)>) -> InstalledProgram {
    let key = RegistryLocation::new(
        Hive::LocalMachine,
        RegistryView::Native,
        format!(r"Uninstall\{name}"),
    );
    InstalledProgram {
        id: ProgramId::new(name),
        name: name.to_owned(),
        publisher: None,
        version: None,
        install_location: None,
        install_date: date.and_then(|(y, m, d)| Date::new(y, m, d)),
        size: bytes.map(|bytes| Size {
            bytes,
            source: SizeSource::Estimated,
        }),
        icon: None,
        uninstaller: UninstallCommand::Missing {
            command_line: String::new(),
        },
        registry_key: key,
    }
}

fn sample() -> ProgramList {
    ProgramList::new(
        vec![
            program("Steam", Some(4 * GB), Some((2026, 10, 8))),
            program("God of War", Some(64 * GB), Some((2026, 11, 15))),
            program("7-Zip", Some(5 * MB), Some((2025, 1, 2))),
            program("Atomic Chat", Some(674 * MB), Some((2026, 12, 7))),
            program("Mystery", None, None),
            program("Bun", Some(100 * MB), Some((2026, 12, 8))),
        ],
        today(),
    )
}

fn visible(list: &ProgramList) -> Vec<&str> {
    list.visible().map(|p| p.name.as_str()).collect()
}

#[test]
fn defaults_to_largest_first_with_unknown_sizes_last() {
    let list = sample();

    assert_eq!(list.sort(), SortOrder::Size);
    assert_eq!(
        visible(&list),
        [
            "God of War",
            "Steam",
            "Atomic Chat",
            "Bun",
            "7-Zip",
            "Mystery"
        ]
    );
}

#[test]
fn sorts_by_name_and_by_newest_install_date() {
    let mut list = sample();

    list.set_sort(SortOrder::Name);
    assert_eq!(
        visible(&list),
        [
            "7-Zip",
            "Atomic Chat",
            "Bun",
            "God of War",
            "Mystery",
            "Steam"
        ]
    );

    list.set_sort(SortOrder::InstallDate);
    assert_eq!(
        visible(&list),
        [
            "Bun",
            "Atomic Chat",
            "God of War",
            "Steam",
            "7-Zip",
            "Mystery"
        ]
    );
}

#[test]
fn search_matches_names_case_insensitively() {
    let mut list = sample();

    list.set_search("  oF w ");

    assert_eq!(visible(&list), ["God of War"]);
}

#[test]
fn size_bands_exclude_unknown_sizes() {
    let mut list = sample();

    list.set_size_filter(SizeFilter::Under100Mb);
    assert_eq!(visible(&list), ["7-Zip"]);
    list.set_size_filter(SizeFilter::From100MbTo1Gb);
    assert_eq!(visible(&list), ["Atomic Chat", "Bun"]);
    list.set_size_filter(SizeFilter::From1To10Gb);
    assert_eq!(visible(&list), ["Steam"]);
    list.set_size_filter(SizeFilter::Over10Gb);
    assert_eq!(visible(&list), ["God of War"]);
    list.set_size_filter(SizeFilter::Any);
    assert!(visible(&list).contains(&"Mystery"));
}

#[test]
fn date_bands_exclude_unknown_dates() {
    let mut list = sample();

    list.set_date_filter(DateFilter::Last7Days);
    assert_eq!(visible(&list), ["Atomic Chat", "Bun"]);
    list.set_date_filter(DateFilter::Last30Days);
    assert_eq!(visible(&list), ["God of War", "Atomic Chat", "Bun"]);
    list.set_date_filter(DateFilter::Last6Months);
    assert_eq!(
        visible(&list),
        ["God of War", "Steam", "Atomic Chat", "Bun"]
    );
    list.set_date_filter(DateFilter::OverOneYear);
    assert_eq!(visible(&list), ["7-Zip"]);
}

#[test]
fn search_and_filters_combine() {
    let mut list = sample();

    list.set_date_filter(DateFilter::Last30Days);
    list.set_size_filter(SizeFilter::From100MbTo1Gb);
    list.set_search("a");

    assert_eq!(visible(&list), ["Atomic Chat"]);
}

#[test]
fn selection_survives_search_and_filters() {
    let mut list = sample();
    list.toggle(&ProgramId::new("Steam"));
    list.toggle(&ProgramId::new("Bun"));

    list.set_search("god");

    assert_eq!(list.selected_count(), 2);
    let selected: Vec<&str> = list.selected().map(|p| p.name.as_str()).collect();
    assert_eq!(selected, ["Steam", "Bun"]);
    assert!(list.is_selected(&ProgramId::new("Steam")));

    list.toggle(&ProgramId::new("Steam"));
    assert_eq!(list.selected_count(), 1);
}

#[test]
fn reloading_keeps_selection_only_for_programs_still_installed() {
    let mut list = sample();
    list.toggle(&ProgramId::new("Steam"));
    list.toggle(&ProgramId::new("Bun"));

    list.set_programs(vec![program("Steam", Some(GB), None)], today());

    assert_eq!(list.selected_count(), 1);
}

#[test]
fn uninstall_is_only_possible_with_a_selection() {
    let mut list = sample();
    assert!(!list.can_uninstall());
    assert_eq!(list.uninstall_label(), "Desinstalar");

    list.toggle(&ProgramId::new("Steam"));
    assert!(list.can_uninstall());
    assert_eq!(list.uninstall_label(), "Desinstalar (1)");
}

#[test]
fn count_label_is_inflected_by_quantity() {
    let mut list = sample();
    assert_eq!(list.count_label(), "6 programas encontrados");

    list.set_search("steam");
    assert_eq!(list.count_label(), "1 programa encontrado");

    list.set_search("nothing matches");
    assert_eq!(list.count_label(), "Nenhum programa encontrado");
}

#[test]
fn recent_lists_the_three_newest_with_relative_dates() {
    let list = sample();

    let recent: Vec<(&str, String)> = list
        .recent()
        .map(|(p, label)| (p.name.as_str(), label))
        .collect();

    assert_eq!(
        recent,
        [
            ("Bun", "Hoje".to_owned()),
            ("Atomic Chat", "Ontem".to_owned()),
            ("God of War", "23 dias atrás".to_owned())
        ]
    );
}

#[test]
fn band_limits_belong_to_the_band_that_names_them() {
    let mut list = ProgramList::new(
        vec![
            program("Ten", Some(10 * GB), None),
            program("Hundred", Some(100 * MB), None),
        ],
        today(),
    );

    list.set_size_filter(SizeFilter::From1To10Gb);
    assert_eq!(visible(&list), ["Ten"]);
    list.set_size_filter(SizeFilter::Over10Gb);
    assert!(visible(&list).is_empty());
    list.set_size_filter(SizeFilter::From100MbTo1Gb);
    assert_eq!(visible(&list), ["Hundred"]);
}
