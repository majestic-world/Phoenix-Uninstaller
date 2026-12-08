//! Removing the leftovers the user selected: files and folders go to the
//! Recycle Bin, registry items are exported to `.reg` before deletion, and every
//! item is checked again by the guard right before it is touched.

mod value;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE,
    FOFX_RECYCLEONDELETE, FOLDERID_System, FileOperation, IFileOperation, IShellItem,
    KF_FLAG_DONT_VERIFY, SHCreateItemFromParsingName, SHGetKnownFolderPath,
};
use windows::core::{HSTRING, Result as WindowsResult};

use crate::com::Apartment;
use crate::env::{Environment, Hive, RegistryLocation, RegistryView};
use crate::guard::{Guard, Refusal};
use crate::inventory::{InstalledProgram, is_orphan};
use crate::leftovers::{Leftover, Location};
use crate::{paths, registry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemovalResult {
    /// Moved to the Recycle Bin, or deleted from the registry after a backup.
    Removed,
    /// A junction or symbolic link was removed; the folder it pointed to is untouched.
    Unlinked,
    /// Nothing to remove anymore.
    AlreadyGone,
    /// The guard refused it at removal time.
    Refused(Refusal),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct RemovalReport {
    pub items: Vec<(Leftover, RemovalResult)>,
    /// Where the `.reg` backups of this removal were written, if any.
    pub backup_folder: Option<PathBuf>,
}

/// Removes `items` one by one; a failure never stops the others. `installed` is
/// the current inventory: install folders of programs that stay installed are
/// protected, including a program reinstalled since the scan. Only orphan
/// entries being cleaned (uninstaller gone, or product unknown to Windows
/// Installer) do not protect their own folder and entry.
pub fn remove_leftovers(
    items: &[Leftover],
    installed: &[InstalledProgram],
    env: &Environment,
) -> RemovalReport {
    let _apartment = Apartment::enter();
    let staying: Vec<InstalledProgram> = installed
        .iter()
        .filter(|program| {
            !(is_orphan(program) && items.iter().any(|item| item.program == program.id))
        })
        .cloned()
        .collect();
    let guard = Guard::new(env, &staying);
    let mut backups = Backups::new(env);
    let results = items
        .iter()
        .map(|item| {
            let result = match &item.location {
                Location::Path(path) => remove_path(path, &guard),
                Location::RegistryValue { key, name } => {
                    match guard.check_registry_value(key, name) {
                        Err(refusal) => RemovalResult::Refused(refusal),
                        Ok(()) if staying.iter().any(|program| program.id == item.program) => {
                            RemovalResult::Refused(Refusal::OtherProgram)
                        }
                        Ok(()) => value::remove(key, name, &mut backups),
                    }
                }
                Location::Registry(key) => remove_key(key, &guard, &mut backups),
            };
            (item.clone(), result)
        })
        .collect();
    RemovalReport {
        items: results,
        backup_folder: backups.folder,
    }
}

fn remove_path(path: &Path, guard: &Guard) -> RemovalResult {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return RemovalResult::AlreadyGone;
    };
    if let Err(refusal) = guard
        .check_path(path)
        .and_then(|()| check_real_path(path, guard))
    {
        return RemovalResult::Refused(refusal);
    }
    let link = paths::is_reparse_point(&metadata);
    let removed = if link {
        // Only the link goes; the folder it points to is never entered.
        if paths::has_directory_attribute(&metadata) {
            std::fs::remove_dir(path)
        } else {
            std::fs::remove_file(path)
        }
        .map_err(|error| error.to_string())
    } else {
        recycle(path).map_err(|error| error.message())
    };
    match removed {
        Ok(()) if std::fs::symlink_metadata(path).is_ok() => {
            RemovalResult::Failed("o item continua no lugar".to_owned())
        }
        Ok(()) if link => RemovalResult::Unlinked,
        Ok(()) => RemovalResult::Removed,
        Err(reason) => RemovalResult::Failed(reason),
    }
}

/// Checks where the item really is: a parent folder may have become a junction
/// since the scan. The item itself is not resolved, since a link is removed as a link.
fn check_real_path(path: &Path, guard: &Guard) -> Result<(), Refusal> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(());
    };
    match std::fs::canonicalize(parent) {
        Ok(real_parent) => guard.check_path(&real_parent.join(name)),
        // The parent vanished or is unreadable: the removal itself will fail.
        Err(_) => Ok(()),
    }
}

