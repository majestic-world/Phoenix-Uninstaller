//! Running one official uninstaller and deciding the outcome from the registry.

mod observer;

pub use observer::UninstallProgress;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JobObjectBasicAccountingInformation, QueryInformationJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, OpenProcess,
    PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW, ResumeThread, STARTUPINFOW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, Result as WindowsResult};

use crate::env::{Environment, RegistryLocation};
use crate::inventory::{
    InstalledProgram, ProgramId, UninstallCommand, dedicated_install_folder, guid,
    is_shared_folder, is_still_registered, read_program,
};
use crate::paths;

const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// MSI: product unknown, i.e. already gone from Windows Installer.
const MSI_UNKNOWN_PRODUCT: u32 = 1605;
/// MSI: success, reboot required / reboot initiated.
const REBOOT_CODES: [u32; 2] = [3010, 1641];

/// What the leftover scan needs about a program, captured before its
/// uninstaller removes the registry entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramSnapshot {
    pub id: ProgramId,
    pub name: String,
    pub publisher: Option<String>,
    pub install_location: Option<PathBuf>,
    /// Folders of the uninstaller and the icon when they are outside the install
    /// folder and not generic (Windows, temp or known folders).
    pub related_folders: Vec<PathBuf>,
    pub registry_key: RegistryLocation,
    pub product_code: Option<String>,
}

