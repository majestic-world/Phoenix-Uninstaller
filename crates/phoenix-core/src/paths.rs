//! Path helpers: environment expansion and normalized comparison.

use std::ffi::OsString;
use std::fs::{DirEntry, Metadata};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::GetLongPathNameW;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::{HSTRING, PCWSTR};

/// Expands `%VAR%` references; returns the input unchanged on failure.
pub(crate) fn expand_env(value: &str) -> String {
    if !value.contains('%') {
        return value.to_owned();
    }
    let source: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the first call sizes the buffer, the second fills exactly that many units.
    unsafe {
        let needed = ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), None);
        if needed == 0 {
            return value.to_owned();
        }
        let mut buffer = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut buffer));
        if written == 0 || written > needed {
            return value.to_owned();
        }
        String::from_utf16_lossy(&buffer[..written as usize - 1])
    }
}

/// Removes surrounding quotes and a trailing separator from a registry path value.
pub(crate) fn clean(value: &str) -> PathBuf {
    let value = value.trim().trim_matches('"').trim();
    let trimmed = value.trim_end_matches(['\\', '/']);
    // Keep "C:\" intact: "C:" alone means "current directory on C:".
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        return PathBuf::from(format!("{trimmed}\\"));
    }
    PathBuf::from(trimmed)
}

/// Lowercase, backslash-separated, with `.` and `..` resolved, without `\\?\` prefix or
/// trailing separator.
pub(crate) fn normalize(path: &Path) -> String {
    let mut text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        text = stripped.to_owned();
    }
    let unc = text.starts_with(r"\\\\");
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split('\\') {
        match part {
            "." => {}
            ".." if parts.len() > 1 => {
                parts.pop();
            }
            ".." => {}
            "" if !parts.is_empty() => {}
            part => parts.push(part),
        }
    }
    let joined = parts.join("\\");
    if unc {
        format!(r"\{joined}")
    } else if joined.len() == 2 && joined.ends_with(':') {
        format!("{joined}\\")
    } else {
        joined
    }
}

/// Whether normalized `path` equals normalized `base` or lies below it.
pub(crate) fn is_within(path: &str, base: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('\\') || base.ends_with('\\'))
}

/// Whether normalized `path` is a drive root such as `c:\`.
pub(crate) fn is_drive_root(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() == 2 || (bytes.len() == 3 && bytes[2] == b'\\')) && bytes[1] == b':'
}

/// Where an existing item really is: short (8.3) names expanded and junctions
/// in its parent folders followed. The item itself is not resolved, since a
/// link is removed as a link. `None` when the item or its parent cannot be read.
pub(crate) fn real_location(path: &Path) -> Option<PathBuf> {
    let long = long_path(path)?;
    let parent = std::fs::canonicalize(long.parent()?).ok()?;
    Some(parent.join(long.file_name()?))
}

fn long_path(path: &Path) -> Option<PathBuf> {
    let short = HSTRING::from(path.as_os_str());
    // SAFETY: the first call sizes the buffer, the second fills at most that many units.
    unsafe {
        let needed = GetLongPathNameW(&short, None);
        if needed == 0 {
            return None;
        }
        let mut buffer = vec![0u16; needed as usize];
        let written = GetLongPathNameW(&short, Some(&mut buffer)) as usize;
        (written != 0 && written < buffer.len())
            .then(|| PathBuf::from(OsString::from_wide(&buffer[..written])))
    }
}

/// Whether the file or folder is a reparse point (junction, symlink, ...).
pub(crate) fn is_reparse_point(metadata: &Metadata) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// Whether the entry is a directory by its attributes. Unlike `Metadata::is_dir`,
/// this is also true for directory junctions and directory symlinks.
pub(crate) fn has_directory_attribute(metadata: &Metadata) -> bool {
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    metadata.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0
}

/// Total size of the files below `path`, never entering reparse points.
pub(crate) fn directory_size(path: &Path) -> u64 {
    walk_directory(path, |_, _| {}).0
}

/// Returns the byte count and whether any portion of the walk was unreadable.
pub(crate) fn walk_directory(path: &Path, mut file: impl FnMut(&Path, &DirEntry)) -> (u64, bool) {
    match std::fs::symlink_metadata(path) {
        Err(_) => return (0, true),
        Ok(metadata) if is_reparse_point(&metadata) => return (0, false),
        Ok(_) => {}
    }
    let mut total = 0;
    let mut incomplete = false;
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            incomplete = true;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                incomplete = true;
                continue;
            };
            let Ok(metadata) = entry.metadata() else {
                incomplete = true;
                continue;
            };
            if is_reparse_point(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else {
                total += metadata.len();
                file(&dir, &entry);
            }
        }
    }
    (total, incomplete)
}
