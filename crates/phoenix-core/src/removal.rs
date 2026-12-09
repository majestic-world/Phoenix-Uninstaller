//! Removing the leftovers the user selected: files and folders go to the
//! Recycle Bin, registry items are exported to `.reg` before deletion, and every
//! item is checked again by the guard right before it is touched.

mod value;

use std::fs::Metadata;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{E_ABORT, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOLDERID_System, FileOperation, IFileOperation,
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, KF_FLAG_DONT_VERIFY,
    SHCreateItemFromParsingName, SHGetKnownFolderPath,
};
use windows::core::{ComObject, HRESULT, HSTRING, PCWSTR, Ref, Result as WindowsResult, implement};

use crate::com::Apartment;
use crate::env::{Environment, Hive, RegistryLocation, RegistryView};
use crate::guard::{Guard, Refusal};
use crate::inventory::{InstalledProgram, is_orphan, load_registrations};
use crate::leftovers::{Leftover, Location};
use crate::{paths, registry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemovalResult {
    /// Moved to the Recycle Bin, or deleted from the registry after a backup.
    Removed,
    /// Windows could not recycle it and deleted it permanently after the user
    /// accepted its own warning.
    DeletedPermanently,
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

/// Removes `items` one by one; a failure never stops the others. Every
/// registered program that stays installed, hidden components included, is
/// protected, including a program reinstalled since the scan. Only orphan
/// entries being cleaned (uninstaller gone, or product unknown to Windows
/// Installer) do not protect their own folder and entry.
pub fn remove_leftovers(items: &[Leftover], env: &Environment) -> RemovalReport {
    let _apartment = Apartment::enter();
    let staying: Vec<InstalledProgram> = load_registrations(env)
        .into_iter()
        .filter(|program| {
            !(is_orphan(program) && items.iter().any(|item| item.program == program.id))
        })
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
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return RemovalResult::AlreadyGone,
        // Unreadable is not gone: the item may still be there.
        Err(error) => return RemovalResult::Failed(error.to_string()),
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
        .map(|()| RemovalResult::Unlinked)
        .map_err(|error| error.to_string())
    } else if let Some(reason) = recycle_bin_refusal(path, &metadata) {
        return RemovalResult::Failed(format!("{reason}; o item foi mantido"));
    } else {
        recycle(path)
            .map(|deletion| match deletion {
                Deletion::Recycled => RemovalResult::Removed,
                Deletion::Permanent => RemovalResult::DeletedPermanently,
            })
            .map_err(|error| error.message())
    };
    match removed {
        Ok(_) if std::fs::symlink_metadata(path).is_ok() => {
            RemovalResult::Failed("o item continua no lugar".to_owned())
        }
        Ok(result) => result,
        Err(reason) => RemovalResult::Failed(reason),
    }
}

/// Why Windows would delete `path` permanently instead of recycling it, judged
/// from its drive and the user's Recycle Bin settings for that drive. A case
/// this misses is still never deleted silently: the Shell warns first.
fn recycle_bin_refusal(path: &Path, metadata: &Metadata) -> Option<&'static str> {
    /// `DRIVE_FIXED` from `GetDriveTypeW`.
    const DRIVE_FIXED: u32 = 3;
    let wide = HSTRING::from(path.as_os_str());
    let mut root = [0u16; MAX_PATH as usize + 1];
    let mut volume = [0u16; 64];
    // SAFETY: both buffers outlive the calls, which write NUL-terminated strings into them.
    let volume = unsafe {
        if GetVolumePathNameW(&wide, &mut root).is_err() {
            return Some("não foi possível identificar a unidade do item");
        }
        if GetDriveTypeW(PCWSTR(root.as_ptr())) != DRIVE_FIXED {
            return Some("a unidade não tem Lixeira");
        }
        if GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume).is_err() {
            return Some("não foi possível identificar a unidade do item");
        }
        let length = volume
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(volume.len());
        String::from_utf16_lossy(&volume[..length])
    };
    // `\\?\Volume{GUID}\` names the drive's Recycle Bin settings.
    let guid = volume
        .trim_start_matches(r"\\?\Volume")
        .trim_end_matches('\\');
    let settings = registry::open(&RegistryLocation::new(
        Hive::CurrentUser,
        RegistryView::Native,
        format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}"),
    ))?;
    if registry::u32(&settings, "NukeOnDelete") == Some(1) {
        return Some("a Lixeira desta unidade está desativada");
    }
    let capacity = u64::from(registry::u32(&settings, "MaxCapacity")?) * 1024 * 1024;
    let size = if paths::has_directory_attribute(metadata) {
        paths::directory_size(path)
    } else {
        metadata.len()
    };
    (size > capacity).then_some("o item é maior que o limite da Lixeira desta unidade")
}

enum Deletion {
    Recycled,
    /// The Shell could not recycle it and the user accepted its warning.
    Permanent,
}

/// Moves a file or folder to the Recycle Bin. No dialog shows, except the
/// Shell's own warning when it would delete the item permanently instead.
fn recycle(path: &Path) -> WindowsResult<Deletion> {
    let sink = ComObject::new(DeleteSink::default());
    // SAFETY: COM objects are released when dropped; the path outlives the calls.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(
            FOF_ALLOWUNDO
                | FOF_NOCONFIRMATION
                | FOF_WANTNUKEWARNING
                | FOF_SILENT
                | FOF_NOERRORUI
                | FOFX_RECYCLEONDELETE
                | FOFX_EARLYFAILURE,
        )?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        let events: IFileOperationProgressSink = sink.to_interface();
        operation.DeleteItem(&item, &events)?;
        operation.PerformOperations()?;
        if operation.GetAnyOperationsAborted()?.as_bool() {
            return Err(E_ABORT.into());
        }
    }
    Ok(if sink.permanent.load(Ordering::Relaxed) {
        Deletion::Permanent
    } else {
        Deletion::Recycled
    })
}

/// Learns from the Shell whether a deleted item reached the Recycle Bin.
#[implement(IFileOperationProgressSink)]
#[derive(Default)]
struct DeleteSink {
    permanent: AtomicBool,
}

impl IFileOperationProgressSink_Impl for DeleteSink_Impl {
    fn PostDeleteItem(
        &self,
        _flags: u32,
        _item: Ref<IShellItem>,
        result: HRESULT,
        recycled: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        // A deleted item without its new Recycle Bin item was deleted permanently.
        if result.is_ok() && recycled.is_none() {
            self.permanent.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn StartOperations(&self) -> WindowsResult<()> {
        Ok(())
    }

    fn FinishOperations(&self, _result: HRESULT) -> WindowsResult<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WindowsResult<()> {
        Ok(())
    }

    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> WindowsResult<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WindowsResult<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> WindowsResult<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> WindowsResult<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> WindowsResult<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> WindowsResult<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> WindowsResult<()> {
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
        // Named by its native path, so a double-click import restores a 32-bit
        // key into the 32-bit view it came from.
        let output = Command::new(system_tool("reg.exe")?)
            .arg("export")
            .arg(format!(r"{hive}\{}", key.native_path()))
            .arg(&file)
            .args(["/y", "/reg:64"])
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
