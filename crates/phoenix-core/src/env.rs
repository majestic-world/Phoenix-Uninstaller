//! The environment every core operation runs against: registry roots, known
//! folders and the backup folder. Production builds it from the real system;
//! tests point it at an isolated registry subtree and a temporary folder.

use std::fmt;
use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_CommonStartMenu, FOLDERID_Desktop, FOLDERID_Documents,
    FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_LocalAppDataLow, FOLDERID_Music,
    FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_ProgramData, FOLDERID_ProgramFiles,
    FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesCommonX86, FOLDERID_ProgramFilesX86,
    FOLDERID_Programs, FOLDERID_Public, FOLDERID_PublicDesktop, FOLDERID_RoamingAppData,
    FOLDERID_StartMenu, FOLDERID_UserProgramFiles, FOLDERID_Videos, FOLDERID_Windows,
    KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};
use windows::core::{GUID, Result as WindowsResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

/// Registry view on 64-bit Windows: the native (64-bit) one or the 32-bit
/// (`WOW6432Node`) one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RegistryView {
    Native,
    Wow32,
}

/// A registry key: hive, view and path below the hive.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RegistryLocation {
    pub hive: Hive,
    pub view: RegistryView,
    pub path: String,
}

impl RegistryLocation {
    pub fn new(hive: Hive, view: RegistryView, path: impl Into<String>) -> Self {
        Self {
            hive,
            view,
            path: path.into().trim_matches('\\').to_owned(),
        }
    }

    pub fn child(&self, name: &str) -> Self {
        let path = if self.path.is_empty() {
            name.to_owned()
        } else {
            format!(r"{}\{name}", self.path)
        };
        Self::new(self.hive, self.view, path)
    }

    /// The last path segment.
    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or_default()
    }

    pub fn parent(&self) -> Option<Self> {
        let (parent, _) = self.path.rsplit_once('\\')?;
        Some(Self::new(self.hive, self.view, parent))
    }

    /// Whether `self` is `ancestor` or below it (case-insensitive).
    pub fn is_within(&self, ancestor: &RegistryLocation) -> bool {
        if self.hive != ancestor.hive || self.view != ancestor.view {
            return false;
        }
        let path = self.path.to_lowercase();
        let base = ancestor.path.to_lowercase();
        base.is_empty()
            || path == base
            || path
                .strip_prefix(&base)
                .is_some_and(|rest| rest.starts_with('\\'))
    }

    /// The path that names this key in the native view: a 32-bit key below
    /// `HKLM\SOFTWARE` lives in `SOFTWARE\WOW6432Node`. Backups use it, so a
    /// double-click import restores the key into the view it came from.
    pub(crate) fn native_path(&self) -> String {
        const SOFTWARE: &str = "SOFTWARE";
        let redirected = self.hive == Hive::LocalMachine && self.view == RegistryView::Wow32;
        match self.path.split_at_checked(SOFTWARE.len()) {
            Some((head, rest))
                if redirected
                    && head.eq_ignore_ascii_case(SOFTWARE)
                    && (rest.is_empty() || rest.starts_with('\\')) =>
            {
                format!(r"{head}\WOW6432Node{rest}")
            }
            _ => self.path.clone(),
        }
    }
}

impl fmt::Display for RegistryLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hive = match self.hive {
            Hive::LocalMachine => "HKEY_LOCAL_MACHINE",
            Hive::CurrentUser => "HKEY_CURRENT_USER",
        };
        write!(f, r"{hive}\{}", self.path)?;
        if self.view == RegistryView::Wow32 {
            write!(f, " (32 bits)")?;
        }
        Ok(())
    }
}

/// Folders the scan looks into and the guard protects.
#[derive(Clone, Debug)]
pub struct KnownFolders {
    pub program_files: PathBuf,
    pub program_files_x86: PathBuf,
    pub common_files: PathBuf,
    pub common_files_x86: PathBuf,
    pub program_data: PathBuf,
    pub profile: PathBuf,
    pub public_profile: PathBuf,
    pub roaming_app_data: PathBuf,
    pub local_app_data: PathBuf,
    pub local_low_app_data: PathBuf,
    /// `%LOCALAPPDATA%\Programs`, where per-user installers put programs.
    pub user_programs: PathBuf,
    pub start_menu: PathBuf,
    pub start_menu_programs: PathBuf,
    pub common_start_menu: PathBuf,
    pub common_start_menu_programs: PathBuf,
    pub desktop: PathBuf,
    pub public_desktop: PathBuf,
    pub documents: PathBuf,
    pub downloads: PathBuf,
    pub pictures: PathBuf,
    pub music: PathBuf,
    pub videos: PathBuf,
    pub windows: PathBuf,
    /// The user's temporary folder.
    pub temp: PathBuf,
}

impl KnownFolders {
    pub fn system_dir(&self) -> PathBuf {
        self.windows.join("System32")
    }

