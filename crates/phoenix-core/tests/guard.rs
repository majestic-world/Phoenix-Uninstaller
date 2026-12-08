mod common;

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