/// Moves a file or folder to the Recycle Bin without any shell dialog.
fn recycle(path: &Path) -> WindowsResult<()> {
    // SAFETY: COM objects are released when dropped; the path outlives the calls.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(
            FOF_ALLOWUNDO
                | FOF_NOCONFIRMATION
                | FOF_SILENT
                | FOF_NOERRORUI
                | FOFX_RECYCLEONDELETE
                | FOFX_EARLYFAILURE,
        )?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        operation.DeleteItem(&item, None)?;
        operation.PerformOperations()?;
        if operation.GetAnyOperationsAborted()?.as_bool() {
            return Err(E_ABORT.into());
        }
        Ok(())
    }
}

fn remove_key(key: &RegistryLocation, guard: &Guard, backups: &mut Backups) -> RemovalResult {
    if !registry::exists(key) {
        return RemovalResult::AlreadyGone;
    }
    if let Err(refusal) = guard.check_key(key) {
        return RemovalResult::Refused(refusal);
    }
    if let Err(reason) = backups.export(key) {
        return RemovalResult::Failed(format!("backup não criado, chave mantida: {reason}"));
    }
    match delete_tree(key) {
        Ok(()) if !registry::exists(key) => RemovalResult::Removed,
        Ok(()) => RemovalResult::Failed("a chave continua no registro".to_owned()),
        Err(error) => RemovalResult::Failed(error.message()),
    }
}

fn delete_tree(key: &RegistryLocation) -> WindowsResult<()> {
    let parent = key
        .parent()
        .unwrap_or_else(|| RegistryLocation::new(key.hive, key.view, ""));
    registry::open_with(&parent, true)?.remove_tree(key.name())
}

/// `.reg` exports for one removal, in a folder named after the current time.
struct Backups {
    root: PathBuf,
    folder: Option<PathBuf>,
    count: usize,
}

impl Backups {
    fn new(env: &Environment) -> Self {
        Self {
            root: env.backup_dir.clone(),
            folder: None,
            count: 0,
        }
    }

    fn next_file(&mut self, key: &RegistryLocation) -> Result<PathBuf, String> {
        let folder = match &mut self.folder {
            Some(folder) => folder,
            slot @ None => slot.insert(new_backup_folder(&self.root)?),
        };
        self.count += 1;
        Ok(folder.join(format!("{:02}-{}.reg", self.count, file_name(key.name()))))
    }

    fn export(&mut self, key: &RegistryLocation) -> Result<(), String> {
        let file = self.next_file(key)?;
        let hive = match key.hive {
            Hive::LocalMachine => "HKLM",
            Hive::CurrentUser => "HKCU",
        };
        let view = match key.view {
            RegistryView::Native => "/reg:64",
            RegistryView::Wow32 => "/reg:32",
        };
        let output = Command::new(system_tool("reg.exe")?)
            .arg("export")
            .arg(format!(r"{hive}\{}", key.path))
            .arg(&file)
            .args(["/y", view])
            .output()
            .map_err(|error| error.to_string())?;
        if output.status.success() && file.is_file() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
        }
    }
}

/// A Windows tool from the real System32, never from the working directory or PATH.
fn system_tool(name: &str) -> Result<PathBuf, String> {
    // SAFETY: the returned buffer is copied and then freed with CoTaskMemFree.
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_System, KF_FLAG_DONT_VERIFY, None)
            .map_err(|error| error.message())?;
        let system = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(PathBuf::from(system.map_err(|error| error.to_string())?).join(name))
    }
}

/// A folder named after the current time that no other removal uses, even one
/// started in the same second by another instance.
fn new_backup_folder(root: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let stamp = timestamp();
    for attempt in 1.. {
        let name = if attempt == 1 {
            stamp.clone()
        } else {
            format!("{stamp}-{attempt}")
        };
        let folder = root.join(name);
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    unreachable!("attempts are unbounded")
}

fn timestamp() -> String {
    // SAFETY: GetLocalTime only writes the returned struct.
    let now = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}
