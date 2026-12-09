//! Leftover scan: what an uninstalled program left behind. Nothing here removes
//! anything; every result is filtered by the guard before it is returned.

mod cache_values;

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_UNCPRIORITY, ShellLink};
use windows::core::{HSTRING, Interface};

use crate::com::Apartment;
use crate::env::{Environment, RegistryLocation};
use crate::guard::Guard;
use crate::inventory::{InstalledProgram, ProgramId, guid, load_registrations};
use crate::matching::{NameMatch, ProductNames, is_publisher_name, match_name, normalize_item};
use crate::uninstall::ProgramSnapshot;
use crate::{paths, registry};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LeftoverKind {
    Folder,
    File,
    Registry,
    Shortcut,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Location {
    Path(PathBuf),
    Registry(RegistryLocation),
    /// A single named value, never the shared key that contains it.
    RegistryValue {
        key: RegistryLocation,
        name: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confidence {
    Low,
    Medium,
    High,
}

/// Why an item was offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// The program's own install folder is still there.
    InstallFolder,
    /// Folder of the uninstaller or icon, outside the install folder, named
    /// after the program or by a GUID.
    RelatedFolder,
    NameMatches,
    NameSimilar,
    /// A registry value points into the install folder.
    ExplicitReference,
    /// A per-user Windows cache value identifies the executable or its installer.
    ExecutableReference,
    /// A shortcut points into the program's folders.
    ShortcutTarget,
    /// A shortcut named after the program whose target no longer exists.
    BrokenShortcut,
    /// The program's uninstall entry is still registered.
    UninstallEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderContents {
    /// Files relative to the leftover folder, ordered by parent and then basename.
    pub files: Vec<PathBuf>,
    /// Some entries could not be read; reparse points are intentionally omitted.
    pub incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    pub program: ProgramId,
    pub kind: LeftoverKind,
    pub location: Location,
    pub confidence: Confidence,
    pub reason: Reason,
    /// Bytes on disk for files and folders.
    pub size: Option<u64>,
    /// Read-only preview; descendants are not separate removal targets.
    pub contents: Option<Arc<FolderContents>>,
}

/// Deepest level below a scan root that is looked at (0 = direct children).
const MAX_LEVEL: usize = 2;
/// Folders deeper than this inside the Start Menu are not searched for shortcuts.
const SHORTCUT_DEPTH: usize = 3;
/// Registry keys skipped directly below a `Software` root.
const SKIPPED_SOFTWARE_KEYS: [&str; 7] = [
    "microsoft",
    "windows",
    "classes",
    "clients",
    "registeredapplications",
    "wow6432node",
    "policies",
];

/// The scan announces each phase as it starts, including when no candidates match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanPhase {
    Folders,
    Registry,
    Shortcuts,
    Review,
}

/// Scans for leftovers of `snapshot`. Every other registered program, hidden
/// components included, is protected; the snapshot's own entry, when still
/// registered, is not treated as another program.
pub fn scan_leftovers(
    snapshot: &ProgramSnapshot,
    env: &Environment,
    mut entering: impl FnMut(ScanPhase),
) -> Vec<Leftover> {
    let _apartment = Apartment::enter();
    let others: Vec<InstalledProgram> = load_registrations(env)
        .into_iter()
        .filter(|p| p.id != snapshot.id)
        .collect();
    let guard = Guard::new(env, &others);
    let scan = Scan::new(snapshot, &others, &guard, env);
    let mut found = Vec::new();
    entering(ScanPhase::Folders);
    scan.install_folders(&mut found);
    scan.folders(&mut found);
    entering(ScanPhase::Registry);
    scan.registry(&mut found);
    scan.uninstall_entry(&mut found);
    entering(ScanPhase::Shortcuts);
    scan.shortcuts(&mut found);
    entering(ScanPhase::Review);
    found.retain(|leftover| match &leftover.location {
        Location::Path(path) => guard.check_path(path).is_ok(),
        Location::Registry(key) => guard.check_key(key).is_ok(),
        Location::RegistryValue { key, name } => guard.check_registry_value(key, name).is_ok(),
    });
    let mut found = outermost(found);
    for leftover in &mut found {
        if let Location::Path(path) = &leftover.location {
            leftover.size = Some(if leftover.kind == LeftoverKind::Folder {
                let mut files = Vec::new();
                let (size, incomplete) = paths::walk_directory(path, |dir, entry| {
                    let parent = dir.strip_prefix(path).expect("directory below scan root");
                    files.push(parent.join(entry.file_name()));
                });
                files.sort_unstable_by(|a, b| {
                    a.parent()
                        .cmp(&b.parent())
                        .then_with(|| a.file_name().cmp(&b.file_name()))
                });
                leftover.contents = Some(Arc::new(FolderContents { files, incomplete }));
                size
            } else {
                file_size(path)
            });
        }
    }
    sort_for_review(&mut found);
    found
}

/// The leftovers of several scans as one review: an item another program's
/// scan already covers (inside one of its folders or keys) is dropped, so a
/// folder selected for removal never takes along a separate item left unchecked.
pub fn combine_scans(scans: impl IntoIterator<Item = Vec<Leftover>>) -> Vec<Leftover> {
    let mut combined = outermost(scans.into_iter().flatten().collect());
    sort_for_review(&mut combined);
    combined
}

fn sort_for_review(found: &mut [Leftover]) {
    found.sort_by(|a, b| {
        (a.kind, Reverse(a.confidence))
            .cmp(&(b.kind, Reverse(b.confidence)))
            .then_with(|| location_text(&a.location).cmp(&location_text(&b.location)))
    });
}

struct Scan<'a> {
    snapshot: &'a ProgramSnapshot,
    names: ProductNames,
    env: &'a Environment,
    /// Protects the other programs; shortcuts into their folders are theirs.
    guard: &'a Guard,
    /// Normalized display names of the other installed programs.
    other_names: Vec<String>,
    install: Option<String>,
    /// Related folders that belong to this program (see `owned_related_folders`).
    owned_related: Vec<PathBuf>,
    /// Normalized install folder: shortcut targets inside it are leftovers.
    program_folders: Vec<String>,
    known_folders: Vec<String>,
}

impl<'a> Scan<'a> {
    fn new(
        snapshot: &'a ProgramSnapshot,
        others: &[InstalledProgram],
        guard: &'a Guard,
        env: &'a Environment,
    ) -> Self {
        let names = ProductNames::new(&snapshot.name, snapshot.publisher.as_deref());
        // Every other program counts, editions included: a folder that "Product
        // Pro" may use too must not look like a sure leftover of "Product".
        let other_names = others
            .iter()
            .map(|other| ProductNames::new(&other.name, None).product)
            .collect();
        let install = snapshot.install_location.as_deref().map(paths::normalize);
        let owned_related = owned_related_folders(snapshot, &names);
        let program_folders = install.iter().cloned().collect();
        Self {
            snapshot,
            names,
            env,
            guard,
            other_names,
            install,
            owned_related,
            program_folders,
            known_folders: env
                .folders
                .all()
                .iter()
                .map(|folder| paths::normalize(folder))
                .collect(),
        }
    }

    fn leftover(
        &self,
        kind: LeftoverKind,
        location: Location,
        confidence: Confidence,
        reason: Reason,
    ) -> Leftover {
        Leftover {
            program: self.snapshot.id.clone(),
            kind,
            location,
            confidence,
            reason,
            size: None,
            contents: None,
        }
    }

    fn install_folders(&self, found: &mut Vec<Leftover>) {
        if let Some(install) = self
            .snapshot
            .install_location
            .as_ref()
            .filter(|path| path.is_dir())
        {
            found.push(self.leftover(
                LeftoverKind::Folder,
                Location::Path(install.clone()),
                Confidence::High,
                Reason::InstallFolder,
            ));
        }
        for folder in self.owned_related.iter().filter(|path| path.is_dir()) {
            found.push(self.leftover(
                LeftoverKind::Folder,
                Location::Path(folder.clone()),
                Confidence::Medium,
                Reason::RelatedFolder,
            ));
        }
    }

    /// Scores an item name found `level` levels below a scan root whose direct
    /// parent is named `parent`. `None` when the name does not match well enough.
    fn score_name(&self, item: &str, parent: &str, level: usize) -> Option<(i32, Reason)> {
        let matched = match_name(&self.names, item)?;
        let (mut score, reason) = match matched {
            NameMatch::Exact => (4, Reason::NameMatches),
            NameMatch::Similar => (1, Reason::NameSimilar),
        };
        score += 1 - level as i32;
        if level == 0 {
            // Directly inside a known folder (AppData, Program Files, Software, ...).
            score += 1;
        } else if self
            .names
            .publisher
            .as_deref()
            .is_some_and(|publisher| normalize_item(parent) == publisher)
        {
            score += 2;
        }
        if is_publisher_name(&self.names, item) {
            score -= 3;
        }
        let item = normalize_item(item);
        if self
            .other_names
            .iter()
            .any(|other| other.contains(item.as_str()))
        {
            score -= 3;
        }
        Some((score, reason))
    }

    fn folders(&self, found: &mut Vec<Leftover>) {
        let f = &self.env.folders;
        let roots = [
            &f.program_files,
            &f.program_files_x86,
            &f.common_files,
            &f.common_files_x86,
            &f.program_data,
            &f.roaming_app_data,
            &f.local_app_data,
            &f.local_low_app_data,
            &f.user_programs,
            &f.start_menu_programs,
            &f.common_start_menu_programs,
        ];
        for root in roots {
            self.walk_folder(root, 0, found);
        }
    }

    fn walk_folder(&self, dir: &Path, level: usize, found: &mut Vec<Leftover>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let parent = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if paths::is_reparse_point(&metadata) {
                continue;
            }
            let path = entry.path();
            let normalized = paths::normalize(&path);
            if self.known_folders.contains(&normalized)
                || self
                    .install
                    .as_deref()
                    .is_some_and(|install| paths::is_within(&normalized, install))
            {
                continue;
            }
            let is_dir = metadata.is_dir();
            let name = if is_dir {
                entry.file_name().to_string_lossy().into_owned()
            } else {
                // Shortcuts are judged by their target in `shortcuts`.
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                    || level > 1
                {
                    continue;
                }
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            match self
                .score_name(&name, &parent, level)
                .and_then(|(score, reason)| Some((confidence(score)?, reason)))
            {
                Some((confidence, reason)) => {
                    let kind = if is_dir {
                        LeftoverKind::Folder
                    } else {
                        LeftoverKind::File
                    };
                    found.push(self.leftover(kind, Location::Path(path), confidence, reason));
                }
                None if is_dir && level < MAX_LEVEL => self.walk_folder(&path, level + 1, found),
                None => {}
            }
        }
    }

    fn registry(&self, found: &mut Vec<Leftover>) {
        for root in &self.env.software_roots {
            self.walk_key(root, 0, found);
        }
        self.cache_values(found);
    }

    fn walk_key(&self, location: &RegistryLocation, level: usize, found: &mut Vec<Leftover>) {
        let Some(key) = registry::open(location) else {
            return;
        };
        for name in registry::subkey_names(&key) {
            if level == 0 && SKIPPED_SOFTWARE_KEYS.contains(&name.to_lowercase().as_str()) {
                continue;
            }
            let child = location.child(&name);
            let explicit = self.owned_by_reference(&child);
            let named = self
                .score_name(&name, location.name(), level)
                .and_then(|(score, reason)| Some((confidence(score)?, reason)));
            let offered = match (explicit, named) {
                (true, _) => Some((Confidence::High, Reason::ExplicitReference)),
                (false, named) => named,
            };
            match offered {
                Some((confidence, reason)) => {
                    found.push(self.leftover(
                        LeftoverKind::Registry,
                        Location::Registry(child),
                        confidence,
                        reason,
                    ));
                }
                None if level < MAX_LEVEL => self.walk_key(&child, level + 1, found),
                None => {}
            }
        }
    }

    /// Whether a key unrelated by name belongs to this program by what it holds:
    /// a value points into the install folder, no value points to a path
    /// elsewhere and there are no subkeys. A vendor key that also holds other
    /// products' settings or subkeys is never offered as a whole for one value.
    fn owned_by_reference(&self, location: &RegistryLocation) -> bool {
        let (Some(install), Some(key)) = (self.install.as_deref(), registry::open(location)) else {
            return false;
        };
        if !registry::subkey_names(&key).is_empty() {
            return false;
        }
        let mut references = false;
        for value in registry::string_values(&key) {
            let value = Path::new(value.trim().trim_matches('"'));
            if !value.is_absolute() {
                continue;
            }
            if paths::is_within(&paths::normalize(value), install) {
                references = true;
            } else {
                return false;
            }
        }
        references
    }

    fn shortcuts(&self, found: &mut Vec<Leftover>) {
        let f = &self.env.folders;
        for (dir, depth) in [
            (&f.start_menu_programs, SHORTCUT_DEPTH),
            (&f.common_start_menu_programs, SHORTCUT_DEPTH),
            (&f.desktop, 0),
            (&f.public_desktop, 0),
        ] {
            self.walk_shortcuts(dir, depth, found);
        }
    }

    fn walk_shortcuts(&self, dir: &Path, depth: usize, found: &mut Vec<Leftover>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if paths::is_reparse_point(&metadata) {
                continue;
            }
            let path = entry.path();
            if metadata.is_dir() {
                if depth > 0 {
                    self.walk_shortcuts(&path, depth - 1, found);
                }
                continue;
            }
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let Some(target) = shortcut_target(&path) else {
                continue;
            };
            let normalized = paths::normalize(&target);
            let offered = if self.guard.check_path(&target).is_err() {
                // The target belongs to a program that stays installed (it may
                // live inside this program's folder) or to Windows.
                None
            } else if self
                .program_folders
                .iter()
                .any(|folder| paths::is_within(&normalized, folder))
            {
                Some((Confidence::High, Reason::ShortcutTarget))
            } else {
                let stem = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (!target.exists() && match_name(&self.names, &stem).is_some())
                    .then_some((Confidence::Medium, Reason::BrokenShortcut))
            };
            if let Some((confidence, reason)) = offered {
                found.push(self.leftover(
                    LeftoverKind::Shortcut,
                    Location::Path(path),
                    confidence,
                    reason,
                ));
            }
        }
    }

    fn uninstall_entry(&self, found: &mut Vec<Leftover>) {
        if registry::exists(&self.snapshot.registry_key) {
            found.push(self.leftover(
                LeftoverKind::Registry,
                Location::Registry(self.snapshot.registry_key.clone()),
                Confidence::High,
                Reason::UninstallEntry,
            ));
        }
    }
}

