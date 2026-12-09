mod common;

use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::TestEnv;
use phoenix_core::env::RegistryLocation;
use phoenix_core::guard::Refusal;
use phoenix_core::inventory::{InstalledProgram, ProgramId, load_programs};
use phoenix_core::leftovers::{Confidence, Leftover, LeftoverKind, Location, Reason};
use phoenix_core::removal::{RemovalReport, RemovalResult, remove_leftovers};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_registry::Type;

const STORE: &str =
    r"SoftwareA\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
const MUI: &str = r"SoftwareA\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";

fn path_leftover(path: &Path, kind: LeftoverKind) -> Leftover {
    Leftover {
        program: ProgramId::new("gone"),
        kind,
        location: Location::Path(path.to_path_buf()),
        confidence: Confidence::High,
        reason: Reason::NameMatches,
        size: None,
        contents: None,
    }
}

fn key_leftover(key: RegistryLocation) -> Leftover {
    Leftover {
        program: ProgramId::new("gone"),
        kind: LeftoverKind::Registry,
        location: Location::Registry(key),
        confidence: Confidence::High,
        reason: Reason::NameMatches,
        size: None,
        contents: None,
    }
}

fn value_leftover(t: &TestEnv, key: &str, name: &str) -> Leftover {
    Leftover {
        program: ProgramId::new("gone"),
        kind: LeftoverKind::Registry,
        location: Location::RegistryValue {
            key: t.registry.location(key),
            name: name.to_owned(),
        },
        confidence: Confidence::High,
        reason: Reason::ExecutableReference,
        size: None,
        contents: None,
    }
}

fn remove(t: &TestEnv, items: &[Leftover]) -> RemovalReport {
    remove_leftovers(items, &t.env)
}

