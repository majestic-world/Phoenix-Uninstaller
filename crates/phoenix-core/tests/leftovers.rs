mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::TestEnv;
use phoenix_core::env::RegistryLocation;
use phoenix_core::inventory::{InstalledProgram, ProgramId, load_programs};
use phoenix_core::leftovers::{
    Confidence, Leftover, LeftoverKind, Location, Reason, ScanPhase, combine_scans, scan_leftovers,
};
use phoenix_core::uninstall::ProgramSnapshot;

/// Registers "Phoenix Demo App" by "Phoenix Demo" installed in `Program Files\Phoenix Demo App`,
/// returns its snapshot and removes the entry, like a finished uninstaller would.
fn uninstalled(t: &TestEnv, name: &str, publisher: &str, install: &str) -> ProgramSnapshot {
    let exe = t.file(&format!(r"{install}\unins000.exe"));
    t.entry("UninstallA", "Target")
        .string("DisplayName", name)
        .string("Publisher", publisher)
        .string("InstallLocation", &t.path(install).display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env)
        .into_iter()
        .find(|p| p.name == name)
        .unwrap();
    let snapshot = ProgramSnapshot::of(&program, &t.env);
    windows_registry::CURRENT_USER
        .remove_tree(format!(r"{}\UninstallA\Target", t.registry.path))
        .unwrap();
    snapshot
}

fn demo(t: &TestEnv) -> ProgramSnapshot {
    uninstalled(
        t,
        "Phoenix Demo App",
        "Phoenix Demo",
        r"Program Files\Phoenix Demo App",
    )
}

fn scan(t: &TestEnv, snapshot: &ProgramSnapshot) -> Vec<Leftover> {
    scan_leftovers(snapshot, &t.env, |_| {})
}

fn find_path<'a>(leftovers: &'a [Leftover], path: &Path) -> Option<&'a Leftover> {
    leftovers
        .iter()
        .find(|l| matches!(&l.location, Location::Path(p) if p == path))
}

fn find_key<'a>(leftovers: &'a [Leftover], key: &RegistryLocation) -> Option<&'a Leftover> {
    leftovers
        .iter()
        .find(|l| matches!(&l.location, Location::Registry(k) if k == key))
}

fn dir(t: &TestEnv, relative: &str) -> PathBuf {
    let path = t.path(relative);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn shortcut(link: &Path, target: &Path) {
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath='{}'; $s.Save()",
        link.display(),
        target.display()
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn the_remaining_install_folder_is_offered_with_high_confidence_and_its_size() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    std::fs::write(
        t.path(r"Program Files\Phoenix Demo App\left.dat"),
        vec![0u8; 99],
    )
    .unwrap();

    let install = t.path(r"Program Files\Phoenix Demo App");
    for relative in [r"data\sub\a", r"data\z", r"data\a", r"cache\b"] {
        let path = install.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, [1]).unwrap();
    }

    let mut phases = Vec::new();
    let leftovers = scan_leftovers(&snapshot, &t.env, |phase| {
        phases.push(phase);
    });
    assert_eq!(
        phases,
        [
            ScanPhase::Folders,
            ScanPhase::Registry,
            ScanPhase::Shortcuts,
            ScanPhase::Review
        ]
    );

    let folder =
        find_path(&leftovers, &t.path(r"Program Files\Phoenix Demo App")).expect("install folder");
    assert_eq!(
        (folder.kind, folder.confidence, folder.reason),
        (
            LeftoverKind::Folder,
            Confidence::High,
            Reason::InstallFolder
        )
    );
    assert_eq!(folder.size, Some(104));
    assert_eq!(leftovers.len(), 1);
    let contents = folder.contents.as_ref().unwrap();
    assert!(!contents.incomplete);
    assert_eq!(
        contents.files,
        [
            "left.dat",
            "unins000.exe",
            r"cache\b",
            r"data\a",
            r"data\z",
            r"data\sub\a"
        ]
        .map(PathBuf::from)
    );
    assert_eq!(folder.program, snapshot.id);
}

