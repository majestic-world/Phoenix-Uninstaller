//! The uninstall flow as a state machine independent of GPUI:
//! Programs → confirmation → queue → (leftovers) → Programs.

use phoenix_core::inventory::InstalledProgram;
use phoenix_core::uninstall::{ProgramSnapshot, UninstallOutcome};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemStatus {
    Waiting,
    Running,
    Removed {
        reboot_required: bool,
    },
    /// The entry is still registered; awaits "Verificar novamente" or "Ignorar".
    NotConfirmed {
        exit_code: Option<u32>,
    },
    /// Awaits "Procurar restos" or "Ignorar".
    UninstallerMissing,
    /// The user chose to look for leftovers of a program whose uninstaller is missing.
    OrphanToScan,
    Failed {
        reason: String,
    },
    Ignored,
}

impl ItemStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Waiting => "Aguardando".to_owned(),
            Self::Running => "Executando".to_owned(),
            Self::Removed {
                reboot_required: false,
            } => "Removido".to_owned(),
            Self::Removed {
                reboot_required: true,
            } => "Removido · Reinicialização necessária".to_owned(),
            Self::NotConfirmed {
                exit_code: Some(code),
            } => format!("Cancelado / não confirmado (código {code})"),
            Self::NotConfirmed { exit_code: None } => "Cancelado / não confirmado".to_owned(),
            Self::UninstallerMissing => "Desinstalador não encontrado".to_owned(),
            Self::OrphanToScan => {
                "Desinstalador não encontrado · restos serão procurados".to_owned()
            }
            Self::Failed { reason } => format!("Falhou: {reason}"),
            Self::Ignored => "Ignorado".to_owned(),
        }
    }

    /// Whether the user must decide before the flow moves on.
    pub fn awaits_decision(&self) -> bool {
        matches!(self, Self::NotConfirmed { .. } | Self::UninstallerMissing)
    }

    fn is_settled(&self) -> bool {
        !matches!(self, Self::Waiting | Self::Running) && !self.awaits_decision()
    }
}

#[derive(Clone, Debug)]
pub struct QueueItem {
    pub program: InstalledProgram,
    /// Captured right before the uninstaller ran.
    pub snapshot: Option<ProgramSnapshot>,
    pub status: ItemStatus,
}

#[derive(Debug)]
pub enum Screen {
    Programs,
    ConfirmUninstall(Vec<InstalledProgram>),
    Queue(Vec<QueueItem>),
}

#[derive(Debug)]
pub struct Flow {
    screen: Screen,
}

impl Default for Flow {
    fn default() -> Self {
        Self::new()
    }
}

impl Flow {
    pub fn new() -> Self {
        Self {
            screen: Screen::Programs,
        }
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// Asks for confirmation before uninstalling `programs`.
    pub fn request_uninstall(&mut self, programs: Vec<InstalledProgram>) {
        if matches!(self.screen, Screen::Programs) && !programs.is_empty() {
            self.screen = Screen::ConfirmUninstall(programs);
        }
    }

    /// Closes a confirmation without doing anything.
    pub fn cancel(&mut self) {
        if matches!(self.screen, Screen::ConfirmUninstall(_)) {
            self.screen = Screen::Programs;
        }
    }

    pub fn confirm_uninstall(&mut self) {
        if let Screen::ConfirmUninstall(programs) = &mut self.screen {
            let items = std::mem::take(programs)
                .into_iter()
                .map(|program| QueueItem {
                    program,
                    snapshot: None,
                    status: ItemStatus::Waiting,
                })
                .collect();
            self.screen = Screen::Queue(items);
        }
    }

    /// Marks the next waiting item as running and returns it, unless one is running.
    pub fn start_next(&mut self) -> Option<(usize, InstalledProgram)> {
        let Screen::Queue(items) = &mut self.screen else {
            return None;
        };
        if items.iter().any(|item| item.status == ItemStatus::Running) {
            return None;
        }
        let index = items
            .iter()
            .position(|item| item.status == ItemStatus::Waiting)?;
        items[index].status = ItemStatus::Running;
        Some((index, items[index].program.clone()))
    }

    pub fn record(&mut self, index: usize, snapshot: ProgramSnapshot, outcome: UninstallOutcome) {
        let Some(item) = self.item_mut(index) else {
            return;
        };
        item.snapshot = Some(snapshot);
        item.status = match outcome {
            UninstallOutcome::Removed { reboot_required } => {
                ItemStatus::Removed { reboot_required }
            }
            UninstallOutcome::NotConfirmed { exit_code } => ItemStatus::NotConfirmed { exit_code },
            UninstallOutcome::UninstallerMissing => ItemStatus::UninstallerMissing,
            UninstallOutcome::Failed { reason } => ItemStatus::Failed { reason },
        };
    }

    /// "Verificar novamente" on an unconfirmed item.
    pub fn recheck(&mut self, index: usize, still_registered: bool) {
        if let Some(item) = self.item_mut(index)
            && matches!(item.status, ItemStatus::NotConfirmed { .. })
            && !still_registered
        {
            item.status = ItemStatus::Removed {
                reboot_required: false,
            };
        }
    }

    /// "Ignorar" on an item awaiting a decision.
    pub fn ignore(&mut self, index: usize) {
        if let Some(item) = self.item_mut(index)
            && item.status.awaits_decision()
        {
            item.status = ItemStatus::Ignored;
        }
    }

    /// "Procurar restos" on an item whose uninstaller is missing.
    pub fn scan_orphan(&mut self, index: usize) {
        if let Some(item) = self.item_mut(index)
            && item.status == ItemStatus::UninstallerMissing
        {
            item.status = ItemStatus::OrphanToScan;
        }
    }

    /// Every item ran and every decision was made.
    pub fn queue_complete(&self) -> bool {
        matches!(&self.screen, Screen::Queue(items) if items.iter().all(|item| item.status.is_settled()))
    }

    /// Back to the programs screen once the flow is over.
    pub fn finish(&mut self) {
        if self.queue_complete() {
            self.screen = Screen::Programs;
        }
    }

    fn item_mut(&mut self, index: usize) -> Option<&mut QueueItem> {
        match &mut self.screen {
            Screen::Queue(items) => items.get_mut(index),
            _ => None,
        }
    }
}
