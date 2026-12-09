mod common;

use std::process::Command;

use common::TestEnv;
use phoenix_core::env::{Hive, RegistryLocation, RegistryView};
use phoenix_core::guard::{Guard, Refusal};
use phoenix_core::inventory::load_programs;

fn guard(t: &TestEnv) -> Guard {
    Guard::new(&t.env, &load_programs(&t.env))
}

#[test]
fn refuses_drive_roots_windows_and_known_folders() {
    let t = TestEnv::new();
    let guard = guard(&t);

    assert_eq!(guard.check_path("C:\\".as_ref()), Err(Refusal::DriveRoot));
    assert_eq!(
        guard.check_path(&t.env.folders.windows),
        Err(Refusal::SystemFolder)
    );
    assert_eq!(
        guard.check_path(&t.env.folders.windows.join(r"System32\drivers")),
        Err(Refusal::SystemFolder)
    );
    for folder in t
        .env
        .folders
        .all()
        .into_iter()
        .filter(|f| **f != t.env.folders.windows)
    {
        assert_eq!(
            guard.check_path(folder),
            Err(Refusal::KnownFolder),
            "{}",
            folder.display()
        );
    }
    // `Users` contains the profile: removing it would remove a known folder.
    assert_eq!(
        guard.check_path(&t.path("Users")),
        Err(Refusal::ContainsKnownFolder)
    );
}

#[test]
fn comparison_ignores_case_separators_and_trailing_slashes() {
    let t = TestEnv::new();
    let guard = guard(&t);
    let shouted = t
        .env
        .folders
        .roaming_app_data
        .display()
        .to_string()
        .to_uppercase()
        .replace('\\', "/")
        + "/";

    assert_eq!(
        guard.check_path(shouted.as_ref()),
        Err(Refusal::KnownFolder)
    );
}

#[test]
fn allows_folders_inside_known_folders() {
    let t = TestEnv::new();
    let guard = guard(&t);

    assert_eq!(
        guard.check_path(&t.env.folders.roaming_app_data.join("Vendor")),
        Ok(())
    );
    assert_eq!(
        guard.check_path(&t.env.folders.program_files.join(r"Vendor\Product")),
        Ok(())
    );
}

#[test]
fn refuses_the_install_folder_of_another_program_its_contents_and_parents() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Vendor\Other App\u.exe");
    t.entry("UninstallA", "Other")
        .string("DisplayName", "Other App")
        .string(
            "InstallLocation",
            &t.path(r"Program Files\Vendor\Other App")
                .display()
                .to_string(),
        )
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let guard = guard(&t);

    for path in [
        r"Program Files\Vendor\Other App",
        r"Program Files\Vendor\Other App\data",
        r"Program Files\Vendor",
    ] {
        assert_eq!(
            guard.check_path(&t.path(path)),
            Err(Refusal::OtherProgram),
            "{path}"
        );
    }
    assert_eq!(
        guard.check_path(&t.path(r"Program Files\Vendor Two")),
        Ok(())
    );
}