#[test]
fn folders_named_after_the_product_are_found_in_data_folders() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let roaming = dir(&t, r"Users\Tester\AppData\Roaming\Phoenix Demo App");
    let local = dir(&t, r"Users\Tester\AppData\Local\Phoenix_Demo_App");
    let vendor = dir(&t, r"ProgramData\Phoenix Demo\Phoenix Demo App");
    let unrelated = dir(&t, r"Users\Tester\AppData\Roaming\Totally Unrelated");

    let leftovers = scan(&t, &snapshot);

    assert_eq!(
        find_path(&leftovers, &roaming).map(|l| l.confidence),
        Some(Confidence::High)
    );
    let empty = find_path(&leftovers, &roaming)
        .unwrap()
        .contents
        .as_ref()
        .unwrap();
    assert!(empty.files.is_empty());
    assert!(!empty.incomplete);
    assert_eq!(
        find_path(&leftovers, &local).map(|l| l.confidence),
        Some(Confidence::High)
    );
    assert_eq!(
        find_path(&leftovers, &vendor).map(|l| l.confidence),
        Some(Confidence::High)
    );
    assert!(
        find_path(&leftovers, &t.path(r"ProgramData\Phoenix Demo")).is_none(),
        "publisher folder offered"
    );
    assert!(find_path(&leftovers, &unrelated).is_none());
}

#[test]
fn approximate_names_get_low_confidence_and_short_names_never_match() {
    let t = TestEnv::new();
    let snapshot = uninstalled(
        &t,
        "Acme Studio Suite 2.1 (x64)",
        "Acme",
        r"Program Files\Acme Studio Suite",
    );
    let approximate = dir(&t, r"Users\Tester\AppData\Roaming\Acme Studio");
    let short = dir(&t, r"Users\Tester\AppData\Roaming\Suit");

    let leftovers = scan(&t, &snapshot);

    assert_eq!(
        find_path(&leftovers, &approximate).map(|l| (l.confidence, l.reason)),
        Some((Confidence::Low, Reason::NameSimilar))
    );
    assert!(find_path(&leftovers, &short).is_none());
}

#[test]
fn names_shared_with_another_installed_program_are_penalized() {
    let t = TestEnv::new();
    let snapshot = uninstalled(
        &t,
        "Acme Studio Suite",
        "Acme",
        r"Program Files\Acme Studio Suite",
    );
    let other_exe = t.file(r"Program Files\Acme Studio Lite\u.exe");
    t.entry("UninstallA", "Lite")
        .string("DisplayName", "Acme Studio Lite")
        .string("UninstallString", &format!("\"{}\"", other_exe.display()));
    let shared = dir(&t, r"Users\Tester\AppData\Roaming\Acme Studio");

    let leftovers = scan(&t, &snapshot);

    assert!(
        find_path(&leftovers, &shared).is_none(),
        "a folder another program may use was offered"
    );
}

#[test]
fn registry_keys_named_after_the_product_or_pointing_to_it_are_found() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let named = t
        .registry
        .create(r"SoftwareA\Phoenix Demo\Phoenix Demo App");
    drop(named);
    let explicit = t.registry.create(r"SoftwareB\XyzSettings");
    explicit
        .set_string(
            "Path",
            t.path(r"Program Files\Phoenix Demo App\bin\app.exe")
                .display()
                .to_string(),
        )
        .unwrap();
    t.registry.create(r"SoftwareA\Microsoft\Phoenix Demo App");
    t.registry.create(r"SoftwareA\Unrelated Vendor");

    let leftovers = scan(&t, &snapshot);

    let named = find_key(
        &leftovers,
        &t.registry
            .location(r"SoftwareA\Phoenix Demo\Phoenix Demo App"),
    )
    .expect("named key");
    assert_eq!(
        (named.kind, named.confidence),
        (LeftoverKind::Registry, Confidence::High)
    );
    let explicit =
        find_key(&leftovers, &t.registry.location(r"SoftwareB\XyzSettings")).expect("explicit key");
    assert_eq!(explicit.reason, Reason::ExplicitReference);
    assert!(
        find_key(
            &leftovers,
            &t.registry.location(r"SoftwareA\Microsoft\Phoenix Demo App")
        )
        .is_none()
    );
    assert!(
        find_key(
            &leftovers,
            &t.registry.location(r"SoftwareA\Unrelated Vendor")
        )
        .is_none()
    );
    assert!(find_key(&leftovers, &t.registry.location(r"SoftwareA\Phoenix Demo")).is_none());
}