fn dir_with_file(t: &TestEnv, relative: &str) -> PathBuf {
    t.file(&format!(r"{relative}\data.txt"))
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn removes_only_the_selected_files_and_folders() {
    let t = TestEnv::new();
    let folder = dir_with_file(&t, r"Users\Tester\AppData\Roaming\Gone App");
    let file = t.file(r"ProgramData\gone-app.ini");
    let kept = dir_with_file(&t, r"Users\Tester\AppData\Roaming\Gone App Sibling");

    let report = remove(
        &t,
        &[
            path_leftover(&folder, LeftoverKind::Folder),
            path_leftover(&file, LeftoverKind::File),
        ],
    );

    let results: Vec<&RemovalResult> = report.items.iter().map(|(_, result)| result).collect();
    assert_eq!(results, [&RemovalResult::Removed, &RemovalResult::Removed]);
    assert!(!folder.exists() && !file.exists());
    assert!(kept.join("data.txt").exists());
}

#[test]
fn a_junction_is_removed_as_a_link_and_its_target_is_kept() {
    let t = TestEnv::new();
    let target = dir_with_file(&t, r"Users\Tester\Documents\Real Data");
    let link = t.path(r"Users\Tester\AppData\Local\Gone App Link");
    let output = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .unwrap();
    assert!(output.status.success());

    let report = remove(&t, &[path_leftover(&link, LeftoverKind::Folder)]);

    assert_eq!(report.items[0].1, RemovalResult::Unlinked);
    assert!(
        std::fs::symlink_metadata(&link).is_err(),
        "link still exists"
    );
    assert!(
        target.join("data.txt").exists(),
        "the junction target was deleted"
    );
}

#[test]
fn items_already_gone_are_reported_as_such() {
    let t = TestEnv::new();

    let report = remove(
        &t,
        &[
            path_leftover(&t.path(r"ProgramData\never-existed"), LeftoverKind::Folder),
            key_leftover(t.registry.location(r"SoftwareA\NeverExisted")),
        ],
    );

    assert!(
        report
            .items
            .iter()
            .all(|(_, result)| *result == RemovalResult::AlreadyGone)
    );
}

#[test]
fn each_item_is_checked_again_by_the_guard() {
    let t = TestEnv::new();
    let install = dir_with_file(&t, r"Program Files\Now Installed");
    let exe = t.file(r"Program Files\Now Installed\u.exe");
    t.entry("UninstallA", "NowInstalled")
        .string("DisplayName", "Now Installed")
        .string("InstallLocation", &install.display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let roaming = t.env.folders.roaming_app_data.clone();
    t.registry.create(r"SoftwareA\Microsoft");

    let report = remove(
        &t,
        &[
            path_leftover(&install, LeftoverKind::Folder),
            path_leftover(&roaming, LeftoverKind::Folder),
            key_leftover(t.registry.location(r"SoftwareA\Microsoft")),
        ],
    );

    let results: Vec<&RemovalResult> = report.items.iter().map(|(_, result)| result).collect();
    assert_eq!(
        results,
        [
            &RemovalResult::Refused(Refusal::OtherProgram),
            &RemovalResult::Refused(Refusal::KnownFolder),
            &RemovalResult::Refused(Refusal::ProtectedKey),
        ]
    );
    assert!(install.join("data.txt").exists() && roaming.exists());
}

#[test]
fn registry_keys_are_backed_up_before_they_are_deleted() {
    let t = TestEnv::new();
    let key = t.registry.create(r"SoftwareA\Gone Vendor\Gone App");
    key.set_string("Marker", "phoenix-backup-check").unwrap();
    drop(key);

    let report = remove(
        &t,
        &[key_leftover(
            t.registry.location(r"SoftwareA\Gone Vendor\Gone App"),
        )],
    );

    assert_eq!(report.items[0].1, RemovalResult::Removed);
    assert!(!t.registry.exists(r"SoftwareA\Gone Vendor\Gone App"));
    assert!(
        t.registry.exists(r"SoftwareA\Gone Vendor"),
        "removed more than the selected key"
    );
    let backups = report.backup_folder.expect("backup folder");
    assert!(backups.starts_with(&t.env.backup_dir));
    let backup = std::fs::read_dir(&backups)
        .unwrap()
        .next()
        .expect("a .reg file")
        .unwrap()
        .path();
    assert_eq!(backup.extension().unwrap(), "reg");
    let bytes = std::fs::read(&backup).unwrap();
    let text = String::from_utf16_lossy(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect::<Vec<_>>(),
    );
    assert!(
        text.contains("phoenix-backup-check"),
        "backup misses the key values: {text}"
    );
}

#[test]
fn value_backups_import_with_the_original_type_and_bytes_without_restoring_neighbors() {
    let t = TestEnv::new();
    let store = t.registry.create(STORE);
    let mui = t.registry.create(MUI);
    let exe = t
        .path(r"Users\Tester\Downloads\Ação-Setup.exe")
        .display()
        .to_string();
    let label = format!("{exe}.FriendlyAppName");
    let neighbor = format!("{exe}.ApplicationCompany");
    let bytes: Vec<u8> = (0..=255).collect();
    store.set_bytes(&exe, Type::Bytes, &bytes).unwrap();
    mui.set_string(&label, "Ação \"edição\" 𠀀\r\nSegunda linha")
        .unwrap();
    mui.set_string(&neighbor, "Original company").unwrap();
    let original = mui.get_value(&label).unwrap();

    let report = remove(
        &t,
        &[
            value_leftover(&t, STORE, &exe),
            value_leftover(&t, MUI, &label),
        ],
    );

    for (_, result) in report.items {
        assert_eq!(result, RemovalResult::Removed);
    }
    assert!(t.registry.exists(STORE) && t.registry.exists(MUI));
    assert_eq!(
        store.get_value(&exe).unwrap_err().code(),
        ERROR_FILE_NOT_FOUND.to_hresult()
    );
    assert_eq!(
        mui.get_value(&label).unwrap_err().code(),
        ERROR_FILE_NOT_FOUND.to_hresult()
    );
    assert_eq!(mui.get_string(&neighbor).unwrap(), "Original company");
    mui.set_string(&neighbor, "New company").unwrap();

    let reg = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\reg.exe");
    let mut files: Vec<_> = std::fs::read_dir(report.backup_folder.unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    assert_eq!(files.len(), 2);
    for path in files {
        let backup = std::fs::read(&path).unwrap();
        assert!(backup.starts_with(&[0xff, 0xfe]), "missing UTF-16LE BOM");
        let output = Command::new(&reg)
            .arg("import")
            .arg(path)
            .arg("/reg:64")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(store.get_type(&exe).unwrap(), Type::Bytes);
    assert_eq!(store.get_bytes(&exe).unwrap(), bytes);
    assert_eq!(mui.get_value(&label).unwrap(), original);
    assert_eq!(mui.get_string(&neighbor).unwrap(), "New company");
}

#[test]
fn missing_cache_values_are_not_backed_up_and_missing_keys_are_not_created() {
    let t = TestEnv::new();
    let exe = t
        .path(r"Users\Tester\Downloads\Gone.exe")
        .display()
        .to_string();
    let store = t.registry.create(STORE);
    store.set_string("Neighbor", "Keep me").unwrap();

    let report = remove(
        &t,
        &[
            value_leftover(&t, STORE, &exe),
            value_leftover(&t, MUI, &format!("{exe}.FriendlyAppName")),
        ],
    );

    for (_, result) in report.items {
        assert_eq!(result, RemovalResult::AlreadyGone);
    }
    assert_eq!(report.backup_folder, None);
    assert_eq!(store.get_string("Neighbor").unwrap(), "Keep me");
    assert!(!t.registry.exists(MUI));
}

#[test]
fn a_failed_value_backup_leaves_the_selected_value_untouched() {
    let mut t = TestEnv::new();
    t.env.backup_dir = t.file("not-a-folder");
    let store = t.registry.create(STORE);
    let exe = t
        .path(r"Users\Tester\Downloads\Gone.exe")
        .display()
        .to_string();
    store.set_u32(&exe, 123).unwrap();

    let report = remove(&t, &[value_leftover(&t, STORE, &exe)]);

    assert!(matches!(report.items[0].1, RemovalResult::Failed(_)));
    assert_eq!(store.get_u32(&exe).unwrap(), 123);
}

#[test]
fn unrepresentable_value_names_and_malformed_string_data_are_not_removed() {
    let t = TestEnv::new();
    let store = t.registry.create(STORE);
    let exe = t
        .path(r"Users\Tester\Downloads\Gone.exe")
        .display()
        .to_string();
    let multiline = format!("{exe}\r\ninjected.exe");
    store.set_u32(&multiline, 12).unwrap();
    // RegSetValueExW can include a NUL immediately after the supplied slice.
    // Keep a non-NUL code unit there so the stored REG_SZ is truly unterminated.
    let payload = b"x\0y\0";
    store
        .set_bytes(&exe, Type::Other(1), &payload[..2])
        .unwrap();
    assert_eq!(&*store.get_value(&exe).unwrap(), b"x\0");

    let report = remove(
        &t,
        &[
            value_leftover(&t, STORE, &multiline),
            value_leftover(&t, STORE, &exe),
        ],
    );

    assert!(matches!(
        report.items[0].1,
        RemovalResult::Refused(_) | RemovalResult::Failed(_)
    ));
    assert!(matches!(report.items[1].1, RemovalResult::Failed(_)));
    assert_eq!(report.backup_folder, None);
    assert_eq!(store.get_u32(&multiline).unwrap(), 12);
    assert_eq!(&*store.get_value(&exe).unwrap(), b"x\0");
}

#[test]
fn a_value_candidate_does_not_make_its_shared_parent_removable() {
    let t = TestEnv::new();
    let store = t.registry.create(STORE);
    let exe = t
        .path(r"Users\Tester\Downloads\Gone.exe")
        .display()
        .to_string();
    store.set_string(&exe, "Keep me").unwrap();

    let report = remove(&t, &[key_leftover(t.registry.location(STORE))]);

    assert_eq!(
        report.items[0].1,
        RemovalResult::Refused(Refusal::ProtectedKey)
    );
    assert_eq!(report.backup_folder, None);
    assert_eq!(store.get_string(&exe).unwrap(), "Keep me");
}

#[test]
fn reinstallation_protects_the_downloaded_installer_and_other_programs_keep_their_cache() {
    let t = TestEnv::new();
    let installed = t.file(r"Program Files\Comeback\Comeback.exe");
    let folder = installed.parent().unwrap();
    t.entry("UninstallA", "Comeback")
        .string("DisplayName", "Comeback")
        .string("InstallLocation", &folder.display().to_string())
        .string("UninstallString", &format!("\"{}\"", installed.display()));
    let program = load_programs(&t.env).remove(0);
    let downloaded = t
        .path(r"Users\Tester\Downloads\Comeback-Setup.exe")
        .display()
        .to_string();
    let installed = installed.display().to_string();
    let store = t.registry.create(STORE);
    store.set_u32(&downloaded, 1).unwrap();
    store.set_u32(&installed, 2).unwrap();
    let same_owner = Leftover {
        program: program.id,
        ..value_leftover(&t, STORE, &downloaded)
    };

    let report = remove(&t, &[same_owner, value_leftover(&t, STORE, &installed)]);

    for (_, result) in report.items {
        assert_eq!(result, RemovalResult::Refused(Refusal::OtherProgram));
    }
    assert_eq!(report.backup_folder, None);
    assert_eq!(store.get_u32(&downloaded).unwrap(), 1);
    assert_eq!(store.get_u32(&installed).unwrap(), 2);
}

#[test]
fn a_failure_does_not_stop_the_other_removals() {
    let t = TestEnv::new();
    let locked = t.file(r"ProgramData\locked.dat");
    let _lock = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let free = t.file(r"ProgramData\free.dat");

    let report = remove(
        &t,
        &[
            path_leftover(&locked, LeftoverKind::File),
            path_leftover(&free, LeftoverKind::File),
        ],
    );

    assert!(
        matches!(report.items[0].1, RemovalResult::Failed(_)),
        "{:?}",
        report.items[0].1
    );
    assert_eq!(report.items[1].1, RemovalResult::Removed);
    assert!(locked.exists() && !free.exists());
    assert_eq!(
        report.backup_folder, None,
        "no backup folder without registry removals"
    );
}

fn leftover_of(program: &InstalledProgram, path: &Path) -> Leftover {
    Leftover {
        program: program.id.clone(),
        ..path_leftover(path, LeftoverKind::Folder)
    }
}

#[test]
fn a_program_reinstalled_before_the_removal_keeps_its_folder() {
    let t = TestEnv::new();
    let install = dir_with_file(&t, r"Program Files\Comeback");
    let exe = t.file(r"Program Files\Comeback\unins.exe");
    t.entry("UninstallA", "Comeback")
        .string("DisplayName", "Comeback")
        .string("InstallLocation", &install.display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);

    let report = remove(&t, &[leftover_of(&program, &install)]);

    assert_eq!(
        report.items[0].1,
        RemovalResult::Refused(Refusal::OtherProgram)
    );
    assert!(install.join("data.txt").exists());
}

#[test]
fn an_orphan_entry_does_not_protect_its_own_folder() {
    let t = TestEnv::new();
    let install = dir_with_file(&t, r"Program Files\Orphaned");
    let gone = t.path(r"Program Files\Orphaned\gone.exe");
    t.entry("UninstallA", "Orphaned")
        .string("DisplayName", "Orphaned")
        .string("InstallLocation", &install.display().to_string())
        .string("UninstallString", &format!("\"{}\"", gone.display()));
    let program = load_programs(&t.env).remove(0);

    let report = remove(&t, &[leftover_of(&program, &install)]);

    assert_eq!(report.items[0].1, RemovalResult::Removed);
}

#[test]
fn a_parent_turned_into_a_junction_is_followed_before_the_guard_decides() {
    let t = TestEnv::new();
    let system = dir_with_file(&t, r"Windows\System32\Vendor");
    let link = t.path(r"Users\Tester\AppData\Roaming\Vendor");
    let output = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(system.parent().unwrap())
        .output()
        .unwrap();
    assert!(output.status.success());

    let report = remove(
        &t,
        &[path_leftover(&link.join("Vendor"), LeftoverKind::Folder)],
    );

    assert_eq!(
        report.items[0].1,
        RemovalResult::Refused(Refusal::SystemFolder)
    );
    assert!(system.join("data.txt").exists());
}

#[test]
fn removals_in_the_same_second_never_share_a_backup_folder() {
    let t = TestEnv::new();
    let mut folders = Vec::new();
    for name in ["First", "Second"] {
        let key = format!(r"SoftwareA\{name}\Same");
        t.registry.create(&key);
        let report = remove(&t, &[key_leftover(t.registry.location(&key))]);
        folders.push(report.backup_folder.expect("backup folder"));
    }

    assert_ne!(folders[0], folders[1]);
}

#[test]
fn an_msi_entry_unknown_to_windows_installer_does_not_protect_its_folder() {
    let t = TestEnv::new();
    let install = dir_with_file(&t, r"Program Files\Ghost Msi");
    t.entry("UninstallA", "{0F0F0F0F-1111-2222-3333-444455556666}")
        .string("DisplayName", "Ghost Msi")
        .dword("WindowsInstaller", 1)
        .string("InstallLocation", &install.display().to_string())
        .string(
            "UninstallString",
            "MsiExec.exe /X{0F0F0F0F-1111-2222-3333-444455556666}",
        );
    let program = load_programs(&t.env).remove(0);

    let report = remove(&t, &[leftover_of(&program, &install)]);

    assert_eq!(report.items[0].1, RemovalResult::Removed);
}

#[test]
fn the_entry_of_a_program_reinstalled_before_the_removal_is_kept() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Comeback\unins.exe");
    t.entry("UninstallA", "Comeback")
        .string("DisplayName", "Comeback")
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);
    let entry = Leftover {
        program: program.id.clone(),
        ..key_leftover(program.registry_key.clone())
    };

    let report = remove(&t, &[entry]);

    assert_eq!(
        report.items[0].1,
        RemovalResult::Refused(Refusal::OtherProgram)
    );
    assert!(t.registry.exists(r"UninstallA\Comeback"));
}

#[test]
fn the_folder_of_a_hidden_component_is_refused() {
    let t = TestEnv::new();
    let folder = dir_with_file(&t, r"Program Files\Gone App");
    let exe = t.file(r"Program Files\Gone App\runtime\u.exe");
    t.entry("UninstallA", "Runtime")
        .string("DisplayName", "Gone App Runtime")
        .string(
            "InstallLocation",
            &exe.parent().unwrap().display().to_string(),
        )
        .string("UninstallString", &format!("\"{}\"", exe.display()))
        .dword("SystemComponent", 1);

    let report = remove(&t, &[path_leftover(&folder, LeftoverKind::Folder)]);

    assert_eq!(
        report.items[0].1,
        RemovalResult::Refused(Refusal::OtherProgram)
    );
    assert!(exe.exists());
}

#[test]
fn an_item_larger_than_the_recycle_bin_is_kept() {
    let t = TestEnv::new();
    let file = t.file(r"Gone App\huge.bin");
    // A sparse file: 4 TB long, no space used. Windows would delete it permanently.
    let fsutil = |command: &[&str], length: &[&str]| {
        let output = Command::new("fsutil")
            .args(command)
            .arg(&file)
            .args(length)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    fsutil(&["sparse", "setflag"], &[]);
    fsutil(&["file", "seteof"], &["4000000000000"]);

    let report = remove(&t, &[path_leftover(&file, LeftoverKind::File)]);

    assert!(
        matches!(&report.items[0].1, RemovalResult::Failed(reason) if reason.contains("Lixeira")),
        "{:?}",
        report.items[0].1
    );
    assert!(file.exists());
}

#[test]
fn an_item_that_cannot_be_read_is_a_failure_not_already_gone() {
    let t = TestEnv::new();
    let unreadable = t.path("bad<name>.txt");

    let report = remove(&t, &[path_leftover(&unreadable, LeftoverKind::File)]);

    assert!(
        matches!(report.items[0].1, RemovalResult::Failed(_)),
        "{:?}",
        report.items[0].1
    );
}
