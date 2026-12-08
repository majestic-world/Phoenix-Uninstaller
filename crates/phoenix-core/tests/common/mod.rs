//! Shared fixtures: an isolated registry subtree under
//! `HKCU\Software\PhoenixUninstallerTests` and a temporary folder tree.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use phoenix_core::env::{Environment, Hive, KnownFolders, RegistryLocation, RegistryView};
use windows_registry::{CURRENT_USER, Key};

const TEST_ROOT: &str = r"Software\PhoenixUninstallerTests";

pub struct TestRegistry {
    pub path: String,
}

impl TestRegistry {
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let path = format!(
            r"{TEST_ROOT}\{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        CURRENT_USER
            .create(&path)
            .expect("create test registry root");
        Self { path }
    }

    pub fn location(&self, sub: &str) -> RegistryLocation {
        RegistryLocation::new(
            Hive::CurrentUser,
            RegistryView::Native,
            format!(r"{}\{sub}", self.path),
        )
    }

    pub fn create(&self, sub: &str) -> Key {
        CURRENT_USER
            .create(format!(r"{}\{sub}", self.path))
            .expect("create test key")
    }

    pub fn exists(&self, sub: &str) -> bool {
        CURRENT_USER.open(format!(r"{}\{sub}", self.path)).is_ok()
    }
}

impl Drop for TestRegistry {
    fn drop(&mut self) {
        let _ = CURRENT_USER.remove_tree(&self.path);
        // Remove the shared parent once the last test is done; RegDeleteKeyW
        // refuses while another test still has a subtree there.
        let parent = windows::core::HSTRING::from(TEST_ROOT);
        // SAFETY: plain call with a borrowed, NUL-terminated string.
        let _ = unsafe {
            windows::Win32::System::Registry::RegDeleteKeyW(
                windows::Win32::System::Registry::HKEY_CURRENT_USER,
                &parent,
            )
        };
    }
}

/// Writes an uninstall entry under `root\key`.
pub struct Entry {
    key: Key,
}

impl Entry {
    pub fn new(registry: &TestRegistry, root: &str, key: &str) -> Self {
        Self {
            key: registry.create(&format!(r"{root}\{key}")),
        }
    }

    pub fn string(self, name: &str, value: &str) -> Self {
        self.key.set_string(name, value).expect("set string");
        self
    }

    pub fn dword(self, name: &str, value: u32) -> Self {
        self.key.set_u32(name, value).expect("set dword");
        self
    }
}

pub struct TestEnv {
    pub registry: TestRegistry,
    pub dir: tempfile::TempDir,
    pub env: Environment,
}

impl TestEnv {
    /// Environment with uninstall roots `UninstallA` and `UninstallB`, software
    /// roots `SoftwareA` and `SoftwareB`, and every known folder under a temp dir.
    pub fn new() -> Self {
        let registry = TestRegistry::new();
        for root in ["UninstallA", "UninstallB", "SoftwareA", "SoftwareB"] {
            registry.create(root);
        }
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path().to_path_buf();
        let folder = |name: &str| {
            let path = base.join(name);
            std::fs::create_dir_all(&path).expect("create known folder");
            path
        };
        let folders = KnownFolders {
            program_files: folder(r"Program Files"),
            program_files_x86: folder(r"Program Files (x86)"),
            common_files: folder(r"Program Files\Common Files"),
            common_files_x86: folder(r"Program Files (x86)\Common Files"),
            program_data: folder("ProgramData"),
            profile: folder(r"Users\Tester"),
            public_profile: folder(r"Users\Public"),
            roaming_app_data: folder(r"Users\Tester\AppData\Roaming"),
            local_app_data: folder(r"Users\Tester\AppData\Local"),
            local_low_app_data: folder(r"Users\Tester\AppData\LocalLow"),
            user_programs: folder(r"Users\Tester\AppData\Local\Programs"),
            start_menu: folder(r"Users\Tester\AppData\Roaming\Microsoft\Windows\Start Menu"),
            start_menu_programs: folder(
                r"Users\Tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs",
            ),
            common_start_menu: folder(r"ProgramData\Microsoft\Windows\Start Menu"),
            common_start_menu_programs: folder(
                r"ProgramData\Microsoft\Windows\Start Menu\Programs",
            ),
            desktop: folder(r"Users\Tester\Desktop"),
            public_desktop: folder(r"Users\Public\Desktop"),
            documents: folder(r"Users\Tester\Documents"),
            downloads: folder(r"Users\Tester\Downloads"),
            pictures: folder(r"Users\Tester\Pictures"),
            music: folder(r"Users\Tester\Music"),
            videos: folder(r"Users\Tester\Videos"),
            windows: folder("Windows"),
            temp: folder(r"Users\Tester\AppData\Local\Temp"),
        };
        let env = Environment {
            uninstall_roots: vec![
                registry.location("UninstallA"),
                registry.location("UninstallB"),
            ],
            software_roots: vec![
                registry.location("SoftwareA"),
                registry.location("SoftwareB"),
            ],
            folders,
            backup_dir: base.join("Backups"),
        };
        Self { registry, dir, env }
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    /// Creates an empty file (and its parent folders) and returns its path.
    pub fn file(&self, relative: &str) -> PathBuf {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
        path
    }

    pub fn entry(&self, root: &str, key: &str) -> Entry {
        Entry::new(&self.registry, root, key)
    }
}

pub fn display(path: &Path) -> String {
    path.display().to_string()
}