impl ProgramSnapshot {
    pub fn of(program: &InstalledProgram, env: &Environment) -> Self {
        // A shared install location (Program Files itself, a drive root) says
        // nothing about this program and would turn other programs' files into
        // leftovers.
        let install_location = program
            .install_location
            .clone()
            .filter(|location| !is_shared_folder(location, env));
        let install = install_location.as_deref().map(paths::normalize);
        let temp = paths::normalize(&env.folders.temp);
        let windows = paths::normalize(&env.folders.windows);
        let uninstaller_dir = match &program.uninstaller {
            UninstallCommand::Executable { program, .. } => program.parent(),
            UninstallCommand::WindowsInstaller { .. }
            | UninstallCommand::Missing { .. }
            | UninstallCommand::Ambiguous { .. }
            | UninstallCommand::NotAnUninstall { .. } => None,
        };
        let icon_dir = program.icon.as_ref().and_then(|icon| icon.path.parent());
        let mut related_folders: Vec<PathBuf> = Vec::new();
        for folder in [uninstaller_dir, icon_dir].into_iter().flatten() {
            let normalized = paths::normalize(folder);
            let generic = paths::is_drive_root(&normalized)
                || paths::is_within(&normalized, &windows)
                || paths::is_within(&normalized, &temp)
                || is_shared_folder(folder, env)
                || install
                    .as_deref()
                    .is_some_and(|install| paths::is_within(&normalized, install));
            let duplicate = related_folders
                .iter()
                .any(|seen| paths::normalize(seen) == normalized);
            if !generic && !duplicate {
                related_folders.push(folder.to_path_buf());
            }
        }
        let product_code = match &program.uninstaller {
            UninstallCommand::WindowsInstaller { product_code } => Some(product_code.clone()),
            UninstallCommand::Executable { .. }
            | UninstallCommand::Missing { .. }
            | UninstallCommand::Ambiguous { .. }
            | UninstallCommand::NotAnUninstall { .. } => guid(program.registry_key.name()),
        };
        Self {
            id: program.id.clone(),
            name: program.name.clone(),
            publisher: program.publisher.clone(),
            install_location,
            related_folders,
            registry_key: program.registry_key.clone(),
            product_code,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UninstallOutcome {
    /// The uninstall entry is gone.
    Removed { reboot_required: bool },
    /// The entry is still there: cancelled, failed or not finished yet.
    NotConfirmed { exit_code: Option<u32> },
    /// The uninstaller executable does not exist (or MSI no longer knows the product).
    UninstallerMissing,
    /// The uninstaller could not be started.
    Failed { reason: String },
}

/// "Já terminei": stops waiting for the current uninstaller without touching it.
#[derive(Clone, Debug, Default)]
pub struct FinishSignal(Arc<AtomicBool>);

impl FinishSignal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn finish(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    fn is_finished(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Whether an uninstaller's exit code asks for a restart (MSI 3010 and 1641).
pub fn requires_reboot(exit_code: Option<u32>) -> bool {
    exit_code.is_some_and(|code| REBOOT_CODES.contains(&code))
}

/// Runs the official uninstaller and blocks until it and every process it
/// started have exited, or until `finish` is signalled. Never kills anything.
///
/// The entry is read again first: the queue confirmed `program` a while ago,
/// and another uninstaller may have removed it or the key may hold another
/// program now.
pub fn uninstall(
    program: &InstalledProgram,
    env: &Environment,
    finish: &FinishSignal,
    progress: &UninstallProgress,
) -> UninstallOutcome {
    if !is_still_registered(program, env) {
        return UninstallOutcome::Removed {
            reboot_required: false,
        };
    }
    let current = read_program(&program.registry_key, env);
    if current
        .as_ref()
        .is_some_and(|current| current.name.to_lowercase() != program.name.to_lowercase())
    {
        return UninstallOutcome::Failed {
            reason: "a entrada de desinstalação mudou desde a confirmação; o desinstalador não foi executado"
                .to_owned(),
        };
    }
    let program = current.as_ref().unwrap_or(program);
    match &program.uninstaller {
        UninstallCommand::Ambiguous { .. } => {
            return UninstallOutcome::Failed {
                reason: "o comando de desinstalação é ambíguo; o desinstalador não foi executado"
                    .to_owned(),
            };
        }
        UninstallCommand::NotAnUninstall { .. } => {
            return UninstallOutcome::Failed {
                reason: "o comando registrado instala ou repara em vez de desinstalar; ele não foi executado"
                    .to_owned(),
            };
        }
        UninstallCommand::Executable { .. }
        | UninstallCommand::WindowsInstaller { .. }
        | UninstallCommand::Missing { .. } => {}
    }
    let Some((executable, arguments)) = program.uninstaller.launch(env) else {
        return UninstallOutcome::UninstallerMissing;
    };
    if !executable.is_file() {
        return UninstallOutcome::UninstallerMissing;
    }
    let watched_folder = dedicated_install_folder(program, env).map(paths::normalize);
    let exit_code = match run_and_wait(
        &executable,
        &arguments,
        watched_folder.as_deref(),
        finish,
        progress,
    ) {
        Ok(exit_code) => exit_code,
        Err(error) => {
            return UninstallOutcome::Failed {
                reason: error.message(),
            };
        }
    };
    if !is_still_registered(program, env) {
        return UninstallOutcome::Removed {
            reboot_required: requires_reboot(exit_code),
        };
    }
    if matches!(
        program.uninstaller,
        UninstallCommand::WindowsInstaller { .. }
    ) && exit_code == Some(MSI_UNKNOWN_PRODUCT)
    {
        return UninstallOutcome::UninstallerMissing;
    }
    UninstallOutcome::NotConfirmed { exit_code }
}

/// Closes a handle when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: the handle is owned by this guard and closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn run_and_wait(
    executable: &Path,
    arguments: &str,
    watched_folder: Option<&str>,
    finish: &FinishSignal,
    progress: &UninstallProgress,
) -> WindowsResult<Option<u32>> {
    let application = HSTRING::from(executable.as_os_str());
    let mut command_line: Vec<u16> = format!("\"{}\" {arguments}", executable.display())
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let directory = executable
        .parent()
        .map(|dir| HSTRING::from(dir.as_os_str()));
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: all buffers outlive the call; handles are wrapped in guards right after.
    unsafe {
        // No job limits: closing the job never kills the uninstaller.
        let job = Owned(CreateJobObjectW(None, PCWSTR::null())?);
        CreateProcessW(
            &application,
            Some(PWSTR(command_line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED,
            None,
            directory
                .as_ref()
                .map_or(PCWSTR::null(), |dir| PCWSTR(dir.as_ptr())),
            &startup,
            &mut process,
        )?;
        let handle = Owned(process.hProcess);
        let thread = Owned(process.hThread);
        // Children inherit the job, so uninstallers that relaunch themselves from
        // %TEMP% are still tracked. If assignment fails, fall back to the folder watch.
        let tracked = AssignProcessToJobObject(job.0, handle.0).is_ok();
        ResumeThread(thread.0);
        let _observer =
            observer::Observer::start(process.dwProcessId, tracked.then_some(job.0), progress);
        loop {
            if finish.is_finished() {
                break;
            }
            let job_running = if tracked {
                active_processes(job.0) > 0
            } else {
                exit_code(handle.0).is_none()
            };
            if !job_running && !watched_folder.is_some_and(process_running_from) {
                break;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        Ok(exit_code(handle.0))
    }
}

/// SAFETY: `job` must be a valid job handle.
unsafe fn active_processes(job: HANDLE) -> u32 {
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    let queried = unsafe {
        QueryInformationJobObject(
            Some(job),
            JobObjectBasicAccountingInformation,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
            None,
        )
    };
    if queried.is_ok() {
        info.ActiveProcesses
    } else {
        0
    }
}

/// SAFETY: `process` must be a valid process handle.
unsafe fn exit_code(process: HANDLE) -> Option<u32> {
    let mut code = 0u32;
    unsafe { GetExitCodeProcess(process, &mut code).ok()? };
    (code != STILL_ACTIVE.0 as u32).then_some(code)
}

/// Whether any process other than this one runs an executable from `folder` (normalized).
fn process_running_from(folder: &str) -> bool {
    // SAFETY: snapshot and process handles are wrapped in guards; buffers are local.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let snapshot = Owned(snapshot);
        let own = GetCurrentProcessId();
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while more {
            if entry.th32ProcessID != own
                && let Some(image) = image_path(entry.th32ProcessID)
                && paths::is_within(&paths::normalize(&image), folder)
            {
                return true;
            }
            more = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
        false
    }
}

fn image_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: the process handle is closed by the guard; the buffer is local.
    unsafe {
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(
            &buffer[..length as usize],
        )))
    }
}
