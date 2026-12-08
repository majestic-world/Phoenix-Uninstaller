//! Installed programs: the same set "Programs and Features" shows, read from
//! the uninstall roots of the environment.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use windows::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE_UNKNOWN, MsiQueryProductStateW,
};
use windows::core::HSTRING;
use windows_registry::Key;

pub use crate::icon::{IconImage, load_icon};

use crate::date::Date;
use crate::env::{Environment, Hive, RegistryLocation, RegistryView};
use crate::{paths, registry};

/// Stable identifier of an installed program: its uninstall key and view.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProgramId(String);

impl ProgramId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    fn of(location: &RegistryLocation) -> Self {
        let hive = match location.hive {
            Hive::LocalMachine => "HKLM",
            Hive::CurrentUser => "HKCU",
        };
        let view = match location.view {
            RegistryView::Native => "64",
            RegistryView::Wow32 => "32",
        };
        Self(format!(r"{hive}{view}\{}", location.path.to_lowercase()))
    }
}

impl fmt::Display for ProgramId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeSource {
    /// `EstimatedSize` written by the installer.
    Estimated,
    /// Sum of the files in the install folder.
    Computed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub bytes: u64,
    pub source: SizeSource,
}

/// Where the program icon comes from: a file and the icon index inside it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct IconSource {
    pub path: PathBuf,
    pub index: i32,
}

/// The official uninstaller, resolved to an explicit executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UninstallCommand {
    Executable {
        program: PathBuf,
        arguments: String,
    },
    /// Run as `msiexec.exe /X{product code}` from System32.
    WindowsInstaller {
        product_code: String,
    },
    /// The uninstaller executable does not exist.
    Missing {
        command_line: String,
    },
    /// An unquoted command line that could name more than one executable; it is never run.
    Ambiguous {
        command_line: String,
    },
}

