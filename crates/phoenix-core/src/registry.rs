//! Thin helpers over `windows-registry` that honor `RegistryLocation` views.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Registry::{HKEY, RegQueryInfoKeyW};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, Type};

use crate::date::Date;
use crate::env::{Hive, RegistryLocation, RegistryView};
use crate::paths;

fn hive(location: &RegistryLocation) -> &'static Key {
    match location.hive {
        Hive::LocalMachine => LOCAL_MACHINE,
        Hive::CurrentUser => CURRENT_USER,
    }
}

pub(crate) fn open(location: &RegistryLocation) -> Option<Key> {
    let mut options = hive(location).options();
    options.read();
    match location.view {
        RegistryView::Native => options.wow64_64(),
        RegistryView::Wow32 => options.wow64_32(),
    };
    options.open(&location.path).ok()
}

pub(crate) fn exists(location: &RegistryLocation) -> bool {
    open(location).is_some()
}

pub(crate) fn subkey_names(key: &Key) -> Vec<String> {
    key.keys().map(Iterator::collect).unwrap_or_default()
}

/// A non-empty, trimmed string value (`REG_SZ` or `REG_EXPAND_SZ`, the latter expanded).
pub(crate) fn string(key: &Key, name: &str) -> Option<String> {
    let value = key.get_string(name).ok()?;
    let value = match key.get_type(name).ok()? {
        Type::ExpandString => paths::expand_env(&value),
        _ => value,
    };
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

pub(crate) fn u32(key: &Key, name: &str) -> Option<u32> {
    key.get_u32(name).ok()
}

/// String data of every value, for explicit-reference checks.
pub(crate) fn string_values(key: &Key) -> Vec<String> {
    let Ok(values) = key.values() else {
        return Vec::new();
    };
    values.filter_map(|(name, _)| string(key, &name)).collect()
}

pub(crate) fn last_write_date(key: &Key) -> Option<Date> {
    let mut time = FILETIME::default();
    // SAFETY: the handle is owned by `key`; only the last-write out-parameter is requested.
    let status = unsafe {
        RegQueryInfoKeyW(
            HKEY(key.as_raw()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(&mut time),
        )
    };
    status.is_ok().then_some(())?;
    Date::from_file_time(time)
}
