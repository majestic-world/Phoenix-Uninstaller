//! Thin helpers over `windows-registry` that honor `RegistryLocation` views.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, FILETIME};
use windows::Win32::System::Registry::{HKEY, RegQueryInfoKeyW};
use windows::core::Result as WindowsResult;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, Type};

use crate::date::Date;
use crate::env::{Hive, RegistryLocation, RegistryView};
use crate::paths;

/// Opens `location` in its view, for reading or for reading and writing.
pub(crate) fn open_with(location: &RegistryLocation, write: bool) -> WindowsResult<Key> {
    let hive = match location.hive {
        Hive::LocalMachine => LOCAL_MACHINE,
        Hive::CurrentUser => CURRENT_USER,
    };
    let mut options = hive.options();
    options.read();
    if write {
        options.write();
    }
    match location.view {
        RegistryView::Native => options.wow64_64(),
        RegistryView::Wow32 => options.wow64_32(),
    };
    options.open(&location.path)
}

pub(crate) fn open(location: &RegistryLocation) -> Option<Key> {
    open_with(location, false).ok()
}

/// Whether the key exists. A key that cannot be read (access denied, ...) counts
/// as existing: an unreadable uninstall entry must never pass for a removed one.
pub(crate) fn exists(location: &RegistryLocation) -> bool {
    match open_with(location, false) {
        Ok(_) => true,
        Err(error) => error.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
    }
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
