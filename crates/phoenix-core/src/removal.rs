//! Removing the leftovers the user selected: files and folders go to the
//! Recycle Bin, registry keys are exported to `.reg` before deletion, and every
//! item is checked again by the guard right before it is touched.

use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE,
    FOFX_RECYCLEONDELETE, FOLDERID_System, FileOperation, IFileOperation, IShellItem,
    KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderPath,
};
use windows::core::HSTRING;
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use crate::com::Apartment;
use crate::env::{Environment, Hive, RegistryLocation, RegistryView};
use crate::guard::{Guard, Refusal};
use crate::inventory::InstalledProgram;
use crate::leftovers::{Leftover, Location};
use crate::{paths, registry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemovalResult {
    Removed,
    /// Nothing to remove anymore.
    AlreadyGone,
    /// The guard refused it at removal time.
    Refused(Refusal),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct RemovalReport {
    pub items: Vec<(Leftover, RemovalResult)>,
    /// Where the `.reg` backups of this removal were written, if any key was exported.
    pub backup_folder: Option<PathBuf>,
}

/// Removes `items` one by one; a failure never stops the others. `installed` is
/// the current inventory: install folders of programs that stay installed are protected.
pub fn remove_leftovers(
    items: &[Leftover],
    installed: &[InstalledProgram],
    env: &Environment,
) -> RemovalReport {
    let _apartment = Apartment::enter();
    let staying: Vec<InstalledProgram> = installed
        .iter()
        .filter(|program| !items.iter().any(|item| item.program == program.id))
        .cloned()
        .collect();
    let guard = Guard::new(env, &staying);
    let mut backups = Backups::new(env);
    let results = items
        .iter()
        .map(|item| {
            let result = match &item.location {
                Location::Path(path) => remove_path(path, &guard),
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
    if let Err(refusal) = guard.check_path(path) {
        return RemovalResult::Refused(refusal);
    }
    let removed = if paths::is_reparse_point(&metadata) {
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
        Ok(()) if std::fs::symlink_metadata(path).is_err() => RemovalResult::Removed,
        Ok(()) => RemovalResult::Failed("o item continua no lugar".to_owned()),
        Err(reason) => RemovalResult::Failed(reason),
    }
}

/// Moves a file or folder to the Recycle Bin without any shell dialog.
fn recycle(path: &Path) -> windows::core::Result<()> {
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

fn delete_tree(key: &RegistryLocation) -> windows::core::Result<()> {
    let parent = key
        .parent()
        .unwrap_or_else(|| RegistryLocation::new(key.hive, key.view, ""));
    let hive = match key.hive {
        Hive::LocalMachine => LOCAL_MACHINE,
        Hive::CurrentUser => CURRENT_USER,
    };
    let mut options = hive.options();
    options.read().write();
    match key.view {
        RegistryView::Native => options.wow64_64(),
        RegistryView::Wow32 => options.wow64_32(),
    };
    options.open(&parent.path)?.remove_tree(key.name())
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

    fn export(&mut self, key: &RegistryLocation) -> Result<(), String> {
        let folder = match &self.folder {
            Some(folder) => folder.clone(),
            None => {
                let folder = self.root.join(timestamp());
                std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
                self.folder = Some(folder.clone());
                folder
            }
        };
        self.count += 1;
        let file = folder.join(format!("{:02}-{}.reg", self.count, file_name(key.name())));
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
        let raw = SHGetKnownFolderPath(&FOLDERID_System, KF_FLAG_DEFAULT, None)
            .map_err(|error| error.message())?;
        let system = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(PathBuf::from(system.map_err(|error| error.to_string())?).join(name))
    }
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
