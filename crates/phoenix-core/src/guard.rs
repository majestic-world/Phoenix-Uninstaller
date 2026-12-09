//! What may never be offered or removed. Used by the scan and again, item by
//! item, right before removal.

use std::path::Path;

use crate::env::{Environment, KnownFolders, RegistryLocation};
use crate::inventory::{InstalledProgram, protected_install_folders};
use crate::{paths, registry, registry_cache};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    DriveRoot,
    /// The Windows folder or anything inside it.
    SystemFolder,
    /// A known folder itself (Program Files, AppData, Documents, ...).
    KnownFolder,
    /// A folder that contains a known folder.
    ContainsKnownFolder,
    /// The install folder or uninstall entry of another installed program,
    /// something inside it or a parent of it.
    OtherProgram,
    ProtectedKey,
}

/// Registry paths (below the hive, lowercase) refused together with everything below them.
const PROTECTED_TREES: [&str; 7] = [
    "system",
    r"software\microsoft",
    r"software\wow6432node\microsoft",
    r"software\classes",
    r"software\wow6432node\classes",
    r"software\policies",
    r"software\wow6432node\policies",
];

/// Registry paths refused themselves; their subkeys may be vendor keys.
const PROTECTED_KEYS: [&str; 3] = ["", "software", r"software\wow6432node"];

/// First segments below a `Software` root that are never vendor keys.
const PROTECTED_SOFTWARE_CHILDREN: [&str; 3] = ["microsoft", "classes", "policies"];

/// Folders no program owns: drive roots, the Windows folder, known folders and
/// their parents. Other users' profiles are laid out like this one, so their
/// roots and the same known folders inside them count too.
pub(crate) struct SystemFolders {
    windows: String,
    known: Vec<String>,
    /// The folder that holds every user profile (`C:\Users`).
    profiles: Option<String>,
    /// This profile's known folders relative to it; `""` is the profile itself.
    in_profile: Vec<String>,
}

impl SystemFolders {
    pub(crate) fn new(folders: &KnownFolders) -> Self {
        let known: Vec<String> = folders
            .all()
            .iter()
            .map(|folder| paths::normalize(folder))
            .collect();
        let profile = paths::normalize(&folders.profile);
        let in_profile = known
            .iter()
            .filter_map(|folder| {
                let rest = folder.strip_prefix(&profile)?;
                (rest.is_empty() || rest.starts_with('\\'))
                    .then(|| rest.trim_start_matches('\\').to_owned())
            })
            .collect();
        Self {
            windows: paths::normalize(&folders.windows),
            known,
            profiles: folders.profile.parent().map(paths::normalize),
            in_profile,
        }
    }

    /// Why the normalized `path` belongs to the system, if it does.
    pub(crate) fn refusal(&self, path: &str) -> Option<Refusal> {
        if paths::is_drive_root(path) {
            return Some(Refusal::DriveRoot);
        }
        if paths::is_within(path, &self.windows) {
            return Some(Refusal::SystemFolder);
        }
        if self.known.iter().any(|known| known == path) {
            return Some(Refusal::KnownFolder);
        }
        if self.known.iter().any(|known| paths::is_within(known, path)) {
            return Some(Refusal::ContainsKnownFolder);
        }
        // Inside any profile: `user\relative`.
        let relative = self
            .profiles
            .as_deref()
            .and_then(|profiles| path.strip_prefix(profiles))
            .and_then(|rest| rest.strip_prefix('\\'))
            .filter(|inside| !inside.is_empty())
            .map(|inside| inside.split_once('\\').map_or("", |(_, relative)| relative))?;
        if self.in_profile.iter().any(|known| known == relative) {
            return Some(Refusal::KnownFolder);
        }
        self.in_profile
            .iter()
            .any(|known| paths::is_within(known, relative))
            .then_some(Refusal::ContainsKnownFolder)
    }
}

pub struct Guard {
    system: SystemFolders,
    other_programs: Vec<String>,
    /// Uninstall entries and display names of the programs that stay installed.
    installed_entries: Vec<(RegistryLocation, String)>,
    uninstall_roots: Vec<RegistryLocation>,
    software_roots: Vec<RegistryLocation>,
}