    /// Every known folder; the guard never removes any of them.
    pub fn all(&self) -> [&PathBuf; 24] {
        [
            &self.program_files,
            &self.program_files_x86,
            &self.common_files,
            &self.common_files_x86,
            &self.program_data,
            &self.profile,
            &self.public_profile,
            &self.roaming_app_data,
            &self.local_app_data,
            &self.local_low_app_data,
            &self.user_programs,
            &self.start_menu,
            &self.start_menu_programs,
            &self.common_start_menu,
            &self.common_start_menu_programs,
            &self.desktop,
            &self.public_desktop,
            &self.documents,
            &self.downloads,
            &self.pictures,
            &self.music,
            &self.videos,
            &self.windows,
            &self.temp,
        ]
    }

    fn system() -> WindowsResult<Self> {
        Ok(Self {
            program_files: known_folder(&FOLDERID_ProgramFiles)?,
            program_files_x86: known_folder(&FOLDERID_ProgramFilesX86)?,
            common_files: known_folder(&FOLDERID_ProgramFilesCommon)?,
            common_files_x86: known_folder(&FOLDERID_ProgramFilesCommonX86)?,
            program_data: known_folder(&FOLDERID_ProgramData)?,
            profile: known_folder(&FOLDERID_Profile)?,
            public_profile: known_folder(&FOLDERID_Public)?,
            roaming_app_data: known_folder(&FOLDERID_RoamingAppData)?,
            local_app_data: known_folder(&FOLDERID_LocalAppData)?,
            local_low_app_data: known_folder(&FOLDERID_LocalAppDataLow)?,
            user_programs: known_folder(&FOLDERID_UserProgramFiles)?,
            start_menu: known_folder(&FOLDERID_StartMenu)?,
            start_menu_programs: known_folder(&FOLDERID_Programs)?,
            common_start_menu: known_folder(&FOLDERID_CommonStartMenu)?,
            common_start_menu_programs: known_folder(&FOLDERID_CommonPrograms)?,
            desktop: known_folder(&FOLDERID_Desktop)?,
            public_desktop: known_folder(&FOLDERID_PublicDesktop)?,
            documents: known_folder(&FOLDERID_Documents)?,
            downloads: known_folder(&FOLDERID_Downloads)?,
            pictures: known_folder(&FOLDERID_Pictures)?,
            music: known_folder(&FOLDERID_Music)?,
            videos: known_folder(&FOLDERID_Videos)?,
            windows: known_folder(&FOLDERID_Windows)?,
            temp: std::env::temp_dir(),
        })
    }
}

fn known_folder(id: &GUID) -> WindowsResult<PathBuf> {
    // SAFETY: the returned buffer is copied and then freed with CoTaskMemFree.
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None)?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(PathBuf::from(
            path.map_err(|_| windows::core::Error::empty())?,
        ))
    }
}

#[derive(Clone, Debug)]
pub struct Environment {
    /// Keys whose subkeys are uninstall entries, in precedence order.
    pub uninstall_roots: Vec<RegistryLocation>,
    /// `Software` keys searched for leftovers.
    pub software_roots: Vec<RegistryLocation>,
    pub folders: KnownFolders,
    /// Where `.reg` backups of removed keys are written.
    pub backup_dir: PathBuf,
}

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

impl Environment {
    /// The real system: HKLM (64 and 32-bit views) and HKCU.
    pub fn system() -> WindowsResult<Self> {
        let folders = KnownFolders::system()?;
        let backup_dir = folders
            .local_app_data
            .join("Phoenix Uninstaller")
            .join("backups");
        Ok(Self {
            uninstall_roots: vec![
                RegistryLocation::new(Hive::LocalMachine, RegistryView::Native, UNINSTALL),
                RegistryLocation::new(Hive::LocalMachine, RegistryView::Wow32, UNINSTALL),
                RegistryLocation::new(Hive::CurrentUser, RegistryView::Native, UNINSTALL),
            ],
            software_roots: vec![
                RegistryLocation::new(Hive::LocalMachine, RegistryView::Native, "SOFTWARE"),
                RegistryLocation::new(Hive::LocalMachine, RegistryView::Wow32, "SOFTWARE"),
                RegistryLocation::new(Hive::CurrentUser, RegistryView::Native, "SOFTWARE"),
                RegistryLocation::new(
                    Hive::CurrentUser,
                    RegistryView::Native,
                    r"SOFTWARE\WOW6432Node",
                ),
            ],
            folders,
            backup_dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Hive, RegistryLocation, RegistryView};

    #[test]
    fn backups_name_32_bit_machine_keys_by_their_wow6432node_path() {
        let key = |hive, view, path| RegistryLocation::new(hive, view, path).native_path();
        assert_eq!(
            key(
                Hive::LocalMachine,
                RegistryView::Wow32,
                r"SOFTWARE\Vendor\App"
            ),
            r"SOFTWARE\WOW6432Node\Vendor\App"
        );
        assert_eq!(
            key(Hive::LocalMachine, RegistryView::Native, r"SOFTWARE\Vendor"),
            r"SOFTWARE\Vendor"
        );
        assert_eq!(
            key(Hive::CurrentUser, RegistryView::Wow32, r"Software\Vendor"),
            r"Software\Vendor"
        );
        assert_eq!(
            key(Hive::LocalMachine, RegistryView::Wow32, r"SOFTWAREX\Vendor"),
            r"SOFTWAREX\Vendor"
        );
    }
}
