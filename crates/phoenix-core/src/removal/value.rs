//! Back up a single registry value without exporting or deleting its shared key.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::System::Registry::{KEY_QUERY_VALUE, KEY_SET_VALUE};
use windows::core::{Error as WindowsError, Result as WindowsResult};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE, Transaction, Type, Value};

use super::{Backups, RemovalResult};
use crate::env::{Hive, RegistryLocation, RegistryView};
use crate::registry;

pub(super) fn remove(key: &RegistryLocation, name: &str, backups: &mut Backups) -> RemovalResult {
    // A control character could truncate a Win32 name or inject a second .reg line.
    if key.path.contains(['[', ']'])
        || key.path.chars().any(char::is_control)
        || name.is_empty()
        || name.chars().any(char::is_control)
    {
        return RemovalResult::Failed("nome não representável com segurança no backup".to_owned());
    }
    let original = match registry::open_with(key, false).and_then(|opened| opened.get_value(name)) {
        Ok(value) => value,
        Err(error) => return lookup_error(error),
    };
    // .reg importers can add missing string terminators. Do not promise a
    // byte-for-byte restore for a malformed string.
    if matches!(
        original.ty(),
        Type::String | Type::ExpandString | Type::MultiString
    ) && (!original.len().is_multiple_of(2) || !original.ends_with(&[0, 0]))
    {
        return RemovalResult::Failed("texto sem terminação válida para o backup".to_owned());
    }
    let backup = backups
        .next_file(key)
        .and_then(|file| export(&file, key, name, &original).map_err(|error| error.to_string()));
    if let Err(reason) = backup {
        return RemovalResult::Failed(format!("backup não criado, valor mantido: {reason}"));
    }
    match delete_if_unchanged(key, name, &original) {
        Ok(result) => result,
        Err(error) => RemovalResult::Failed(error.message()),
    }
}

fn lookup_error(error: WindowsError) -> RemovalResult {
    if error.code() == ERROR_FILE_NOT_FOUND.to_hresult()
        || error.code() == ERROR_PATH_NOT_FOUND.to_hresult()
    {
        RemovalResult::AlreadyGone
    } else {
        RemovalResult::Failed(error.message())
    }
}

/// Check the backed-up type and bytes in the same registry transaction as the
/// delete. A conflicting writer cannot slip between the comparison and commit.
fn delete_if_unchanged(
    key: &RegistryLocation,
    name: &str,
    original: &Value,
) -> WindowsResult<RemovalResult> {
    let transaction = Transaction::new()?;
    let hive = match key.hive {
        Hive::CurrentUser => CURRENT_USER,
        Hive::LocalMachine => LOCAL_MACHINE,
    };
    let mut options = hive.options();
    options
        .transaction(&transaction)
        .access((KEY_QUERY_VALUE | KEY_SET_VALUE).0);
    match key.view {
        RegistryView::Native => options.wow64_64(),
        RegistryView::Wow32 => options.wow64_32(),
    };
    let opened = match options.open(&key.path) {
        Ok(key) => key,
        Err(error) => return Ok(lookup_error(error)),
    };
    match opened.get_value(name) {
        Ok(current) if &current == original => {}
        Ok(_) => {
            return Ok(RemovalResult::Failed(
                "o valor mudou durante o backup e foi mantido".to_owned(),
            ));
        }
        Err(error) => return Ok(lookup_error(error)),
    }
    opened.remove_value(name)?;
    drop(opened);
    transaction.commit()?;
    Ok(RemovalResult::Removed)
}

fn export(path: &Path, key: &RegistryLocation, name: &str, value: &Value) -> io::Result<()> {
    let partial = path.with_extension("reg.partial");
    let file = File::create_new(&partial)?;
    let result = (|| {
        let mut out = BufWriter::new(file);
        write_reg(&mut out, key, name, value)?;
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        fs::rename(&partial, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(partial);
    }
    result
}

fn utf16(out: &mut impl Write, text: &str) -> io::Result<()> {
    for unit in text.encode_utf16() {
        out.write_all(&unit.to_le_bytes())?;
    }
    Ok(())
}

fn write_reg(
    out: &mut impl Write,
    key: &RegistryLocation,
    name: &str,
    value: &Value,
) -> io::Result<()> {
    let hive = match key.hive {
        Hive::CurrentUser => "HKEY_CURRENT_USER",
        Hive::LocalMachine => "HKEY_LOCAL_MACHINE",
    };
    utf16(out, "\u{feff}Windows Registry Editor Version 5.00\r\n\r\n[")?;
    utf16(out, hive)?;
    utf16(out, "\\")?;
    utf16(out, &key.native_path())?;
    utf16(out, "]\r\n\"")?;
    for unit in name.encode_utf16() {
        if unit == u16::from(b'\\') || unit == u16::from(b'"') {
            out.write_all(b"\\\0")?;
        }
        out.write_all(&unit.to_le_bytes())?;
    }
    // Typed hex also represents strings: no expansion, newline escaping, or
    // conversion of the data through UTF-8, and terminators are preserved.
    utf16(out, &format!("\"=hex({:x}):", u32::from(value.ty())))?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for (i, &byte) in value.iter().enumerate() {
        if i != 0 {
            if i % 24 == 0 {
                utf16(out, ",\\\r\n  ")?;
            } else {
                out.write_all(b",\0")?;
            }
        }
        out.write_all(&[
            HEX[usize::from(byte >> 4)],
            0,
            HEX[usize::from(byte & 15)],
            0,
        ])?;
    }
    utf16(out, "\r\n\r\n")
}