impl Guard {
    /// `installed` are the programs that stay installed; their install folders
    /// (and the folders those point to) and their uninstall entries are protected.
    pub fn new(env: &Environment, installed: &[InstalledProgram]) -> Self {
        Self {
            system: SystemFolders::new(&env.folders),
            other_programs: installed
                .iter()
                .flat_map(|program| protected_install_folders(program, env))
                .collect(),
            installed_entries: installed
                .iter()
                .map(|program| (program.registry_key.clone(), program.name.clone()))
                .collect(),
            uninstall_roots: env.uninstall_roots.clone(),
            software_roots: env.software_roots.clone(),
        }
    }

    /// Checks the path as written and, for an existing item, where it really is
    /// (short names expanded, parent junctions followed): an 8.3 alias of a
    /// protected folder is refused like its long name.
    pub fn check_path(&self, path: &Path) -> Result<(), Refusal> {
        self.check_normalized(&paths::normalize(path))?;
        match paths::real_location(path) {
            Some(real) => self.check_normalized(&paths::normalize(&real)),
            None => Ok(()),
        }
    }

    fn check_normalized(&self, path: &str) -> Result<(), Refusal> {
        if let Some(refusal) = self.system.refusal(path) {
            return Err(refusal);
        }
        if self
            .other_programs
            .iter()
            .any(|other| paths::is_within(path, other) || paths::is_within(other, path))
        {
            return Err(Refusal::OtherProgram);
        }
        Ok(())
    }

    /// Shared keys remain protected by `check_key`; only these specific named
    /// values may be removed, and never if the path belongs to a staying program.
    pub fn check_registry_value(&self, key: &RegistryLocation, name: &str) -> Result<(), Refusal> {
        let path = registry_cache::executable(key, name, &self.software_roots)
            .ok_or(Refusal::ProtectedKey)?;
        self.check_path(&path)
    }

    pub fn check_key(&self, key: &RegistryLocation) -> Result<(), Refusal> {
        // The uninstall entry of a program that is installed (again), or a parent
        // of it. The inventory lists a program registered in both views once, so
        // an entry in another root with the same key and display name counts too,
        // compared the way the inventory deduplicates (Unicode lowercase).
        let is_uninstall_entry = |location: &RegistryLocation| {
            self.uninstall_roots
                .iter()
                .any(|root| location.parent().as_ref() == Some(root))
        };
        let key_display_name =
            || registry::open(key).and_then(|opened| registry::string(&opened, "DisplayName"));
        if self.installed_entries.iter().any(|(entry, name)| {
            entry.is_within(key)
                || key.is_within(entry)
                || (is_uninstall_entry(entry)
                    && is_uninstall_entry(key)
                    && entry.name().to_lowercase() == key.name().to_lowercase()
                    && key_display_name()
                        .is_some_and(|display| display.to_lowercase() == name.to_lowercase()))
        }) {
            return Err(Refusal::OtherProgram);
        }
        // Entries below an uninstall root are uninstall entries, e.g. orphans.
        if self
            .uninstall_roots
            .iter()
            .any(|root| key.is_within(root) && key.path.len() > root.path.len())
        {
            return Ok(());
        }
        let path = key.path.to_lowercase();
        let protected = PROTECTED_KEYS.contains(&path.as_str())
            || PROTECTED_TREES
                .iter()
                .any(|tree| paths::is_within(&path, tree))
            || self.uninstall_roots.iter().any(|root| root == key)
            || self.software_roots.iter().any(|root| {
                key.is_within(root) && {
                    let rest = key
                        .path
                        .get(root.path.len()..)
                        .unwrap_or_default()
                        .to_lowercase();
                    let rest = rest.trim_start_matches('\\');
                    let first = rest.split('\\').next().unwrap_or_default();
                    rest.is_empty()
                        || rest == "wow6432node"
                        || PROTECTED_SOFTWARE_CHILDREN.contains(&first)
                }
            });
        if protected {
            Err(Refusal::ProtectedKey)
        } else {
            Ok(())
        }
    }
}
