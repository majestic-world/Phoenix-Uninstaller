mod common;

use common::TestEnv;
use phoenix_core::date::Date;
use phoenix_core::inventory::{InstalledProgram, SizeSource, UninstallCommand, load_programs};

fn names(programs: &[InstalledProgram]) -> Vec<&str> {
    let mut names: Vec<&str> = programs.iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    names
}

#[test]
fn lists_visible_entries_and_hides_what_programs_and_features_hides() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\App\uninstall.exe");
    let command = format!("\"{}\"", exe.display());
    t.entry("UninstallA", "Visible")
        .string("DisplayName", "Visible App")
        .string("UninstallString", &command);
    t.entry("UninstallA", "NoName")
        .string("UninstallString", &command);
    t.entry("UninstallA", "BlankName")
        .string("DisplayName", "  ")
        .string("UninstallString", &command);
    t.entry("UninstallA", "NoUninstall")
        .string("DisplayName", "No Uninstall");
    t.entry("UninstallA", "System")
        .string("DisplayName", "System Thing")
        .string("UninstallString", &command)
        .dword("SystemComponent", 1);
    t.entry("UninstallA", "Patch")
        .string("DisplayName", "Patch For App")
        .string("UninstallString", &command)
        .string("ParentKeyName", "Visible");
    t.entry("UninstallA", "KB1")
        .string("DisplayName", "Security Update KB1")
        .string("UninstallString", &command)
        .string("ReleaseType", "Security Update");
    t.entry("UninstallA", "KB2")
        .string("DisplayName", "Hotfix KB2")
        .string("UninstallString", &command)
        .string("ReleaseType", "hotfix");
    t.entry("UninstallA", "KB3")
        .string("DisplayName", "Update KB3")
        .string("UninstallString", &command)
        .string("ReleaseType", "Update");

    let programs = load_programs(&t.env);

    assert_eq!(names(&programs), ["Visible App"]);
}

#[test]
fn an_entry_registered_in_two_views_is_listed_once() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Dup\uninstall.exe");
    let command = format!("\"{}\"", exe.display());
    t.entry("UninstallA", "Dup")
        .string("DisplayName", "Dup App")
        .string("UninstallString", &command);
    t.entry("UninstallB", "Dup")
        .string("DisplayName", "Dup App")
        .string("UninstallString", &command);
    t.entry("UninstallB", "Other")
        .string("DisplayName", "Other App")
        .string("UninstallString", &command);

    let programs = load_programs(&t.env);

    assert_eq!(names(&programs), ["Dup App", "Other App"]);
    let dup = programs.iter().find(|p| p.name == "Dup App").unwrap();
    assert_eq!(dup.registry_key, t.registry.location(r"UninstallA\Dup"));
}

#[test]
fn exposes_entry_details() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\Acme Editor\unins000.exe");
    t.entry("UninstallA", "AcmeEditor")
        .string("DisplayName", "Acme Editor")
        .string("Publisher", "Acme Inc.")
        .string("DisplayVersion", "3.2.1")
        .string(
            "InstallLocation",
            &format!("{}\\", t.path(r"Program Files\Acme Editor").display()),
        )
        .string("InstallDate", "20261123")
        .dword("EstimatedSize", 2048)
        .string("DisplayIcon", &format!("\"{}\",2", exe.display()))
        .string("UninstallString", &format!("\"{}\"", exe.display()));

    let programs = load_programs(&t.env);

    let program = &programs[0];
    assert_eq!(program.name, "Acme Editor");
    assert_eq!(program.publisher.as_deref(), Some("Acme Inc."));
    assert_eq!(program.version.as_deref(), Some("3.2.1"));
    assert_eq!(
        program.install_location.as_deref(),
        Some(t.path(r"Program Files\Acme Editor").as_path())
    );
    assert_eq!(program.install_date, Date::new(2026, 11, 23));
    let size = program.size.expect("estimated size");
    assert_eq!(size.bytes, 2048 * 1024);
    assert_eq!(size.source, SizeSource::Estimated);
    let icon = program.icon.as_ref().expect("icon source");
    assert_eq!(icon.path, exe);
    assert_eq!(icon.index, 2);
    assert_eq!(
        program.registry_key,
        t.registry.location(r"UninstallA\AcmeEditor")
    );
}