impl UninstallCommand {
    /// Program and arguments to launch, or `None` when the uninstaller is missing or ambiguous.
    pub fn launch(&self, env: &Environment) -> Option<(PathBuf, String)> {
        match self {
            Self::Executable { program, arguments } => Some((program.clone(), arguments.clone())),
            Self::WindowsInstaller { product_code } => Some((
                env.folders.system_dir().join("msiexec.exe"),
                format!("/X{product_code}"),
            )),
            Self::Missing { .. } | Self::Ambiguous { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InstalledProgram {
    pub id: ProgramId,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub install_location: Option<PathBuf>,
    pub install_date: Option<Date>,
    pub size: Option<Size>,
    pub icon: Option<IconSource>,
    pub uninstaller: UninstallCommand,
    pub registry_key: RegistryLocation,
}

/// Reads every visible uninstall entry. Entries present in more than one root
/// (same key name and display name) are listed once, from the first root.
pub fn load_programs(env: &Environment) -> Vec<InstalledProgram> {
    let mut seen = HashSet::new();
    let mut programs = Vec::new();
    for root in &env.uninstall_roots {
        let Some(root_key) = registry::open(root) else {
            continue;
        };
        for name in registry::subkey_names(&root_key) {
            let location = root.child(&name);
            let Some(key) = registry::open(&location) else {
                continue;
            };
            let Some(program) = read_entry(&key, location, env) else {
                continue;
            };
            if seen.insert((name.to_lowercase(), program.name.to_lowercase())) {
                programs.push(program);
            }
        }
    }
    programs
}

/// Size of the install folder, or `None` when it does not exist or is shared.
pub fn compute_size(program: &InstalledProgram, env: &Environment) -> Option<Size> {
    let location = dedicated_install_folder(program, env)?;
    Some(Size {
        bytes: paths::directory_size(location),
        source: SizeSource::Computed,
    })
}

/// The install folder when it exists, is a real folder (not a junction or
/// symlink) and belongs to this program alone.
pub(crate) fn dedicated_install_folder<'a>(
    program: &'a InstalledProgram,
    env: &Environment,
) -> Option<&'a Path> {
    let location = program.install_location.as_deref()?;
    let metadata = std::fs::symlink_metadata(location).ok()?;
    let real_folder = metadata.is_dir() && !paths::is_reparse_point(&metadata);
    (real_folder && !is_shared_folder(location, env)).then_some(location)
}

/// A drive root, a known folder or a parent of one: never one program's own
/// folder (seen in broken entries whose `InstallLocation` is `C:\Program Files`).
pub(crate) fn is_shared_folder(path: &Path, env: &Environment) -> bool {
    let normalized = paths::normalize(path);
    paths::is_drive_root(&normalized)
        || paths::is_within(&normalized, &paths::normalize(&env.folders.windows))
        || env
            .folders
            .all()
            .iter()
            .any(|folder| paths::is_within(&paths::normalize(folder), &normalized))
}

/// Normalized folders the guard protects for an installed program: its install
/// folder when it exists and is not shared, and, when that folder is a junction
/// or symlink (a game moved to another drive), the folder it points to as well.
pub(crate) fn protected_install_folders(
    program: &InstalledProgram,
    env: &Environment,
) -> Vec<String> {
    let Some(location) = program.install_location.as_deref() else {
        return Vec::new();
    };
    if std::fs::symlink_metadata(location).is_err() || is_shared_folder(location, env) {
        return Vec::new();
    }
    let mut folders = vec![paths::normalize(location)];
    if let Ok(real) = std::fs::canonicalize(location) {
        let real = paths::normalize(&real);
        if !folders.contains(&real) && !is_shared_folder(Path::new(&real), env) {
            folders.push(real);
        }
    }
    folders
}

/// Whether the entry no longer has a working uninstaller: its executable is
/// gone, or Windows Installer does not know its product anymore.
pub(crate) fn is_orphan(program: &InstalledProgram) -> bool {
    match &program.uninstaller {
        UninstallCommand::Missing { .. } => true,
        UninstallCommand::WindowsInstaller { product_code } => {
            let code = HSTRING::from(product_code.as_str());
            // SAFETY: the product code outlives the call.
            unsafe { MsiQueryProductStateW(&code) == INSTALLSTATE_UNKNOWN }
        }
        UninstallCommand::Executable { .. } | UninstallCommand::Ambiguous { .. } => false,
    }
}

/// Whether an uninstall entry still exists.
pub fn is_registered(location: &RegistryLocation) -> bool {
    registry::exists(location)
}

fn read_entry(
    key: &Key,
    location: RegistryLocation,
    env: &Environment,
) -> Option<InstalledProgram> {
    let name = registry::string(key, "DisplayName")?;
    let command_line = registry::string(key, "UninstallString")?;
    if is_hidden(key) {
        return None;
    }
    let product_code = (registry::u32(key, "WindowsInstaller") == Some(1))
        .then(|| location.name())
        .filter(|name| is_guid(name))
        .map(str::to_owned);
    let uninstaller = resolve_command(&command_line, product_code, env);
    let icon = registry::string(key, "DisplayIcon")
        .and_then(|value| parse_icon(&value))
        .or_else(|| match &uninstaller {
            UninstallCommand::Executable { program, .. } => Some(IconSource {
                path: program.clone(),
                index: 0,
            }),
            UninstallCommand::WindowsInstaller { .. }
            | UninstallCommand::Missing { .. }
            | UninstallCommand::Ambiguous { .. } => None,
        });
    Some(InstalledProgram {
        id: ProgramId::of(&location),
        name,
        publisher: registry::string(key, "Publisher"),
        version: registry::string(key, "DisplayVersion"),
        install_location: registry::string(key, "InstallLocation")
            .map(|value| paths::clean(&value)),
        install_date: registry::string(key, "InstallDate")
            .and_then(|value| Date::parse_compact(&value))
            .or_else(|| registry::last_write_date(key)),
        size: registry::u32(key, "EstimatedSize")
            .filter(|&kb| kb > 0)
            .map(|kb| Size {
                bytes: u64::from(kb) * 1024,
                source: SizeSource::Estimated,
            }),
        icon,
        uninstaller,
        registry_key: location,
    })
}

fn is_hidden(key: &Key) -> bool {
    registry::u32(key, "SystemComponent") == Some(1)
        || registry::string(key, "ParentKeyName").is_some()
        || registry::string(key, "ReleaseType").is_some_and(|kind| {
            ["update", "hotfix", "security update"].contains(&kind.to_lowercase().as_str())
        })
}

fn parse_icon(value: &str) -> Option<IconSource> {
    let value = value.trim();
    let (path, index) = match value.rsplit_once(',') {
        Some((path, index)) if index.trim().parse::<i32>().is_ok() => {
            (path, index.trim().parse().ok()?)
        }
        _ => (value, 0),
    };
    let path = paths::clean(&paths::expand_env(path));
    (!path.as_os_str().is_empty()).then_some(IconSource { path, index })
}

fn resolve_command(
    command_line: &str,
    product_code: Option<String>,
    env: &Environment,
) -> UninstallCommand {
    if let Some(product_code) = product_code {
        // Windows Installer products always go through msiexec, even when the
        // entry's command line points to a wrapper.
        return UninstallCommand::WindowsInstaller { product_code };
    }
    let expanded = paths::expand_env(command_line.trim());
    if let Some(product_code) = msiexec_product_code(&expanded) {
        return UninstallCommand::WindowsInstaller { product_code };
    }
    match split_program(&expanded, env) {
        Split::Program(program, arguments) if program.is_file() => {
            UninstallCommand::Executable { program, arguments }
        }
        Split::Program(..) | Split::Missing => UninstallCommand::Missing {
            command_line: command_line.to_owned(),
        },
        Split::Ambiguous => UninstallCommand::Ambiguous {
            command_line: command_line.to_owned(),
        },
    }
}

/// Whether a command-line word is an option rather than part of a path. A word
/// starting with `/` can never be a path segment, so `/LOG=C:\x\report.exe` is
/// an option; one starting with `-` is an option only when it names something
/// (`-x`, `--quiet`) and holds no backslash, so `-Suite\uninstall.exe` and a
/// lone `-` stay part of a folder name.
fn is_switch(token: &str) -> bool {
    if let Some(rest) = token.strip_prefix('/') {
        return rest.starts_with(|c: char| c.is_ascii_alphanumeric());
    }
    token
        .trim_start_matches('-')
        .starts_with(|c: char| c.is_ascii_alphanumeric())
        && token.starts_with('-')
        && !token.contains('\\')
}

/// The product code of an `msiexec /I{…}` or `/X{…}` command line.
fn msiexec_product_code(command_line: &str) -> Option<String> {
    let (program, arguments) = match command_line.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?,
        None => command_line.split_once(' ')?,
    };
    let name = Path::new(program.trim()).file_name()?.to_str()?;
    let is_msiexec =
        name.eq_ignore_ascii_case("msiexec.exe") || name.eq_ignore_ascii_case("msiexec");
    if is_msiexec {
        find_guid(arguments)
    } else {
        None
    }
}

enum Split {
    Program(PathBuf, String),
    /// No executable of the command line exists.
    Missing,
    /// The command line could name more than one executable.
    Ambiguous,
}

/// Splits a command line into an explicit program path and its arguments.
///
/// Quoted paths are taken as written. Unquoted paths consider every prefix
/// ending in `.exe`; exactly one may exist, and no longer prefix may look like
/// a path that vanished (the words after the existing one hold no switch such
/// as `/x` or `--quiet`). A planted `C:\Program.exe` never runs the way it would
/// with `CreateProcess` guessing, and a vanished uninstaller never falls back to
/// a shorter path. Bare names resolve only in the Windows folders, never in the
/// working directory.
fn split_program(command_line: &str, env: &Environment) -> Split {
    if let Some(rest) = command_line.strip_prefix('"') {
        return match rest.split_once('"') {
            Some((program, arguments)) => {
                Split::Program(resolve_bare(program, env), arguments.trim().to_owned())
            }
            None => Split::Missing,
        };
    }
    let tokens: Vec<&str> = command_line.split(' ').collect();
    let split_at = |end: usize| {
        (
            resolve_bare(&tokens[..end].join(" "), env),
            tokens[end..].join(" ").trim().to_owned(),
        )
    };
    let candidates: Vec<usize> = (1..=tokens.len())
        .filter(|&end| tokens[..end].join(" ").to_lowercase().ends_with(".exe"))
        .collect();
    if candidates.is_empty() {
        let (program, arguments) = split_at(1);
        return Split::Program(program, arguments);
    }
    let existing: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|&end| split_at(end).0.is_file())
        .collect();
    let [end] = existing.as_slice() else {
        return if existing.is_empty() {
            Split::Missing
        } else {
            Split::Ambiguous
        };
    };
    let is_switch = |token: &&str| is_switch(token);
    let longer_path_vanished = candidates
        .iter()
        .any(|&longer| longer > *end && !tokens[*end..longer].iter().any(is_switch));
    if longer_path_vanished {
        return Split::Ambiguous;
    }
    let (program, arguments) = split_at(*end);
    Split::Program(program, arguments)
}

fn resolve_bare(program: &str, env: &Environment) -> PathBuf {
    let program = program.trim();
    if program.contains(['\\', '/']) {
        return PathBuf::from(program);
    }
    let file = if Path::new(program).extension().is_some() {
        program.to_owned()
    } else {
        format!("{program}.exe")
    };
    let system = env.folders.system_dir().join(&file);
    if system.is_file() {
        return system;
    }
    let windows = env.folders.windows.join(&file);
    if windows.is_file() { windows } else { system }
}

fn find_guid(text: &str) -> Option<String> {
    guid(text.get(text.find('{')?..)?.get(..38)?)
}

/// `text` as an uppercase product code when it is a braced GUID.
pub(crate) fn guid(text: &str) -> Option<String> {
    is_guid(text).then(|| text.to_uppercase())
}

fn is_guid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 38
        && bytes[0] == b'{'
        && bytes[37] == b'}'
        && bytes[1..37].iter().enumerate().all(|(i, &b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}