#[test]
fn refuses_protected_registry_keys() {
    let t = TestEnv::new();
    let guard = guard(&t);
    let hklm = |path: &str| RegistryLocation::new(Hive::LocalMachine, RegistryView::Native, path);
    let software = t.registry.location("SoftwareA");
    let uninstall = t.registry.location("UninstallA");

    for key in [
        hklm(""),
        hklm("SOFTWARE"),
        hklm(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
        hklm(r"SOFTWARE\WOW6432Node"),
        hklm(r"SOFTWARE\Classes\.txt"),
        hklm(r"SOFTWARE\Policies\Vendor"),
        hklm(r"SYSTEM\CurrentControlSet\Services\Vendor"),
        software.clone(),
        software.child("Microsoft").child("Vendor"),
        software.child("Classes"),
        software.child("Policies").child("Vendor"),
        software.child("WOW6432Node"),
        uninstall.clone(),
    ] {
        assert_eq!(guard.check_key(&key), Err(Refusal::ProtectedKey), "{key}");
    }
}

#[test]
fn shared_cache_permission_applies_only_to_an_executable_value_in_the_exact_user_key() {
    let t = TestEnv::new();
    let guard = guard(&t);
    let root = t.registry.location("SoftwareA");
    let suffix = r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
    let key = root.child(suffix);
    let name = r"C:\Apps\Paseo\Paseo.exe.FriendlyAppName";
    assert_eq!(guard.check_registry_value(&key, name), Ok(()));
    assert_eq!(guard.check_key(&key), Err(Refusal::ProtectedKey));
    for other in [
        key.child("Unrelated"),
        root.child("WOW6432Node").child(suffix),
        RegistryLocation::new(Hive::LocalMachine, key.view, &key.path),
        RegistryLocation::new(key.hive, RegistryView::Wow32, &key.path),
    ] {
        assert_eq!(
            guard.check_registry_value(&other, name),
            Err(Refusal::ProtectedKey)
        );
    }
    for invalid in [
        r"Paseo.exe.FriendlyAppName",
        r"C:\Apps\Paseo\Paseo.exe.Unknown",
        r"C:\Apps\Paseo\..\Shared\Other.exe.FriendlyAppName",
        r"C:\Apps\Paseo.exe:stream.exe.FriendlyAppName",
    ] {
        assert_eq!(
            guard.check_registry_value(&key, invalid),
            Err(Refusal::ProtectedKey)
        );
    }
}

#[test]
fn allows_vendor_keys_and_uninstall_entries() {
    let t = TestEnv::new();
    let guard = guard(&t);
    let software = t.registry.location("SoftwareA");

    assert_eq!(
        guard.check_key(&software.child("Vendor").child("Product")),
        Ok(())
    );
    assert_eq!(
        guard.check_key(&software.child("WOW6432Node").child("Vendor")),
        Ok(())
    );
    assert_eq!(
        guard.check_key(&t.registry.location(r"UninstallA\Orphan")),
        Ok(())
    );
    let system_uninstall = RegistryLocation::new(
        Hive::LocalMachine,
        RegistryView::Native,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Orphan",
    );
    assert_eq!(
        guard.check_key(&system_uninstall),
        Err(Refusal::ProtectedKey),
        "not an uninstall root of this environment"
    );
}

#[test]
fn dot_segments_are_resolved_before_checking() {
    let t = TestEnv::new();
    let guard = guard(&t);
    let sneaky = t
        .env
        .folders
        .program_files
        .join(r"Vendor\..\..\Windows\System32");

    assert_eq!(guard.check_path(&sneaky), Err(Refusal::SystemFolder));
}

#[test]
fn a_program_installed_through_a_junction_stays_protected() {
    let t = TestEnv::new();
    let real = t.path(r"GamesDrive\Real Game");
    std::fs::create_dir_all(&real).unwrap();
    let link = t.path(r"Program Files\Real Game");
    let output = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&real)
        .output()
        .unwrap();
    assert!(output.status.success());
    let exe = t.file(r"GamesDrive\Real Game\u.exe");
    t.entry("UninstallA", "Game")
        .string("DisplayName", "Real Game")
        .string("InstallLocation", &link.display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let guard = guard(&t);

    assert_eq!(guard.check_path(&link), Err(Refusal::OtherProgram));
    assert_eq!(
        guard.check_path(&real.join("saves")),
        Err(Refusal::OtherProgram)
    );
}

#[test]
fn the_uninstall_entry_of_an_installed_program_is_protected() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Live\u.exe");
    t.entry("UninstallA", "Live")
        .string("DisplayName", "Live App")
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let guard = guard(&t);

    assert_eq!(
        guard.check_key(&t.registry.location(r"UninstallA\Live")),
        Err(Refusal::OtherProgram)
    );
}

#[test]
fn an_installed_entry_protects_the_same_entry_in_the_other_view() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Twin\u.exe");
    for root in ["UninstallA", "UninstallB"] {
        t.entry(root, "Twin")
            .string("DisplayName", "Twin App")
            .string("UninstallString", &format!("\"{}\"", exe.display()));
    }
    let guard = guard(&t);

    assert_eq!(
        guard.check_key(&t.registry.location(r"UninstallB\Twin")),
        Err(Refusal::OtherProgram)
    );
}

#[test]
fn an_orphan_sharing_only_the_key_name_with_an_installed_program_is_not_protected() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Live\u.exe");
    t.entry("UninstallA", "Shared Name")
        .string("DisplayName", "Live App")
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    t.entry("UninstallB", "Shared Name")
        .string("DisplayName", "Old Orphan")
        .string(
            "UninstallString",
            &format!("\"{}\"", t.path(r"Gone\u.exe").display()),
        );
    let installed: Vec<_> = load_programs(&t.env)
        .into_iter()
        .filter(|p| p.name == "Live App")
        .collect();
    let guard = Guard::new(&t.env, &installed);

    assert_eq!(
        guard.check_key(&t.registry.location(r"UninstallB\Shared Name")),
        Ok(())
    );
}

#[test]
fn entry_names_compare_like_the_inventory_does() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Orbita\u.exe");
    t.entry("UninstallA", "Órbita")
        .string("DisplayName", "Órbita")
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    t.entry("UninstallB", "órbita")
        .string("DisplayName", "órbita")
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let guard = guard(&t);

    assert_eq!(
        load_programs(&t.env).len(),
        1,
        "the inventory lists the twin once"
    );
    assert_eq!(
        guard.check_key(&t.registry.location(r"UninstallB\órbita")),
        Err(Refusal::OtherProgram)
    );
}

#[test]
fn other_profiles_are_protected_like_this_one() {
    let t = TestEnv::new();
    let guard = guard(&t);
    let other = t.path(r"Users\Someone Else");

    assert_eq!(guard.check_path(&other), Err(Refusal::KnownFolder));
    assert_eq!(
        guard.check_path(&other.join(r"AppData\Roaming")),
        Err(Refusal::KnownFolder)
    );
    assert_eq!(
        guard.check_path(&other.join("AppData")),
        Err(Refusal::ContainsKnownFolder)
    );
    assert_eq!(
        guard.check_path(&other.join(r"AppData\Roaming\Vendor")),
        Ok(())
    );
}
