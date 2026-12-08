mod common;

use std::path::Path;
use std::process::Command;

use common::TestEnv;
use phoenix_core::inventory::{IconSource, SizeSource, compute_size, load_icon, load_programs};

fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .expect("run mklink");
    assert!(status.status.success(), "mklink failed: {status:?}");
}

#[test]
fn computed_size_sums_the_install_folder_without_following_junctions() {
    let t = TestEnv::new();
    let install = t.path(r"Program Files\Sized");
    std::fs::create_dir_all(install.join(r"bin\deep")).unwrap();
    std::fs::write(install.join("a.dat"), vec![0u8; 10]).unwrap();
    std::fs::write(install.join(r"bin\deep\b.dat"), vec![0u8; 20]).unwrap();
    let outside = t.path("Outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("big.dat"), vec![0u8; 1000]).unwrap();
    junction(&install.join("linked"), &outside);
    let exe = t.file(r"Program Files\Sized\bin\u.exe");
    t.entry("UninstallA", "Sized")
        .string("DisplayName", "Sized")
        .string("InstallLocation", &install.display().to_string())
        .dword("EstimatedSize", 999)
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);

    let size = compute_size(&program, &t.env).expect("computed size");

    assert_eq!(size.bytes, 10 + 20 + 1);
    assert_eq!(size.source, SizeSource::Computed);
}

#[test]
fn no_computed_size_for_a_missing_or_shared_install_folder() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\X\u.exe");
    let command = format!("\"{}\"", exe.display());
    t.entry("UninstallA", "Gone")
        .string("DisplayName", "Gone")
        .string(
            "InstallLocation",
            &t.path(r"Program Files\Gone").display().to_string(),
        )
        .string("UninstallString", &command);
    t.entry("UninstallA", "Shared")
        .string("DisplayName", "Shared")
        .string(
            "InstallLocation",
            &t.env.folders.program_files.display().to_string(),
        )
        .string("UninstallString", &command);

    for program in load_programs(&t.env) {
        assert_eq!(compute_size(&program, &t.env), None, "{}", program.name);
    }
}

#[test]
fn extracts_a_square_icon_from_an_executable() {
    let root = std::env::var_os("SystemRoot").unwrap();

    for name in ["notepad.exe", "msiexec.exe"] {
        let icon = load_icon(
            &IconSource {
                path: Path::new(&root).join("System32").join(name),
                index: 0,
            },
            32,
        )
        .unwrap_or_else(|| panic!("missing icon for {name}"));

        assert_eq!((icon.width, icon.height), (32, 32), "{name}");
        assert_eq!(icon.bgra.len(), 32 * 32 * 4, "{name}");
        assert!(
            icon.bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0),
            "{name}: icon is fully transparent"
        );
    }
}

#[test]
fn no_icon_for_a_file_without_icons() {
    let t = TestEnv::new();
    let plain = t.file(r"Program Files\X\data.bin");

    assert!(
        load_icon(
            &IconSource {
                path: plain,
                index: 0
            },
            32
        )
        .is_none()
    );
}

#[test]
fn an_install_folder_that_is_a_junction_is_not_measured() {
    let t = TestEnv::new();
    let target = t.path("Elsewhere");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("big.dat"), vec![0u8; 1000]).unwrap();
    let link = t.path(r"Program Files\Linked App");
    junction(&link, &target);
    let exe = t.file(r"Program Files\X\u.exe");
    t.entry("UninstallA", "Linked")
        .string("DisplayName", "Linked App")
        .string("InstallLocation", &link.display().to_string())
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);

    assert_eq!(compute_size(&program, &t.env), None);
}