/// Related folders (uninstaller, icon) that belong to the program. They may
/// live in a shared folder (a tools folder, an icon library, a cache of many
/// installers), so only folders named after the program or by a GUID (a
/// per-product package cache) count.
fn owned_related_folders(snapshot: &ProgramSnapshot, names: &ProductNames) -> Vec<PathBuf> {
    snapshot
        .related_folders
        .iter()
        .filter(|folder| {
            folder
                .file_name()
                .map(|name| name.to_string_lossy())
                .is_some_and(|name| guid(&name).is_some() || match_name(names, &name).is_some())
        })
        .cloned()
        .collect()
}

/// Score bands; below the minimum an item is not offered.
fn confidence(score: i32) -> Option<Confidence> {
    match score {
        6.. => Some(Confidence::High),
        4..=5 => Some(Confidence::Medium),
        2..=3 => Some(Confidence::Low),
        _ => None,
    }
}

/// Drops items inside another offered item and keeps the strongest duplicate.
fn outermost(mut found: Vec<Leftover>) -> Vec<Leftover> {
    found.sort_by_key(|leftover| Reverse(leftover.confidence));
    let mut kept: Vec<Leftover> = Vec::new();
    for leftover in found {
        let covered = kept
            .iter()
            .any(|outer| contains(&outer.location, &leftover.location));
        if !covered {
            kept.retain(|inner| !contains(&leftover.location, &inner.location));
            kept.push(leftover);
        }
    }
    kept
}

