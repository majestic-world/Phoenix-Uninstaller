//! Path helpers: environment expansion and normalized comparison.

use std::path::PathBuf;

use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::PCWSTR;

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