#[test]
fn missing_or_invalid_install_date_falls_back_to_the_key_write_date() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\D\u.exe");
    let command = format!("\"{}\"", exe.display());
    t.entry("UninstallA", "Invalid")
        .string("DisplayName", "Invalid Date")
        .string("InstallDate", "20261341")
        .string("UninstallString", &command);
    t.entry("UninstallA", "Missing")
        .string("DisplayName", "Missing Date")
        .string("UninstallString", &command);

    let programs = load_programs(&t.env);

    let today = Date::today();
    for program in &programs {
        assert_eq!(program.install_date, Some(today), "{}", program.name);
    }
    assert_eq!(programs.len(), 2);
}

#[test]
fn unknown_size_when_no_estimate() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\S\u.exe");
    t.entry("UninstallA", "S")
        .string("DisplayName", "Sizeless")
        .string("UninstallString", &format!("\"{}\"", exe.display()));

    let programs = load_programs(&t.env);

    assert_eq!(programs[0].size, None);
}

fn command_for(t: &TestEnv, uninstall_string: &str) -> UninstallCommand {
    t.entry("UninstallA", "Cmd")
        .string("DisplayName", "Cmd App")
        .string("UninstallString", uninstall_string);
    load_programs(&t.env).remove(0).uninstaller
}

#[test]
fn resolves_a_quoted_executable_with_arguments() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\My App\unins000.exe");

    let command = command_for(&t, &format!("\"{}\" /SILENT", exe.display()));

    assert_eq!(
        command,
        UninstallCommand::Executable {
            program: exe,
            arguments: "/SILENT".into()
        }
    );
}

#[test]
fn resolves_an_unquoted_executable_path_with_spaces() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\My App\uninstall.exe");
    // A planted "Program.exe" must never win over the real uninstaller path.
    t.file("Program.exe");

    let command = command_for(&t, &format!("{} /x now", exe.display()));

    assert_eq!(
        command,
        UninstallCommand::Executable {
            program: exe,
            arguments: "/x now".into()
        }
    );
}

#[test]
fn msi_repair_command_becomes_a_windows_installer_uninstall() {
    let t = TestEnv::new();

    let command = command_for(&t, "MsiExec.exe /I{12345678-ABCD-ABCD-ABCD-1234567890AB}");

    assert_eq!(
        command,
        UninstallCommand::WindowsInstaller {
            product_code: "{12345678-ABCD-ABCD-ABCD-1234567890AB}".into()
        }
    );
}

#[test]
fn missing_executable_is_reported_as_missing() {
    let t = TestEnv::new();
    let gone = t.path(r"Program Files\Gone\uninstall.exe");
    let line = format!("\"{}\" /S", gone.display());

    let command = command_for(&t, &line);

    assert_eq!(command, UninstallCommand::Missing { command_line: line });
}

#[test]
fn windows_installer_entries_always_uninstall_through_msiexec() {
    let t = TestEnv::new();
    let wrapper = t.file(r"ProgramData\Package Cache\wrapper.exe");
    t.entry("UninstallA", "{12345678-ABCD-ABCD-ABCD-1234567890AB}")
        .string("DisplayName", "Msi App")
        .dword("WindowsInstaller", 1)
        .string(
            "UninstallString",
            &format!("\"{}\" /uninstall", wrapper.display()),
        );

    let command = load_programs(&t.env).remove(0).uninstaller;

    assert_eq!(
        command,
        UninstallCommand::WindowsInstaller {
            product_code: "{12345678-ABCD-ABCD-ABCD-1234567890AB}".into()
        }
    );
}

#[test]
fn an_unquoted_command_with_several_existing_executable_prefixes_is_not_run() {
    let t = TestEnv::new();
    t.file(r"Apps\Tool.exe");
    let real = t.file(r"Apps\Tool.exe Suite\uninstall.exe");
    let line = format!("{} /x", real.display());

    let command = command_for(&t, &line);

    assert_eq!(command, UninstallCommand::Ambiguous { command_line: line });
}