fn contains(outer: &Location, inner: &Location) -> bool {
    match (outer, inner) {
        (Location::Path(outer), Location::Path(inner)) => {
            paths::is_within(&paths::normalize(inner), &paths::normalize(outer))
        }
        (
            Location::Registry(outer),
            Location::Registry(inner) | Location::RegistryValue { key: inner, .. },
        ) => inner.is_within(outer),
        (
            Location::RegistryValue { key: a, name: x },
            Location::RegistryValue { key: b, name: y },
        ) => a == b && x.eq_ignore_ascii_case(y),
        _ => false,
    }
}

fn location_text(location: &Location) -> String {
    match location {
        Location::Path(path) => path.display().to_string().to_lowercase(),
        Location::Registry(key) => key.to_string().to_lowercase(),
        Location::RegistryValue { key, name } => format!("{key} | {name}").to_lowercase(),
    }
}

fn file_size(path: &Path) -> u64 {
    std::fs::symlink_metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

/// The path a `.lnk` points to. Requires a COM apartment on the calling thread.
fn shortcut_target(link: &Path) -> Option<PathBuf> {
    // SAFETY: COM objects are released when dropped; the buffer is local.
    unsafe {
        let shell_link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell_link
            .cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(link.as_os_str()), STGM_READ)
            .ok()?;
        let mut buffer = [0u16; 1024];
        shell_link
            .GetPath(&mut buffer, std::ptr::null_mut(), SLGP_UNCPRIORITY.0 as u32)
            .ok()?;
        let length = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        (length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
    }
}
