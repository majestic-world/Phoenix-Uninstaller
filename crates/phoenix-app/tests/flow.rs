use phoenix_app::flow::{
    Flow, ItemStatus, Review, Screen, confirm_question, leftovers_headline, queue_focus,
    report_headline, success_headline, uninstalled_count,
};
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
fn a_recheck_keeps_the_restart_the_uninstaller_asked_for() {
    let mut flow = queue(&["A"]);
    run_next(
        &mut flow,
        UninstallOutcome::NotConfirmed {
            exit_code: Some(3010),
        },
    );

    flow.recheck(0, false);

    assert_eq!(
        statuses(&flow)[0],
        ItemStatus::Removed {
            reboot_required: true
        }
    );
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

#[test]
fn the_dialog_follows_the_running_item_then_the_one_awaiting_a_decision() {
    let mut flow = queue(&["A", "B", "C"]);
    let focus = |flow: &Flow| match flow.screen() {
        Screen::Queue(items) => queue_focus(items),
        other => panic!("not on the queue screen: {other:?}"),
    };
    assert_eq!(focus(&flow), Some(0), "the next item before it starts");

    run_next(
        &mut flow,
        UninstallOutcome::NotConfirmed { exit_code: None },
    );
    flow.start_next();
    assert_eq!(focus(&flow), Some(1), "the running item comes first");

    flow.record(
        1,
        snapshot(&program("B")),
        UninstallOutcome::UninstallerMissing,
    );
    assert_eq!(focus(&flow), Some(0), "then the first decision");

    flow.ignore(0);
    flow.ignore(1);
    run_next(
        &mut flow,
        UninstallOutcome::Removed {
            reboot_required: false,
        },
    );
    assert_eq!(focus(&flow), None, "nothing left once settled");
}

#[test]
fn headlines_are_inflected_by_quantity() {
    assert_eq!(success_headline(0), "Nenhum programa foi desinstalado");
    assert_eq!(
        success_headline(1),
        "Você desinstalou com sucesso 1 programa"
    );
    assert_eq!(
        success_headline(2),
        "Você desinstalou com sucesso 2 programas"
    );
    assert_eq!(
        confirm_question(1),
        "Deseja realmente desinstalar o programa selecionado?"
    );
    assert_eq!(
        confirm_question(3),
        "Deseja realmente desinstalar os 3 programas selecionados?"
    );
    assert_eq!(report_headline(0), "Limpeza concluída");
    assert_eq!(
        report_headline(2),
        "Você desinstalou com sucesso 2 programas"
    );
    assert_eq!(leftovers_headline(0), "Restos encontrados");
    assert_eq!(
        leftovers_headline(1),
        "1 programa desinstalado, mas ainda restam estes itens:"
    );
    assert_eq!(
        leftovers_headline(3),
        "3 programas desinstalados, mas ainda restam estes itens:"
    );
}

mod review {
    use super::*;
    use phoenix_core::leftovers::{Confidence, Leftover, LeftoverKind, Location, Reason};
    use std::path::PathBuf;

    fn leftover(program: &str, kind: LeftoverKind, path: &str) -> Leftover {
        Leftover {
            program: ProgramId::new(program),
            kind,
            location: Location::Path(PathBuf::from(path)),
            confidence: Confidence::High,
            reason: Reason::NameMatches,
            size: Some(10),
            contents: None,
        }
    }

    fn finished_queue() -> Flow {
        let mut flow = queue(&["A", "B", "C", "D"]);
        run_next(
            &mut flow,
            UninstallOutcome::Removed {
                reboot_required: false,
            },
        );
        run_next(&mut flow, UninstallOutcome::Failed { reason: "x".into() });
        run_next(&mut flow, UninstallOutcome::UninstallerMissing);
        run_next(
            &mut flow,
            UninstallOutcome::Removed {
                reboot_required: false,
            },
        );
        flow.scan_orphan(2);
        flow
    }

    fn review(flow: &Flow) -> &Review {
        match flow.screen() {
            Screen::Review(review) => review,
            other => panic!("not on the review screen: {other:?}"),
        }
    }

    #[test]
    fn scans_removed_programs_and_chosen_orphans_once_the_queue_is_settled() {
        let mut flow = queue(&["A", "B"]);
        run_next(
            &mut flow,
            UninstallOutcome::Removed {
                reboot_required: false,
            },
        );
        assert!(
            flow.begin_scan().is_none(),
            "scanned before the queue finished"
        );

        let mut flow = finished_queue();
        let targets = flow.begin_scan().expect("programs to scan");

        assert_eq!(
            targets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["A", "C", "D"]
        );
        assert!(review(&flow).scanning());
        assert!(flow.begin_scan().is_none(), "scanned twice");
    }

    #[test]
    fn nothing_to_scan_keeps_the_queue_until_the_user_finishes() {
        let mut flow = queue(&["A"]);
        run_next(&mut flow, UninstallOutcome::Failed { reason: "x".into() });

        assert!(flow.begin_scan().is_none());
        assert!(matches!(flow.screen(), Screen::Queue(_)));
    }

    #[test]
    fn leftovers_are_grouped_by_program_and_kind_and_start_unselected() {
        let mut flow = finished_queue();
        flow.begin_scan();

        flow.scan_finished(vec![
            leftover("D", LeftoverKind::Folder, r"C:\d"),
            leftover("A", LeftoverKind::Registry, r"C:\a-key"),
            leftover("A", LeftoverKind::Folder, r"C:\a1"),
            leftover("A", LeftoverKind::Folder, r"C:\a2"),
        ]);

        let review = review(&flow);
        assert!(!review.scanning());
        let groups: Vec<(String, Vec<(LeftoverKind, usize)>)> = review
            .groups()
            .into_iter()
            .map(|group| {
                (
                    group.program,
                    group
                        .sections
                        .iter()
                        .map(|(kind, items)| (*kind, items.len()))
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            groups,
            [
                (
                    "A".to_owned(),
                    vec![(LeftoverKind::Folder, 2), (LeftoverKind::Registry, 1)]
                ),
                ("D".to_owned(), vec![(LeftoverKind::Folder, 1)]),
            ]
        );
        assert_eq!(review.selected_count(), 0);
        assert!(!review.can_remove());
        assert_eq!(review.remove_label(), "Remover selecionados");
    }

    #[test]
    fn the_user_selects_items_one_by_one_or_all_at_once() {
        let mut flow = finished_queue();
        flow.begin_scan();
        flow.scan_finished(vec![
            leftover("A", LeftoverKind::Folder, r"C:\a1"),
            leftover("A", LeftoverKind::Folder, r"C:\a2"),
            leftover("D", LeftoverKind::Shortcut, r"C:\d.lnk"),
        ]);

        let review = flow.review_mut().unwrap();
        review.toggle(1);
        assert!(review.is_selected(1));
        assert_eq!(review.remove_label(), "Remover 1 item");
        review.toggle(1);
        assert_eq!(review.selected_count(), 0);

        review.select_all();
        assert_eq!(review.selected_count(), 3);
        assert!(review.can_remove());
        review.select_all();
        assert_eq!(
            review.selected_count(),
            0,
            "a second click clears the selection"
        );
    }

    #[test]
    fn a_group_checkbox_selects_its_items_or_clears_them_when_all_are_selected() {
        let mut flow = finished_queue();
        flow.begin_scan();
        flow.scan_finished(vec![
            leftover("A", LeftoverKind::Folder, r"C:\a1"),
            leftover("A", LeftoverKind::Folder, r"C:\a2"),
            leftover("D", LeftoverKind::Shortcut, r"C:\d.lnk"),
        ]);

        let review = flow.review_mut().unwrap();
        review.toggle(0);
        assert_eq!(review.selected_in(&[0, 1]), 1);
        review.toggle_group(&[0, 1]);
        assert_eq!(
            review.selected_in(&[0, 1]),
            2,
            "a partial group gets completed"
        );
        assert!(!review.is_selected(2), "other groups are untouched");
        review.toggle_group(&[0, 1]);
        assert_eq!(review.selected_count(), 0, "a full group gets cleared");
    }

    #[test]
    fn counts_only_the_programs_the_registry_confirmed_removed() {
        let mut flow = finished_queue();
        flow.begin_scan();
        assert_eq!(uninstalled_count(&review(&flow).results), 2);
    }

    #[test]
    fn an_empty_scan_can_be_finished() {
        let mut flow = finished_queue();
        flow.begin_scan();
        flow.scan_finished(Vec::new());

        assert!(review(&flow).is_empty());
        flow.finish();
        assert!(matches!(flow.screen(), Screen::Programs));
    }
}

mod removal {
    use super::*;
    use phoenix_app::flow::{QueueItem, removed_size_label};
    use phoenix_app::flow::{RemovalTotals, removal_totals, report_summary, result_label};
    use phoenix_core::guard::Refusal;
    use phoenix_core::inventory::{Size, SizeSource};
    use phoenix_core::leftovers::{Confidence, Leftover, LeftoverKind, Location, Reason};
    use phoenix_core::removal::{RemovalReport, RemovalResult};
    use std::path::PathBuf;

    fn leftover(path: &str) -> Leftover {
        Leftover {
            program: ProgramId::new("A"),
            kind: LeftoverKind::Folder,
            location: Location::Path(PathBuf::from(path)),
            confidence: Confidence::High,
            reason: Reason::NameMatches,
            size: None,
            contents: None,
        }
    }

    fn reviewing(paths: &[&str]) -> Flow {
        let mut flow = queue(&["A"]);
        run_next(
            &mut flow,
            UninstallOutcome::Removed {
                reboot_required: false,
            },
        );
        flow.begin_scan();
        flow.scan_finished(paths.iter().map(|path| leftover(path)).collect());
        flow
    }

    #[test]
    fn removal_needs_a_selection_and_a_confirmation() {
        let mut flow = reviewing(&[r"C:\a", r"C:\b", r"C:\c"]);
        flow.request_removal();
        assert!(
            matches!(flow.screen(), Screen::Review(_)),
            "asked to remove nothing"
        );

        let review = flow.review_mut().unwrap();
        review.toggle(2);
        review.toggle(0);
        flow.request_removal();
        assert!(matches!(flow.screen(), Screen::ConfirmRemoval(_)));

        flow.cancel();
        let Screen::Review(review) = flow.screen() else {
            panic!("cancel left the review")
        };
        assert_eq!(review.selected_count(), 2, "cancel lost the selection");

        flow.request_removal();
        let selected = flow.confirm_removal();
        let paths: Vec<String> = selected
            .iter()
            .map(|l| phoenix_app::flow::location_label(&l.location))
            .collect();
        assert_eq!(paths, [r"C:\a", r"C:\c"]);
        assert!(matches!(flow.screen(), Screen::Removing(_)));
        assert!(flow.confirm_removal().is_empty(), "confirmed twice");
    }

    #[test]
    fn the_report_ends_the_flow() {
        let mut flow = reviewing(&[r"C:\a"]);
        flow.review_mut().unwrap().toggle(0);
        flow.request_removal();
        let selected = flow.confirm_removal();

        flow.removal_finished(RemovalReport {
            items: vec![(selected[0].clone(), RemovalResult::Removed)],
            backup_folder: None,
        });
        let Screen::Report(report) = flow.screen() else {
            panic!("not on the report")
        };
        assert_eq!(
            uninstalled_count(&report.results),
            1,
            "the queue reaches the report"
        );
        assert_eq!(report.removal.items.len(), 1);

        flow.finish();
        assert!(matches!(flow.screen(), Screen::Programs));
    }

    #[test]
    fn final_size_adds_only_confirmed_programs_and_successfully_removed_leftovers() {
        let mb = 1024 * 1024;
        let mut app = program("A");
        app.size = Some(Size {
            bytes: 1024 * mb,
            source: SizeSource::Estimated,
        });
        let removed = QueueItem {
            program: app,
            snapshot: None,
            status: ItemStatus::Removed {
                reboot_required: false,
            },
        };
        let ignored = QueueItem {
            status: ItemStatus::Ignored,
            ..removed.clone()
        };
        let files = Leftover {
            size: Some(300 * mb),
            ..leftover(r"C:\cache")
        };
        let cleanup = RemovalReport {
            items: vec![
                (files.clone(), RemovalResult::Removed),
                (files, RemovalResult::Failed("em uso".into())),
            ],
            backup_folder: None,
        };
        let mut results = [removed, ignored];
        assert_eq!(
            removed_size_label(&results, Some(&cleanup)),
            "Total removido (estimado): 1,3 GB"
        );
        assert_eq!(
            removed_size_label(&results, None),
            "Total removido (estimado): 1,0 GB"
        );
        results[0].program.size = None;
        assert_eq!(
            removed_size_label(&results, Some(&cleanup)),
            "Total removido (parcial): 300,0 MB"
        );
        assert_eq!(
            removed_size_label(&results, None),
            "Total removido: tamanho indisponível"
        );
    }

    #[test]
    fn leftovers_inside_a_measured_program_folder_are_not_counted_twice() {
        let mb = 1024 * 1024;
        let mut app = program("A");
        app.install_location = Some(PathBuf::from(r"C:\Program Files\App"));
        app.size = Some(Size {
            bytes: 1024 * mb,
            source: SizeSource::Computed,
        });
        let results = [QueueItem {
            program: app,
            snapshot: None,
            status: ItemStatus::Removed {
                reboot_required: false,
            },
        }];
        let inside = Leftover {
            size: Some(256 * mb),
            ..leftover(r"c:\program files\app\data")
        };
        let outside = Leftover {
            size: Some(512 * mb),
            ..leftover(r"C:\ProgramData\App")
        };
        let cleanup = RemovalReport {
            items: vec![
                (inside, RemovalResult::Removed),
                (outside, RemovalResult::Removed),
            ],
            backup_folder: None,
        };

        assert_eq!(
            removed_size_label(&results, Some(&cleanup)),
            "Total removido (estimado): 1,5 GB"
        );
    }

    #[test]
    fn totals_count_removed_keys_values_and_paths_with_their_size() {
        let folder = Leftover {
            size: Some(300),
            ..leftover(r"C:\a")
        };
        let key = Leftover {
            kind: LeftoverKind::Registry,
            location: Location::Registry(RegistryLocation::new(
                Hive::CurrentUser,
                RegistryView::Native,
                r"Software\A",
            )),
            size: None,
            ..leftover(r"C:\a")
        };
        let value = Leftover {
            location: Location::RegistryValue {
                key: RegistryLocation::new(
                    Hive::CurrentUser,
                    RegistryView::Native,
                    r"Software\Cache",
                ),
                name: r"C:\A\a.exe".into(),
            },
            ..key.clone()
        };
        let report = RemovalReport {
            items: vec![
                (folder.clone(), RemovalResult::Removed),
                (folder.clone(), RemovalResult::Failed("em uso".into())),
                (key.clone(), RemovalResult::Removed),
                (value, RemovalResult::Removed),
                (key, RemovalResult::AlreadyGone),
            ],
            backup_folder: None,
        };

        assert_eq!(
            removal_totals(&report),
            RemovalTotals {
                registry_entries: 2,
                paths: 1,
                bytes: 300
            }
        );
    }

    #[test]
    fn the_report_summary_is_inflected_by_quantity() {
        let item = leftover(r"C:\a");
        let report = RemovalReport {
            items: vec![
                (item.clone(), RemovalResult::Removed),
                (item.clone(), RemovalResult::Unlinked),
                (item.clone(), RemovalResult::AlreadyGone),
                (item.clone(), RemovalResult::Refused(Refusal::OtherProgram)),
                (item.clone(), RemovalResult::Failed("em uso".into())),
            ],
            backup_folder: None,
        };

        assert_eq!(
            report_summary(&report),
            [
                "2 itens removidos",
                "1 item já não existia",
                "1 item recusado pela proteção",
                "1 item falhou"
            ]
        );
        assert_eq!(
            removal_totals(&report),
            RemovalTotals {
                registry_entries: 0,
                paths: 2,
                bytes: 0
            }
        );
        assert_eq!(
            result_label(&RemovalResult::Refused(Refusal::OtherProgram)),
            "Recusado: pertence a outro programa instalado"
        );
        assert_eq!(
            result_label(&RemovalResult::Failed("em uso".into())),
            "Falhou: em uso"
        );
    }
}