const COMPAT_STORE: &str =
    r"SoftwareA\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
const APP_SWITCHED: &str =
    r"SoftwareA\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage\AppSwitched";
const MUI_CACHE: &str =
    r"SoftwareA\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";

fn cache_entries(leftovers: &[Leftover]) -> Vec<(&RegistryLocation, &str, Confidence)> {
    leftovers
        .iter()
        .filter_map(|entry| match &entry.location {
            Location::RegistryValue { key, name } => {
                assert_eq!(entry.kind, LeftoverKind::Registry);
                assert_eq!(entry.reason, Reason::ExecutableReference);
                Some((key, name.as_str(), entry.confidence))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn shared_caches_offer_only_values_identifying_the_program_or_its_downloaded_installer() {
    let t = TestEnv::new();
    let install = r"Users\Tester\AppData\Local\Programs\Paseo";
    let snapshot = uninstalled(&t, "Paseo 0.20.2", "Paseo", install);
    let exe = t.path(install).join("Paseo.exe").display().to_string();
    let installer = "Paseo-Setup-0.19.1-x64.exe";
    let setup = t
        .env
        .folders
        .downloads
        .join(installer)
        .display()
        .to_string();
    let friendly = format!("{setup}.FriendlyAppName");
    let company = format!("{setup}.ApplicationCompany");

    let store = t.registry.create(COMPAT_STORE);
    for name in [&exe, &setup] {
        store
            .set_bytes(name.as_str(), windows_registry::Type::Bytes, &[1, 0])
            .unwrap();
    }
    let usage = t.registry.create(APP_SWITCHED);
    // Synthetic full-path usage entry; an AUMID alone is not path evidence.
    usage.set_u32(exe.as_str(), 3).unwrap();
    usage.set_u32("Vendor.Paseo_123!App", 8).unwrap();
    let mui = t.registry.create(MUI_CACHE);
    mui.set_string(friendly.as_str(), "Paseo Setup").unwrap();
    mui.set_string(company.as_str(), "Paseo").unwrap();
    mui.set_string(format!("{setup}.OtherProperty"), "Paseo")
        .unwrap();
    store.set_string("Unrelated", exe.as_str()).unwrap();
    for unrelated in [
        t.env.folders.desktop.join(installer),
        t.env.folders.downloads.join("Archive").join(installer),
        t.env.folders.downloads.join("MyPaseo-Setup.exe"),
        t.env.folders.downloads.join("PaseoPro-Installer.exe"),
        t.env.folders.downloads.join("Paseo.exe"),
        t.env.folders.downloads.join("Paseo-Setup-0..19-x64.exe"),
        t.env
            .folders
            .downloads
            .join("Paseo-Installer-1.2-Tools.exe"),
        t.env.folders.user_programs.join(r"Paseo Tools\Paseo.exe"),
    ] {
        store.set_u32(unrelated.display().to_string(), 1).unwrap();
    }

    let leftovers = scan(&t, &snapshot);
    let values = cache_entries(&leftovers);
    let store = t.registry.location(COMPAT_STORE);
    let usage = t.registry.location(APP_SWITCHED);
    let mui = t.registry.location(MUI_CACHE);
    let expected = [
        (&store, exe.as_str(), Confidence::High),
        (&store, setup.as_str(), Confidence::Low),
        (&usage, exe.as_str(), Confidence::High),
        (&mui, friendly.as_str(), Confidence::Low),
        (&mui, company.as_str(), Confidence::Low),
    ];
    assert_eq!(values.len(), expected.len(), "{values:?}");
    for value in expected {
        assert!(values.contains(&value), "missing {value:?}");
    }
    for shared in [&store, &usage, &mui] {
        assert!(find_key(&leftovers, shared).is_none());
    }
}

#[test]
fn without_an_install_location_only_owned_references_are_offered() {
    let t = TestEnv::new();
    let exe = t.file(r"Tools\Atlas Studio\Uninstall.exe");
    t.entry("UninstallA", "Target")
        .string("DisplayName", "Atlas Studio (Preview)")
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let snapshot = ProgramSnapshot::of(&load_programs(&t.env).remove(0), &t.env);
    assert!(snapshot.install_location.is_none());
    let other_dir = dir(&t, r"Tools\Atlas Studio\Plugin");
    let other_exe = t.file(r"Tools\Atlas Studio\Plugin\Uninstall.exe");
    t.entry("UninstallB", "Other")
        .string("DisplayName", "Plugin")
        .string("InstallLocation", &other_dir.display().to_string())
        .string("UninstallString", &format!("\"{}\"", other_exe.display()));

    let registry = t.registry.create(COMPAT_STORE);
    let owned = t.path(r"Tools\Atlas Studio\bin\helper.exe");
    let downloads = &t.env.folders.downloads;
    let setup = downloads.join("Atlas-Studio-(Preview)-Installer-v2.0-arm64.exe");
    for path in [
        &owned,
        &setup,
        &downloads.join("Atlas-Studio-Installer-v2.0-arm64.exe"),
        &t.path(r"Tools\Atlas Studio Pro\bin\helper.exe"),
        &t.path(r"Tools\Shared\Atlas Studio.exe"),
        &other_exe,
    ] {
        registry.set_u32(path.to_str().unwrap(), 1).unwrap();
    }

    let leftovers = scan(&t, &snapshot);
    let values = cache_entries(&leftovers);
    let key = t.registry.location(COMPAT_STORE);
    assert_eq!(values.len(), 2, "{values:?}");
    assert!(values.contains(&(&key, owned.to_str().unwrap(), Confidence::High)));
    assert!(values.contains(&(&key, setup.to_str().unwrap(), Confidence::Low)));
}

#[test]
fn shortcuts_to_the_program_and_broken_shortcuts_named_after_it_are_found() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let start = t.env.folders.start_menu_programs.join(r"Tools\Demo.lnk");
    shortcut(&start, &t.path(r"Program Files\Phoenix Demo App\app.exe"));
    let broken = t.env.folders.desktop.join("Phoenix Demo App.lnk");
    shortcut(&broken, &t.path(r"Somewhere Else\gone.exe"));
    let unrelated = t.env.folders.desktop.join("Notes.lnk");
    shortcut(&unrelated, &t.path(r"Somewhere Else\notes.exe"));

    let leftovers = scan(&t, &snapshot);

    let start = find_path(&leftovers, &start).expect("start menu shortcut");
    assert_eq!(
        (start.kind, start.confidence, start.reason),
        (
            LeftoverKind::Shortcut,
            Confidence::High,
            Reason::ShortcutTarget
        )
    );
    let broken = find_path(&leftovers, &broken).expect("broken shortcut");
    assert_eq!(
        (broken.confidence, broken.reason),
        (Confidence::Medium, Reason::BrokenShortcut)
    );
    assert!(find_path(&leftovers, &unrelated).is_none());
}

#[test]
fn the_scan_does_not_follow_junctions() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let outside = dir(&t, r"Elsewhere\Phoenix Demo App");
    let link = t.path(r"Users\Tester\AppData\Roaming\Linked");
    let output = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(outside.parent().unwrap())
        .output()
        .unwrap();
    assert!(output.status.success());
    std::fs::write(outside.join("external.dat"), [1; 20]).unwrap();
    let install = t.path(r"Program Files\Phoenix Demo App");
    let output = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(install.join("linked"))
        .arg(&outside)
        .output()
        .unwrap();
    assert!(output.status.success());

    let leftovers = scan(&t, &snapshot);
    let folder = find_path(&leftovers, &install).unwrap();
    assert_eq!(folder.size, Some(1));
    let contents = folder.contents.as_ref().unwrap();
    assert_eq!(contents.files, [PathBuf::from("unins000.exe")]);
    assert!(!contents.incomplete);

    assert!(
        find_path(&leftovers, &link.join("Phoenix Demo App")).is_none(),
        "followed a junction"
    );
}

#[test]
fn an_orphan_uninstall_entry_is_offered_and_a_removed_one_is_not() {
    let t = TestEnv::new();
    let exe = t.path(r"Program Files\Ghost\gone.exe");
    t.entry("UninstallA", "Ghost")
        .string("DisplayName", "Ghost Tool")
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program: InstalledProgram = load_programs(&t.env).remove(0);
    let snapshot = ProgramSnapshot::of(&program, &t.env);

    let leftovers = scan(&t, &snapshot);
    let entry = find_key(&leftovers, &program.registry_key).expect("orphan entry");
    assert_eq!(
        (entry.confidence, entry.reason),
        (Confidence::High, Reason::UninstallEntry)
    );

    let removed = demo(&t);
    assert!(find_key(&scan(&t, &removed), &removed.registry_key).is_none());
}

#[test]
fn folders_of_other_installed_programs_are_never_offered() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let shared = dir(&t, r"Program Files\Phoenix Demo App");
    let other_exe = t.file(r"Program Files\Phoenix Demo App\other\u.exe");
    t.entry("UninstallA", "Sharing")
        .string("DisplayName", "Sharing Tool")
        .string(
            "InstallLocation",
            &shared.join("other").display().to_string(),
        )
        .string("UninstallString", &format!("\"{}\"", other_exe.display()));

    let leftovers = scan(&t, &snapshot);

    assert!(
        find_path(&leftovers, &shared).is_none(),
        "offered a folder containing another program"
    );
}

#[test]
fn nested_finds_are_reported_once_under_the_outermost_folder() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let folder = dir(
        &t,
        r"Users\Tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Phoenix Demo App",
    );
    shortcut(
        &folder.join("Phoenix Demo App.lnk"),
        &t.path(r"Program Files\Phoenix Demo App\app.exe"),
    );

    let leftovers = scan(&t, &snapshot);

    assert!(find_path(&leftovers, &folder).is_some());
    assert!(find_path(&leftovers, &folder.join("Phoenix Demo App.lnk")).is_none());
}

