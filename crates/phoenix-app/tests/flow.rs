use phoenix_app::flow::{Flow, ItemStatus, Screen};
use phoenix_core::env::{Hive, RegistryLocation, RegistryView};
use phoenix_core::inventory::{InstalledProgram, ProgramId, UninstallCommand};
use phoenix_core::uninstall::{ProgramSnapshot, UninstallOutcome};

fn program(name: &str) -> InstalledProgram {
    InstalledProgram {
        id: ProgramId::new(name),
        name: name.to_owned(),
        publisher: None,
        version: None,
        install_location: None,
        install_date: None,
        size: None,
        icon: None,
        uninstaller: UninstallCommand::Missing {
            command_line: String::new(),
        },
        registry_key: RegistryLocation::new(
            Hive::LocalMachine,
            RegistryView::Native,
            format!(r"U\{name}"),
        ),
    }
}

fn snapshot(program: &InstalledProgram) -> ProgramSnapshot {
    ProgramSnapshot {
        id: program.id.clone(),
        name: program.name.clone(),
        publisher: None,
        install_location: None,
        related_folders: Vec::new(),
        registry_key: program.registry_key.clone(),
        product_code: None,
    }
}

fn statuses(flow: &Flow) -> Vec<ItemStatus> {
    match flow.screen() {
        Screen::Queue(items) => items.iter().map(|item| item.status.clone()).collect(),
        other => panic!("not on the queue screen: {other:?}"),
    }
}

/// Starts the next item and records `outcome` for it.
fn run_next(flow: &mut Flow, outcome: UninstallOutcome) {
    let (index, program) = flow.start_next().expect("an item to run");
    flow.record(index, snapshot(&program), outcome);
}

fn queue(names: &[&str]) -> Flow {
    let mut flow = Flow::new();
    flow.request_uninstall(names.iter().map(|name| program(name)).collect());
    flow.confirm_uninstall();
    flow
}

#[test]
fn starts_on_programs_and_ignores_an_empty_request() {
    let mut flow = Flow::new();

    flow.request_uninstall(Vec::new());

    assert!(matches!(flow.screen(), Screen::Programs));
}

#[test]
fn confirmation_lists_every_requested_program_and_cancel_changes_nothing() {
    let mut flow = Flow::new();
    flow.request_uninstall(vec![program("A"), program("B")]);

    let Screen::ConfirmUninstall(programs) = flow.screen() else {
        panic!("no confirmation")
    };
    assert_eq!(
        programs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["A", "B"]
    );

    flow.cancel();
    assert!(matches!(flow.screen(), Screen::Programs));
    assert!(flow.start_next().is_none());
}

#[test]
fn runs_one_uninstaller_at_a_time_in_order() {
    let mut flow = queue(&["A", "B"]);
    assert_eq!(statuses(&flow), [ItemStatus::Waiting, ItemStatus::Waiting]);

    let (first, program) = flow.start_next().unwrap();
    assert_eq!((first, program.name.as_str()), (0, "A"));
    assert!(
        flow.start_next().is_none(),
        "started a second uninstaller while one runs"
    );
    assert_eq!(statuses(&flow), [ItemStatus::Running, ItemStatus::Waiting]);

    flow.record(
        0,
        snapshot(&program),
        UninstallOutcome::Removed {
            reboot_required: false,
        },
    );
    let (second, program) = flow.start_next().unwrap();
    assert_eq!((second, program.name.as_str()), (1, "B"));
}

#[test]
fn keeps_going_after_failures_and_finishes() {
    let mut flow = queue(&["A", "B"]);

    run_next(
        &mut flow,
        UninstallOutcome::Failed {
            reason: "Acesso negado".into(),
        },
    );
    run_next(
        &mut flow,
        UninstallOutcome::Removed {
            reboot_required: true,
        },
    );

    assert_eq!(
        statuses(&flow),
        [
            ItemStatus::Failed {
                reason: "Acesso negado".into()
            },
            ItemStatus::Removed {
                reboot_required: true
            }
        ]
    );
    assert!(flow.queue_complete());
    flow.finish();
    assert!(matches!(flow.screen(), Screen::Programs));
}

#[test]
fn an_unconfirmed_uninstall_waits_for_a_recheck_or_ignore() {
    let mut flow = queue(&["A", "B"]);
    run_next(
        &mut flow,
        UninstallOutcome::NotConfirmed {
            exit_code: Some(1602),
        },
    );
    run_next(
        &mut flow,
        UninstallOutcome::NotConfirmed { exit_code: None },
    );
    assert!(!flow.queue_complete());

    flow.recheck(0, true);
    assert_eq!(
        statuses(&flow)[0],
        ItemStatus::NotConfirmed {
            exit_code: Some(1602)
        }
    );
    flow.recheck(0, false);
    assert_eq!(
        statuses(&flow)[0],
        ItemStatus::Removed {
            reboot_required: false
        }
    );
    assert!(!flow.queue_complete());

    flow.ignore(1);
    assert_eq!(statuses(&flow)[1], ItemStatus::Ignored);
    assert!(flow.queue_complete());
}

#[test]
fn a_missing_uninstaller_can_be_scanned_for_leftovers_or_ignored() {
    let mut flow = queue(&["A", "B"]);
    run_next(&mut flow, UninstallOutcome::UninstallerMissing);
    run_next(&mut flow, UninstallOutcome::UninstallerMissing);
    assert!(!flow.queue_complete());

    flow.scan_orphan(0);
    flow.ignore(1);

    assert_eq!(
        statuses(&flow),
        [ItemStatus::OrphanToScan, ItemStatus::Ignored]
    );
    assert!(flow.queue_complete());
}

#[test]
fn statuses_have_pt_br_labels() {
    assert_eq!(ItemStatus::Waiting.label(), "Aguardando");
    assert_eq!(ItemStatus::Running.label(), "Executando");
    assert_eq!(
        ItemStatus::Removed {
            reboot_required: false
        }
        .label(),
        "Removido"
    );
    assert_eq!(
        ItemStatus::Removed {
            reboot_required: true
        }
        .label(),
        "Removido · Reinicialização necessária"
    );
    assert_eq!(
        ItemStatus::NotConfirmed {
            exit_code: Some(1602)
        }
        .label(),
        "Cancelado / não confirmado (código 1602)"
    );
    assert_eq!(
        ItemStatus::NotConfirmed { exit_code: None }.label(),
        "Cancelado / não confirmado"
    );
    assert_eq!(
        ItemStatus::UninstallerMissing.label(),
        "Desinstalador não encontrado"
    );
    assert_eq!(
        ItemStatus::Failed {
            reason: "Acesso negado".into()
        }
        .label(),
        "Falhou: Acesso negado"
    );
    assert_eq!(ItemStatus::Ignored.label(), "Ignorado");
}
