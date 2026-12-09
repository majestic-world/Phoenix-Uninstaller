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
use crate::guard::SystemFolders;
use crate::icon::msi_product_icon;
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
    /// An `msiexec` command line that would install, repair or configure the
    /// product instead of removing it; it is never run.
    NotAnUninstall {
        command_line: String,
    },
}

impl UninstallCommand {
    /// Program and arguments to launch, or `None` when the uninstaller must not run.
    pub fn launch(&self, env: &Environment) -> Option<(PathBuf, String)> {
        match self {
            Self::Executable { program, arguments } => Some((program.clone(), arguments.clone())),
            Self::WindowsInstaller { product_code } => Some((
                env.folders.system_dir().join("msiexec.exe"),
                format!("/X{product_code}"),
            )),
            Self::Missing { .. } | Self::Ambiguous { .. } | Self::NotAnUninstall { .. } => None,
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
    uninstall_entries(env)
        .filter_map(|(key, location)| read_entry(&key, location, env))
        .filter(|program| {
            seen.insert((
                program.registry_key.name().to_lowercase(),
                program.name.to_lowercase(),
            ))
        })
        .collect()
}

/// Every uninstall entry, hidden components, duplicates and entries without a
/// display name or uninstall command included: what the guard protects. A
/// component the list hides is still installed and still owns its folder.
pub(crate) fn load_registrations(env: &Environment) -> Vec<InstalledProgram> {
    uninstall_entries(env)
        .map(|(key, location)| read_registration(&key, location, env))
        .collect()
}

fn uninstall_entries(env: &Environment) -> impl Iterator<Item = (Key, RegistryLocation)> + '_ {
    env.uninstall_roots.iter().flat_map(|root| {
        let names = registry::open(root)
            .map(|root_key| registry::subkey_names(&root_key))
            .unwrap_or_default();
        names.into_iter().filter_map(move |name| {
            let location = root.child(&name);
            Some((registry::open(&location)?, location))
        })
    })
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

/// A system folder (see `SystemFolders`): never one program's own folder
/// (seen in broken entries whose `InstallLocation` is `C:\Program Files`).
pub(crate) fn is_shared_folder(path: &Path, env: &Environment) -> bool {
    SystemFolders::new(&env.folders)
        .refusal(&paths::normalize(path))
        .is_some()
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
        UninstallCommand::Executable { .. }
        | UninstallCommand::Ambiguous { .. }
        | UninstallCommand::NotAnUninstall { .. } => false,
    }
}

/// Whether the program is still registered: its own entry, or an entry with
/// the same key name and display name in another root, which the list merges
/// into the same row.
pub fn is_still_registered(program: &InstalledProgram, env: &Environment) -> bool {
    registry::exists(&program.registry_key)
        || env.uninstall_roots.iter().any(|root| {
            let location = root.child(program.registry_key.name());
            location != program.registry_key
                && registry::open(&location)
                    .and_then(|key| registry::string(&key, "DisplayName"))
                    .is_some_and(|name| name.to_lowercase() == program.name.to_lowercase())
        })
}

/// The entry at `location` as it reads now, without its icon.
pub(crate) fn read_program(
    location: &RegistryLocation,
    env: &Environment,
) -> Option<InstalledProgram> {
    let key = registry::open(location)?;
    Some(read_registration(&key, location.clone(), env))
}

fn read_entry(
    key: &Key,
    location: RegistryLocation,
    env: &Environment,
) -> Option<InstalledProgram> {
    registry::string(key, "DisplayName")?;
    registry::string(key, "UninstallString")?;
    if is_hidden(key) {
        return None;
    }
    let mut program = read_registration(key, location, env);
    program.icon = registry::string(key, "DisplayIcon")
        .and_then(|value| parse_icon(&value))
        .or_else(|| match &program.uninstaller {
            UninstallCommand::Executable { program, .. } => Some(IconSource {
                path: program.clone(),
                index: 0,
            }),
            UninstallCommand::WindowsInstaller { product_code } => msi_product_icon(product_code),
            UninstallCommand::Missing { .. }
            | UninstallCommand::Ambiguous { .. }
            | UninstallCommand::NotAnUninstall { .. } => None,
        });
    Some(program)
}

/// Any uninstall entry, without its icon. A missing display name reads as
/// empty and a missing uninstall command as `Missing`.
fn read_registration(key: &Key, location: RegistryLocation, env: &Environment) -> InstalledProgram {
    let product_code = (registry::u32(key, "WindowsInstaller") == Some(1))
        .then(|| location.name())
        .filter(|name| is_guid(name))
        .map(str::to_owned);
    let uninstaller = match registry::string(key, "UninstallString") {
        Some(command_line) => resolve_command(&command_line, product_code, env),
        None => UninstallCommand::Missing {
            command_line: String::new(),
        },
    };
    InstalledProgram {
        id: ProgramId::of(&location),
        name: registry::string(key, "DisplayName").unwrap_or_default(),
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
        icon: None,
        uninstaller,
        registry_key: location,
    }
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
    // Tabs never appear in file names; they separate words like spaces.
    let expanded = paths::expand_env(command_line.trim()).replace('\t', " ");
    match msiexec_action(&expanded) {
        Some(Msiexec::Product(product_code)) => {
            return UninstallCommand::WindowsInstaller { product_code };
        }
        Some(Msiexec::Other) => {
            return UninstallCommand::NotAnUninstall {
                command_line: command_line.to_owned(),
            };
        }
        Some(Msiexec::Package) | None => {}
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

/// Whether a command-line word is surely an option rather than part of a path:
/// only a word starting with `/`, which can never begin a path segment. Words
/// starting with `-` may be folder names ("-Beta Suite"), so they never end a
/// path; a `-option` ending in `.exe` makes the command ambiguous instead.
fn is_switch(token: &str) -> bool {
    token.starts_with('/')
}

/// What an `msiexec` command line does, read from its action option.
enum Msiexec {
    /// `/X` or `/I` with a product code: runs as `msiexec /X{code}`.
    Product(String),
    /// `/X` with a package file: an uninstall, run as written.
    Package,
    /// Install, repair, patch, or no action recognized: never run.
    Other,
}

/// The action of an `msiexec` command line; `None` for any other program.
fn msiexec_action(command_line: &str) -> Option<Msiexec> {
    let (program, arguments) = match command_line.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?,
        None => command_line.split_once(' ').unwrap_or((command_line, "")),
    };
    let name = Path::new(program.trim()).file_name()?.to_str()?;
    if !(name.eq_ignore_ascii_case("msiexec.exe") || name.eq_ignore_ascii_case("msiexec")) {
        return None;
    }
    let mut words = arguments.split_whitespace();
    while let Some(word) = words.next() {
        let Some(option) = word.strip_prefix(['/', '-']) else {
            continue;
        };
        // An action takes its operand attached (`/X{code}`) or as the next word.
        let action = [
            ("uninstall", true),
            ("package", false),
            ("x", true),
            ("i", false),
        ]
        .into_iter()
        .find_map(|(name, removes)| {
            let rest = option
                .get(..name.len())
                .filter(|head| head.eq_ignore_ascii_case(name))
                .map(|_| &option[name.len()..])?;
            (rest.is_empty() || rest.starts_with('{')).then_some((removes, rest))
        });
        let Some((removes, attached)) = action else {
            if is_other_msiexec_action(option) {
                return Some(Msiexec::Other);
            }
            continue;
        };
        let operand = if attached.is_empty() {
            words.next().unwrap_or_default()
        } else {
            attached
        };
        return Some(match guid(operand.trim_matches('"')) {
            Some(product_code) => Msiexec::Product(product_code),
            None if removes => Msiexec::Package,
            None => Msiexec::Other,
        });
    }
    Some(Msiexec::Other)
}

/// Repair (`/f` and its flags), administrative install, advertise, patch and update.
fn is_other_msiexec_action(option: &str) -> bool {
    let option = option.to_ascii_lowercase();
    ["a", "jm", "ju", "p", "update"].contains(&option.as_str())
        || option
            .strip_prefix('f')
            .is_some_and(|flags| flags.chars().all(|flag| "pocemsuvda".contains(flag)))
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
/// a path that vanished (the words after the existing one hold no `/` option).
/// A planted `C:\Program.exe` never runs the way it would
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