#[test]
fn the_uninstaller_folder_is_offered_only_when_it_belongs_to_the_program() {
    let t = TestEnv::new();
    let tools = t.file(r"Tools\shared\unins.exe");
    let cache =
        t.file(r"ProgramData\Package Cache\{12345678-ABCD-ABCD-ABCD-1234567890AB}\setup.exe");
    let mut snapshots = Vec::new();
    for (key, exe) in [("Shared", &tools), ("Cached", &cache)] {
        t.entry("UninstallA", key)
            .string("DisplayName", "Phoenix Demo App")
            .string("UninstallString", &format!("\"{}\" /x", exe.display()));
        let program = load_programs(&t.env).remove(0);
        snapshots.push(ProgramSnapshot::of(&program, &t.env));
        windows_registry::CURRENT_USER
            .remove_tree(format!(r"{}\UninstallA\{key}", t.registry.path))
            .unwrap();
    }

    assert!(
        find_path(&scan(&t, &snapshots[0]), tools.parent().unwrap()).is_none(),
        "offered a shared tools folder"
    );
    let cached = scan(&t, &snapshots[1]);
    let folder = find_path(&cached, cache.parent().unwrap()).expect("package cache folder");
    assert_eq!(
        (folder.confidence, folder.reason),
        (Confidence::Medium, Reason::RelatedFolder)
    );
}

