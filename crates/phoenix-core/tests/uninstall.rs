mod common;

use std::time::{Duration, Instant};

use common::TestEnv;
use phoenix_core::inventory::{InstalledProgram, load_programs};
use phoenix_core::uninstall::{
    FinishSignal, ProgramSnapshot, UninstallOutcome, UninstallProgress, uninstall,
};

const FAKE: &str = env!("CARGO_BIN_EXE_fake-uninstaller");

fn register(t: &TestEnv, arguments: &str) -> InstalledProgram {
    t.entry("UninstallA", "Fake")
        .string("DisplayName", "Fake App")
        .string("Publisher", "Fake Corp")
        .string(
            "InstallLocation",
            &t.path(r"Program Files\Fake App").display().to_string(),
        )
        .string("UninstallString", &format!("\"{FAKE}\" {arguments}"));
    load_programs(&t.env).remove(0)
}

fn own_key(t: &TestEnv) -> String {
    format!(r"{}\UninstallA\Fake", t.registry.path)
}

#[test]
fn waits_for_child_processes_and_confirms_removal_by_the_registry() {
    let t = TestEnv::new();
    let marker = t.path("child-finished.txt");
    let program = register(
        &t,
        &format!(
            "--child-delay-ms 800 --marker \"{}\" --delete-key \"{}\"",
            marker.display(),
            own_key(&t)
        ),
    );

    let outcome = uninstall(&program, &t.env, &FinishSignal::new(), &Default::default());

    assert_eq!(
        outcome,
        UninstallOutcome::Removed {
            reboot_required: false
        }
    );
    assert!(
        marker.exists(),
        "returned before the child process finished"
    );
}

#[test]
fn an_entry_left_behind_is_not_confirmed() {
    let t = TestEnv::new();
    let program = register(&t, "--exit 1602");

    let outcome = uninstall(&program, &t.env, &FinishSignal::new(), &Default::default());

    assert_eq!(
        outcome,
        UninstallOutcome::NotConfirmed {
            exit_code: Some(1602)
        }
    );
}

#[test]
fn reboot_codes_are_reported_when_the_entry_is_gone() {
    let t = TestEnv::new();
    let program = register(&t, &format!("--delete-key \"{}\" --exit 3010", own_key(&t)));

    let outcome = uninstall(&program, &t.env, &FinishSignal::new(), &Default::default());

    assert_eq!(
        outcome,
        UninstallOutcome::Removed {
            reboot_required: true
        }
    );
}

#[test]
fn a_missing_uninstaller_is_never_run() {
    let t = TestEnv::new();
    t.entry("UninstallA", "Gone")
        .string("DisplayName", "Gone App")
        .string(
            "UninstallString",
            &format!("\"{}\"", t.path(r"Program Files\Gone\u.exe").display()),
        );
    let program = load_programs(&t.env).remove(0);

    assert_eq!(
        uninstall(&program, &t.env, &FinishSignal::new(), &Default::default()),
        UninstallOutcome::UninstallerMissing
    );
}

#[test]
fn finish_signal_stops_waiting_without_killing_the_uninstaller() {
    let t = TestEnv::new();
    let marker = t.path("late.txt");
    let program = register(
        &t,
        &format!("--child-delay-ms 3000 --marker \"{}\"", marker.display()),
    );
    let finish = FinishSignal::new();
    let trigger = finish.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        trigger.finish();
    });

    let started = Instant::now();
    let outcome = uninstall(&program, &t.env, &finish, &Default::default());

    assert!(
        started.elapsed() < Duration::from_millis(2500),
        "kept waiting after the finish signal"
    );
    assert_eq!(
        outcome,
        UninstallOutcome::NotConfirmed { exit_code: Some(0) }
    );
    std::thread::sleep(Duration::from_millis(3500));
    assert!(marker.exists(), "the uninstaller was killed");
}

#[test]
fn snapshot_ignores_generic_and_install_folders() {
    let t = TestEnv::new();
    let inside = t.file(r"Program Files\Plain\bin\unins000.exe");
    t.entry("UninstallA", "Plain")
        .string("DisplayName", "Plain App")
        .string(
            "InstallLocation",
            &t.path(r"Program Files\Plain").display().to_string(),
        )
        .string(
            "DisplayIcon",
            &t.env
                .folders
                .system_dir()
                .join("shell32.dll")
                .display()
                .to_string(),
        )
        .string("UninstallString", &format!("\"{}\"", inside.display()));
    let program = load_programs(&t.env).remove(0);

    let snapshot = ProgramSnapshot::of(&program, &t.env);

    assert!(
        snapshot.related_folders.is_empty(),
        "{:?}",
        snapshot.related_folders
    );
}