#[test]
fn an_unquoted_command_whose_executable_is_gone_never_falls_back_to_a_shorter_one() {
    let t = TestEnv::new();
    t.file(r"Apps\Tool.exe");
    let gone = t.path(r"Apps\Tool.exe Suite\uninstall.exe");
    let line = format!("{} /x", gone.display());

    let command = command_for(&t, &line);

    assert_eq!(command, UninstallCommand::Ambiguous { command_line: line });
}

#[test]
fn switches_after_the_executable_do_not_make_it_ambiguous() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\My App\unins.exe");

    let command = command_for(&t, &format!("{} /log=report.exe --quiet", exe.display()));

    assert_eq!(
        command,
        UninstallCommand::Executable {
            program: exe,
            arguments: "/log=report.exe --quiet".into()
        }
    );
}

#[test]
fn a_folder_name_starting_with_a_dash_is_part_of_the_path() {
    let t = TestEnv::new();
    t.file(r"Apps\Tool.exe");
    let real = t.file(r"Apps\Tool.exe -Suite\uninstall.exe");
    let line = format!("{} /x", real.display());

    let command = command_for(&t, &line);

    assert_eq!(command, UninstallCommand::Ambiguous { command_line: line });
}

#[test]
fn a_lone_dash_in_a_folder_name_is_not_a_switch() {
    let t = TestEnv::new();
    t.file(r"Apps\Tool.exe");
    let gone = t.path(r"Apps\Tool.exe - Suite\uninstall.exe");
    let line = format!("{} /x", gone.display());

    let command = command_for(&t, &line);

    assert_eq!(command, UninstallCommand::Ambiguous { command_line: line });
}

#[test]
fn a_slash_switch_holding_a_path_is_an_argument() {
    let t = TestEnv::new();
    let exe = t.file(r"Program Files\My App\unins.exe");

    let command = command_for(&t, &format!(r"{} /LOG=C:\Logs\report.exe", exe.display()));

    assert_eq!(
        command,
        UninstallCommand::Executable {
            program: exe,
            arguments: r"/LOG=C:\Logs\report.exe".into()
        }
    );
}

#[test]
fn a_dash_word_inside_a_folder_name_keeps_the_command_ambiguous() {
    let t = TestEnv::new();
    t.file(r"Apps\Tool.exe");
    let gone = t.path(r"Apps\Tool.exe -Beta Suite\uninstall.exe");
    let line = format!("{} /x", gone.display());

    let command = command_for(&t, &line);

    assert_eq!(command, UninstallCommand::Ambiguous { command_line: line });
}

#[test]
fn msiexec_commands_that_would_install_or_repair_are_never_run() {
    for line in [
        r"MsiExec.exe /I C:\Setup\app.msi",
        r"MsiExec.exe /fa {12345678-ABCD-ABCD-ABCD-1234567890AB}",
        "MsiExec.exe /qb",
    ] {
        let t = TestEnv::new();
        assert_eq!(
            command_for(&t, line),
            UninstallCommand::NotAnUninstall {
                command_line: line.to_owned()
            },
            "{line}"
        );
    }
}

#[test]
fn msiexec_takes_the_product_code_of_its_action_not_of_a_log_path() {
    let t = TestEnv::new();

    let command = command_for(
        &t,
        r#"MsiExec.exe /L*v "C:\Logs\{AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA}.log" /X {12345678-ABCD-ABCD-ABCD-1234567890AB}"#,
    );

    assert_eq!(
        command,
        UninstallCommand::WindowsInstaller {
            product_code: "{12345678-ABCD-ABCD-ABCD-1234567890AB}".into()
        }
    );
}

#[test]
fn a_tab_separates_the_executable_from_its_switches() {
    let t = TestEnv::new();
    let exe = t.file(r"Tools\uninstall.exe");

    let command = command_for(&t, &format!("{}\t/S", exe.display()));

    assert_eq!(
        command,
        UninstallCommand::Executable {
            program: exe,
            arguments: "/S".into()
        }
    );
}