#[test]
fn a_shared_install_location_is_not_evidence() {
    let t = TestEnv::new();
    let program_files = t.env.folders.program_files.display().to_string();
    let exe = t.file(r"Program Files\Broken Entry\unins.exe");
    t.entry("UninstallA", "Broken")
        .string("DisplayName", "Broken Entry")
        .string("InstallLocation", &program_files)
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);
    let snapshot = ProgramSnapshot::of(&program, &t.env);
    let other = t.env.folders.start_menu_programs.join("Other Tool.lnk");
    let other_target = t.path(r"Program Files\Other Tool\tool.exe");
    shortcut(&other, &other_target);
    t.registry
        .create(COMPAT_STORE)
        .set_u32(other_target.to_str().unwrap(), 1)
        .unwrap();
    let key = t.registry.create(r"SoftwareA\Other Tool");
    key.set_string(
        "InstallDir",
        t.path(r"Program Files\Other Tool").display().to_string(),
    )
    .unwrap();

    let leftovers = scan(&t, &snapshot);

    assert_eq!(snapshot.install_location, None);
    assert!(
        find_path(&leftovers, &other).is_none(),
        "another program's shortcut was offered"
    );
    assert!(find_key(&leftovers, &t.registry.location(r"SoftwareA\Other Tool")).is_none());
    assert!(cache_entries(&leftovers).is_empty());
}