#[test]
fn snapshot_keeps_what_the_scan_needs_after_the_entry_is_gone() {
    let t = TestEnv::new();
    let exe = t.file(r"Users\Tester\AppData\Local\SnapUpdater\unins000.exe");
    t.entry("UninstallA", "{12345678-ABCD-ABCD-ABCD-1234567890AB}")
        .string("DisplayName", "Snap App")
        .string("Publisher", "Snap Inc.")
        .string(
            "InstallLocation",
            &t.path(r"Program Files\Snap").display().to_string(),
        )
        .string(
            "DisplayIcon",
            &t.path(r"Users\Tester\AppData\Local\SnapIcons\snap.ico")
                .display()
                .to_string(),
        )
        .string("UninstallString", &format!("\"{}\"", exe.display()));
    let program = load_programs(&t.env).remove(0);

    let snapshot = ProgramSnapshot::of(&program, &t.env);

    assert_eq!(snapshot.name, "Snap App");
    assert_eq!(snapshot.publisher.as_deref(), Some("Snap Inc."));
    assert_eq!(
        snapshot.install_location.as_deref(),
        Some(t.path(r"Program Files\Snap").as_path())
    );
    assert_eq!(
        snapshot.related_folders,
        [
            t.path(r"Users\Tester\AppData\Local\SnapUpdater"),
            t.path(r"Users\Tester\AppData\Local\SnapIcons")
        ]
    );
    assert_eq!(
        snapshot.product_code.as_deref(),
        Some("{12345678-ABCD-ABCD-ABCD-1234567890AB}")
    );
    assert_eq!(snapshot.registry_key, program.registry_key);
}

#[test]
fn an_ambiguous_uninstaller_is_never_run() {
    let t = TestEnv::new();
    t.file(r"Apps\Tool.exe");
    let real = t.file(r"Apps\Tool.exe Suite\uninstall.exe");
    t.entry("UninstallA", "Amb")
        .string("DisplayName", "Ambiguous App")
        .string("UninstallString", &format!("{} /x", real.display()));
    let program = load_programs(&t.env).remove(0);

    let outcome = uninstall(&program, &t.env, &FinishSignal::new(), &Default::default());

    assert!(
        matches!(outcome, UninstallOutcome::Failed { .. }),
        "{outcome:?}"
    );
}

#[test]
fn reads_only_its_own_live_determinate_progress_bar_including_a_relaunched_child() {
    fn expect_reading(progress: &UninstallProgress, expected: Option<u8>) {
        let start = Instant::now();
        loop {
            let actual = progress.percent();
            if actual == expected {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "expected {expected:?}, got {actual:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    let target = TestEnv::new();
    let other = TestEnv::new();
    let progress = UninstallProgress::default();
    let unrelated = UninstallProgress::default();
    std::thread::scope(|scope| {
        // Dropped before joining, including on panic, so neither fixture is left running.
        let controls = tempfile::tempdir().unwrap();
        let control = controls.path().join("target");
        let decoy = controls.path().join("other");
        std::fs::write(&control, "none").unwrap();
        std::fs::write(&decoy, "180").unwrap();
        for (t, file, readings, handoff) in [
            (&target, &control, &progress, "--child-delay-ms 0"),
            (&other, &decoy, &unrelated, ""),
        ] {
            let program = register(
                t,
                &format!("{handoff} --progress-control \"{}\"", file.display()),
            );
            scope.spawn(move || uninstall(&program, &t.env, &FinishSignal::new(), readings));
        }
        expect_reading(&unrelated, Some(80));
        assert_eq!(progress.percent(), None);
        std::fs::write(&control, "100").unwrap();
        expect_reading(&progress, Some(40));
        std::fs::write(&control, "marquee").unwrap();
        expect_reading(&progress, None);
        std::fs::write(&control, "50").unwrap();
        expect_reading(&progress, Some(15));
        std::fs::write(&control, "unresponsive").unwrap();
        expect_reading(&progress, None);
        std::fs::write(&control, "50").unwrap();
        expect_reading(&progress, Some(15));
        std::fs::write(&control, "none").unwrap();
        expect_reading(&progress, None);
        assert_eq!(unrelated.percent(), Some(80));
    });
    assert_eq!(
        unrelated.percent(),
        None,
        "a stopped run still has a reading"
    );
}

#[test]
fn an_entry_removed_before_its_turn_is_not_run_again() {
    let t = TestEnv::new();
    let marker = t.path("ran.txt");
    let program = register(&t, &format!("--marker \"{}\"", marker.display()));
    windows_registry::CURRENT_USER
        .remove_tree(own_key(&t))
        .unwrap();

    let outcome = uninstall(&program, &t.env, &FinishSignal::new(), &Default::default());

    assert_eq!(
        outcome,
        UninstallOutcome::Removed {
            reboot_required: false
        }
    );
    assert!(!marker.exists(), "ran the uninstaller of a removed entry");
}

#[test]
fn an_entry_that_now_holds_another_program_is_not_run() {
    let t = TestEnv::new();
    let marker = t.path("ran.txt");
    let program = register(&t, &format!("--marker \"{}\"", marker.display()));
    t.entry("UninstallA", "Fake")
        .string("DisplayName", "Something Else");

    let outcome = uninstall(&program, &t.env, &FinishSignal::new(), &Default::default());

    assert!(
        matches!(outcome, UninstallOutcome::Failed { .. }),
        "{outcome:?}"
    );
    assert!(!marker.exists());
}

#[test]
fn a_duplicate_left_in_another_root_keeps_the_program_registered() {
    let t = TestEnv::new();
    let program = register(&t, &format!("--delete-key \"{}\"", own_key(&t)));
    t.entry("UninstallB", "Fake")
        .string("DisplayName", "Fake App");

    let outcome = uninstall(&program, &t.env, &FinishSignal::new(), &Default::default());

    assert_eq!(
        outcome,
        UninstallOutcome::NotConfirmed { exit_code: Some(0) }
    );
}
