//! Shared per-user Windows keys whose *value names* identify an executable.
//! Never walk their subtrees or treat the containing key as a removal target.

use std::path::{Path, PathBuf};

use crate::env::{Environment, Hive, RegistryLocation, RegistryView};

// HKCR's per-user MuiCache is backed by HKCU\Software\Classes. Use its
// physical key for both backup and removal, not the merged HKCR view.
const MUI: &str = r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
const KEYS: &[&str] = &[
    r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
    r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Persisted",
    r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    r"Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppSwitched",
    r"Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppLaunch",
    r"Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\ShowJumpView",
    r"Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppBadgeUpdated",
    r"Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\TrayButtonClicked",
    MUI,
];

fn user_root(root: &RegistryLocation) -> bool {
    root.hive == Hive::CurrentUser
        && root.view == RegistryView::Native
        && !root.name().eq_ignore_ascii_case("WOW6432Node")
}

pub(crate) fn locations(env: &Environment) -> impl Iterator<Item = RegistryLocation> + '_ {
    env.software_roots
        .iter()
        .filter(|root| user_root(root))
        .flat_map(|root| KEYS.iter().map(move |suffix| root.child(suffix)))
}

/// Parse only recognized value formats, with the same policy at scan and removal.
/// Bare names, AUMIDs and opaque cache IDs are not evidence of file ownership.
pub(crate) fn executable(
    key: &RegistryLocation,
    name: &str,
    roots: &[RegistryLocation],
) -> Option<PathBuf> {
    let cache = roots
        .iter()
        .filter(|root| user_root(root) && key.hive == root.hive && key.view == root.view)
        .find_map(|root| {
            let prefix = key.path.get(..root.path.len())?;
            if !prefix.eq_ignore_ascii_case(&root.path) {
                return None;
            }
            let suffix = key.path.get(root.path.len()..)?.strip_prefix('\\')?;
            KEYS.iter()
                .copied()
                .find(|allowed| allowed.eq_ignore_ascii_case(suffix))
        })?;
    let name = if cache == MUI {
        let (exe, suffix) = name.rsplit_once('.')?;
        if !["FriendlyAppName", "ApplicationCompany"]
            .iter()
            .any(|known| suffix.eq_ignore_ascii_case(known))
        {
            return None;
        }
        exe
    } else {
        name
    };
    let name = name.strip_prefix(r"\\?\").unwrap_or(name);
    let bytes = name.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || &bytes[1..3] != b":\\" {
        return None;
    }
    // Do not accept device paths, relative components, ADS, command lines or
    // ambiguous Win32 spellings as executable identities.
    if name[3..].split('\\').any(|part| {
        part.is_empty()
            || part.ends_with([' ', '.'])
            || part.contains([':', '/', '"', '<', '>', '|', '?', '*'])
            || part.chars().any(char::is_control)
    }) {
        return None;
    }
    let path = Path::new(name);
    path.extension()?
        .eq_ignore_ascii_case("exe")
        .then(|| path.to_owned())
}