#[test]
fn shortcuts_into_a_shared_icon_folder_are_not_offered() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Phoenix Demo App\unins000.exe");
    let icons = t.file(r"ProgramData\Shared Icons\demo.ico");
    t.entry("UninstallA", "Target")
        .string("DisplayName", "Phoenix Demo App")
        .string(
            "InstallLocation",
            &t.path(r"Program Files\Phoenix Demo App")
                .display()
                .to_string(),
        )
        .string("DisplayIcon", &icons.display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);
    let snapshot = ProgramSnapshot::of(&program, &t.env);
    let third_party = t.env.folders.desktop.join("Viewer.lnk");
    shortcut(
        &third_party,
        &t.path(r"ProgramData\Shared Icons\viewer.exe"),
    );

    let leftovers = scan(&t, &snapshot);

    assert!(find_path(&leftovers, &third_party).is_none());
}

#[test]
fn a_name_also_used_by_an_installed_edition_gets_lower_confidence() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let pro_exe = t.file(r"Program Files\Phoenix Demo App Pro\u.exe");
    t.entry("UninstallA", "Pro")
        .string("DisplayName", "Phoenix Demo App Pro")
        .string("UninstallString", &format!("\"{}\"", pro_exe.display()));
    let shared = dir(&t, r"Users\Tester\AppData\Roaming\Phoenix Demo App");

    let leftovers = scan(&t, &snapshot);

    assert_eq!(
        find_path(&leftovers, &shared).map(|l| l.confidence),
        Some(Confidence::Low)
    );
}

#[test]
fn a_windows_subfolder_is_not_an_install_folder() {
    let t = TestEnv::new();
    let system = t.env.folders.system_dir();
    std::fs::create_dir_all(&system).unwrap();
    let exe = t.file(r"Program Files\Driver Tool\unins.exe");
    t.entry("UninstallA", "Driver")
        .string("DisplayName", "Driver Tool")
        .string("InstallLocation", &system.display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);

    assert_eq!(ProgramSnapshot::of(&program, &t.env).install_location, None);
}

#[test]
fn hidden_components_keep_the_folder_they_live_in() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let component = dir(&t, r"Program Files\Phoenix Demo App\runtime");
    let exe = t.file(r"Program Files\Phoenix Demo App\runtime\u.exe");
    t.entry("UninstallB", "Runtime")
        .string("DisplayName", "Demo Runtime")
        .string("InstallLocation", &component.display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()))
        .dword("SystemComponent", 1);

    let leftovers = scan(&t, &snapshot);

    assert!(
        find_path(&leftovers, &t.path(r"Program Files\Phoenix Demo App")).is_none(),
        "offered the folder of a hidden component that is still installed"
    );
}

#[test]
fn a_key_with_subkeys_or_other_paths_is_not_offered_for_one_reference() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let reference = t
        .path(r"Program Files\Phoenix Demo App\tool.exe")
        .display()
        .to_string();
    t.registry
        .create(r"SoftwareA\Acme")
        .set_string("SuiteTool", &reference)
        .unwrap();
    t.registry
        .create(r"SoftwareA\Acme\Other Product")
        .set_string("Setting", "kept")
        .unwrap();
    let mixed = t.registry.create(r"SoftwareB\Tools");
    mixed.set_string("Demo", &reference).unwrap();
    let other = t.path(r"Program Files\Other\o.exe").display().to_string();
    mixed.set_string("Other", &other).unwrap();

    let leftovers = scan(&t, &snapshot);

    assert!(find_key(&leftovers, &t.registry.location(r"SoftwareA\Acme")).is_none());
    assert!(find_key(&leftovers, &t.registry.location(r"SoftwareB\Tools")).is_none());
}

#[test]
fn a_short_name_alias_of_a_known_folder_is_never_offered() {
    let t = TestEnv::new();
    t.file(r"Program Files\Common Files\Shared Vendor\x.dll");
    let script = format!(
        "(New-Object -ComObject Scripting.FileSystemObject).GetFolder('{}').ShortPath",
        t.env.folders.common_files.display()
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .unwrap();
    let alias = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let snapshot = uninstalled(
        &t,
        "Phoenix Demo App",
        "Phoenix Demo",
        &alias.display().to_string(),
    );

    let leftovers = scan(&t, &snapshot);

    assert!(
        leftovers.iter().all(|l| match &l.location {
            Location::Path(path) => !path.starts_with(&alias),
            _ => true,
        }),
        "offered {} through its short name",
        alias.display()
    );
}

#[test]
fn shortcuts_to_a_program_that_stays_installed_are_not_offered() {
    let t = TestEnv::new();
    let snapshot = demo(&t);
    let tool = t.file(r"Program Files\Phoenix Demo App\tool\tool.exe");
    t.entry("UninstallA", "Tool")
        .string("DisplayName", "Bundled Tool")
        .string(
            "InstallLocation",
            &tool.parent().unwrap().display().to_string(),
        )
        .string("UninstallString", &format!("\"{}\"", tool.display()));
    let link = t.path(
        r"Users\Tester\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Bundled Tool.lnk",
    );
    shortcut(&link, &tool);

    let leftovers = scan(&t, &snapshot);

    assert!(find_path(&leftovers, &link).is_none());
}

#[test]
fn a_folder_another_scan_already_offers_hides_the_items_inside_it() {
    let leftover = |path: &str, program: &str| Leftover {
        program: ProgramId::new(program),
        kind: LeftoverKind::Folder,
        location: Location::Path(PathBuf::from(path)),
        confidence: Confidence::High,
        reason: Reason::NameMatches,
        size: None,
        contents: None,
    };

    let combined = combine_scans([
        vec![leftover(r"C:\ProgramData\Vendor\Suite", "B")],
        vec![leftover(r"C:\ProgramData\Vendor", "A")],
    ]);

    assert_eq!(combined, [leftover(r"C:\ProgramData\Vendor", "A")]);
}
