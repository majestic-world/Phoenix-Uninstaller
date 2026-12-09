//! The uninstall flow as a state machine independent of GPUI:
//! Programs → confirmation → queue → (leftovers) → Programs.

use std::collections::HashSet;
use std::path::Path;

use crate::format::{format_size, plural};

use phoenix_core::guard::Refusal;
use phoenix_core::inventory::InstalledProgram;
use phoenix_core::leftovers::{Confidence, Leftover, LeftoverKind, Location, Reason};
use phoenix_core::removal::{RemovalReport, RemovalResult};
use phoenix_core::uninstall::{ProgramSnapshot, UninstallOutcome, requires_reboot};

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

    fn is_scanned(&self) -> bool {
        matches!(self, Self::Removed { .. } | Self::OrphanToScan)
    }
}

#[derive(Clone, Debug)]
pub struct QueueItem {
    pub program: InstalledProgram,
    /// Captured right before the uninstaller ran.
    pub snapshot: Option<ProgramSnapshot>,
    pub status: ItemStatus,
}

/// Leftovers of one program, split by kind; items are indices into the review.
#[derive(Debug, PartialEq, Eq)]
pub struct LeftoverGroup {
    pub program: String,
    pub sections: Vec<(LeftoverKind, Vec<usize>)>,
}

/// Leftovers found after the queue. Nothing starts selected.
#[derive(Debug)]
pub struct Review {
    /// The queue as it ended, in order.
    pub results: Vec<QueueItem>,
    scanning: bool,
    leftovers: Vec<Leftover>,
    selected: HashSet<usize>,
}

impl Review {
    pub fn scanning(&self) -> bool {
        self.scanning
    }

    pub fn is_empty(&self) -> bool {
        self.leftovers.is_empty()
    }

    pub fn len(&self) -> usize {
        self.leftovers.len()
    }

    pub fn leftover(&self, index: usize) -> &Leftover {
        &self.leftovers[index]
    }

    /// Groups in queue order, sections in kind order.
    pub fn groups(&self) -> Vec<LeftoverGroup> {
        self.results
            .iter()
            .filter_map(|item| {
                let mut sections: Vec<(LeftoverKind, Vec<usize>)> = Vec::new();
                for (index, leftover) in self.leftovers.iter().enumerate() {
                    if leftover.program != item.program.id {
                        continue;
                    }
                    match sections.iter_mut().find(|(kind, _)| *kind == leftover.kind) {
                        Some((_, items)) => items.push(index),
                        None => sections.push((leftover.kind, vec![index])),
                    }
                }
                sections.sort_by_key(|(kind, _)| *kind);
                (!sections.is_empty()).then(|| LeftoverGroup {
                    program: item.program.name.clone(),
                    sections,
                })
            })
            .collect()
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }

    pub fn toggle(&mut self, index: usize) {
        if index < self.leftovers.len() && !self.selected.remove(&index) {
            self.selected.insert(index);
        }
    }

    pub fn all_selected(&self) -> bool {
        !self.leftovers.is_empty() && self.selected.len() == self.leftovers.len()
    }

    /// "Selecionar tudo"; when everything is already selected it clears the selection.
    pub fn select_all(&mut self) {
        if self.all_selected() {
            self.selected.clear();
        } else {
            self.selected = (0..self.leftovers.len()).collect();
        }
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    /// How many of `indices` are selected; drives a group's checkbox.
    pub fn selected_in(&self, indices: &[usize]) -> usize {
        indices
            .iter()
            .filter(|index| self.selected.contains(index))
            .count()
    }

    /// A group's checkbox: selects every item of the group, or clears them when
    /// all are already selected.
    pub fn toggle_group(&mut self, indices: &[usize]) {
        if self.selected_in(indices) == indices.len() {
            for index in indices {
                self.selected.remove(index);
            }
        } else {
            self.selected.extend(
                indices
                    .iter()
                    .copied()
                    .filter(|&index| index < self.leftovers.len()),
            );
        }
    }

    pub fn can_remove(&self) -> bool {
        !self.selected.is_empty()
    }

    /// The selected leftovers in review order.
    fn selected_leftovers(&self) -> Vec<Leftover> {
        let mut indices: Vec<usize> = self.selected.iter().copied().collect();
        indices.sort_unstable();
        indices
            .into_iter()
            .map(|index| self.leftovers[index].clone())
            .collect()
    }

    pub fn remove_label(&self) -> String {
        match self.selected.len() {
            0 => "Remover selecionados".to_owned(),
            count => format!("Remover {}", plural(count, "item", "itens")),
        }
    }
}

/// The end of a flow that removed leftovers.
#[derive(Debug)]
pub struct Report {
    /// The queue as it ended, in order.
    pub results: Vec<QueueItem>,
    pub removal: RemovalReport,
}

#[derive(Debug)]
pub enum Screen {
    Programs,
    ConfirmUninstall(Vec<InstalledProgram>),
    Queue(Vec<QueueItem>),
    Review(Review),
    /// "Remover selecionados" asked for; the review stays underneath.
    ConfirmRemoval(Review),
    Removing(Review),
    Report(Report),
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
        match std::mem::replace(&mut self.screen, Screen::Programs) {
            Screen::ConfirmUninstall(_) => {}
            Screen::ConfirmRemoval(review) => self.screen = Screen::Review(review),
            screen @ (Screen::Programs
            | Screen::Queue(_)
            | Screen::Review(_)
            | Screen::Removing(_)
            | Screen::Report(_)) => self.screen = screen,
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

    /// "Verificar novamente" on an unconfirmed item. A restart the uninstaller
    /// asked for still applies once the registry confirms the removal.
    pub fn recheck(&mut self, index: usize, still_registered: bool) {
        if let Some(item) = self.item_mut(index)
            && let ItemStatus::NotConfirmed { exit_code } = item.status
            && !still_registered
        {
            item.status = ItemStatus::Removed {
                reboot_required: requires_reboot(exit_code),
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

    /// Once the queue is settled, moves to the review and returns the programs
    /// to scan: removed ones and orphans the user chose. `None` when there is
    /// nothing to scan or the scan already started.
    pub fn begin_scan(&mut self) -> Option<Vec<ProgramSnapshot>> {
        if !self.queue_complete() {
            return None;
        }
        let Screen::Queue(items) = &mut self.screen else {
            return None;
        };
        let targets: Vec<ProgramSnapshot> = items
            .iter()
            .filter(|item| item.status.is_scanned())
            .filter_map(|item| item.snapshot.clone())
            .collect();
        if targets.is_empty() {
            return None;
        }
        let results = std::mem::take(items);
        self.screen = Screen::Review(Review {
            results,
            scanning: true,
            leftovers: Vec::new(),
            selected: HashSet::new(),
        });
        Some(targets)
    }

    pub fn scan_finished(&mut self, leftovers: Vec<Leftover>) {
        if let Some(review) = self.review_mut() {
            review.leftovers = leftovers;
            review.scanning = false;
        }
    }

    /// Asks for confirmation before removing the selected leftovers.
    pub fn request_removal(&mut self) {
        if matches!(&self.screen, Screen::Review(review) if review.can_remove())
            && let Screen::Review(review) = std::mem::replace(&mut self.screen, Screen::Programs)
        {
            self.screen = Screen::ConfirmRemoval(review);
        }
    }

    /// Returns the leftovers to remove; empty unless a removal was being confirmed.
    pub fn confirm_removal(&mut self) -> Vec<Leftover> {
        match std::mem::replace(&mut self.screen, Screen::Programs) {
            Screen::ConfirmRemoval(review) => {
                let selected = review.selected_leftovers();
                self.screen = Screen::Removing(review);
                selected
            }
            screen @ (Screen::Programs
            | Screen::ConfirmUninstall(_)
            | Screen::Queue(_)
            | Screen::Review(_)
            | Screen::Removing(_)
            | Screen::Report(_)) => {
                self.screen = screen;
                Vec::new()
            }
        }
    }

    pub fn removal_finished(&mut self, removal: RemovalReport) {
        if let Screen::Removing(review) = &mut self.screen {
            let results = std::mem::take(&mut review.results);
            self.screen = Screen::Report(Report { results, removal });
        }
    }

    pub fn review_mut(&mut self) -> Option<&mut Review> {
        match &mut self.screen {
            Screen::Review(review) => Some(review),
            Screen::Programs
            | Screen::ConfirmUninstall(_)
            | Screen::Queue(_)
            | Screen::ConfirmRemoval(_)
            | Screen::Removing(_)
            | Screen::Report(_) => None,
        }
    }

    /// Back to the programs screen once the flow is over.
    pub fn finish(&mut self) {
        let over = match &self.screen {
            Screen::Queue(_) => self.queue_complete(),
            Screen::Review(review) => !review.scanning,
            Screen::Report(_) => true,
            Screen::Programs
            | Screen::ConfirmUninstall(_)
            | Screen::ConfirmRemoval(_)
            | Screen::Removing(_) => false,
        };
        if over {
            self.screen = Screen::Programs;
        }
    }

    fn item_mut(&mut self, index: usize) -> Option<&mut QueueItem> {
        match &mut self.screen {
            Screen::Queue(items) => items.get_mut(index),
            Screen::Programs
            | Screen::ConfirmUninstall(_)
            | Screen::Review(_)
            | Screen::ConfirmRemoval(_)
            | Screen::Removing(_)
            | Screen::Report(_) => None,
        }
    }
}

/// The item the uninstall dialog shows: the running one, else the first awaiting
/// a decision, else the next to run. `None` once every item is settled.
pub fn queue_focus(items: &[QueueItem]) -> Option<usize> {
    items
        .iter()
        .position(|item| item.status == ItemStatus::Running)
        .or_else(|| items.iter().position(|item| item.status.awaits_decision()))
        .or_else(|| {
            items
                .iter()
                .position(|item| item.status == ItemStatus::Waiting)
        })
}

/// Programs whose removal the registry confirmed.
pub fn uninstalled_count(results: &[QueueItem]) -> usize {
    results
        .iter()
        .filter(|item| matches!(item.status, ItemStatus::Removed { .. }))
        .count()
}

/// Shown on every screen that ends a queue in which an uninstaller asked for a restart.
pub const REBOOT_NOTE: &str = "Reinicie o computador para concluir a desinstalação.";

/// Whether an uninstaller of the queue asked for a restart.
pub fn reboot_required(results: &[QueueItem]) -> bool {
    results.iter().any(|item| {
        matches!(
            item.status,
            ItemStatus::Removed {
                reboot_required: true
            }
        )
    })
}

/// Display estimate: the size of each removed program before its uninstall,
/// plus what the cleanup removed outside those programs' folders. Leftovers
/// inside a program's folder are already part of its size.
pub fn removed_size_label(results: &[QueueItem], removal: Option<&RemovalReport>) -> String {
    let mut total: u64 = 0;
    let mut partial = false;
    let mut counted_folders: Vec<&Path> = Vec::new();
    for item in results {
        if matches!(item.status, ItemStatus::Removed { .. }) {
            match item.program.size {
                Some(size) => {
                    total = total.saturating_add(size.bytes);
                    counted_folders.extend(item.program.install_location.as_deref());
                }
                None => partial = true,
            }
        }
    }
    for (leftover, result) in removal.iter().flat_map(|removal| &removal.items) {
        if let Location::Path(path) = &leftover.location
            && was_removed(result)
            && !counted_folders.iter().any(|folder| is_inside(path, folder))
        {
            total = total.saturating_add(leftover.size.unwrap_or(0));
        }
    }
    match (partial, total) {
        (true, 0) => "Total removido: tamanho indisponível".to_owned(),
        (true, _) => format!("Total removido (parcial): {}", format_size(total)),
        (false, _) => format!("Total removido (estimado): {}", format_size(total)),
    }
}

/// Whether `path` is `folder` or lies below it, ignoring case.
fn is_inside(path: &Path, folder: &Path) -> bool {
    let path = path.to_string_lossy().to_lowercase();
    let folder = folder.to_string_lossy().to_lowercase();
    let folder = folder.trim_end_matches('\\');
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// The question of the uninstall confirmation.
pub fn confirm_question(count: usize) -> String {
    match count {
        1 => "Deseja realmente desinstalar o programa selecionado?".to_owned(),
        count => format!("Deseja realmente desinstalar os {count} programas selecionados?"),
    }
}

/// Title of the report; a cleanup of orphans alone uninstalled nothing.
pub fn report_headline(uninstalled: usize) -> String {
    match uninstalled {
        0 => "Limpeza concluída".to_owned(),
        count => success_headline(count),
    }
}

/// Title of the dialog that ends a flow.
pub fn success_headline(uninstalled: usize) -> String {
    match uninstalled {
        0 => "Nenhum programa foi desinstalado".to_owned(),
        count => format!(
            "Você desinstalou com sucesso {}",
            plural(count, "programa", "programas")
        ),
    }
}

/// Title of the leftover review.
pub fn leftovers_headline(uninstalled: usize) -> String {
    match uninstalled {
        0 => "Restos encontrados".to_owned(),
        count => format!(
            "{}, mas ainda restam estes itens:",
            plural(count, "programa desinstalado", "programas desinstalados")
        ),
    }
}

/// What a removal actually took away.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RemovalTotals {
    pub registry_entries: usize,
    /// Files, folders and shortcuts.
    pub paths: usize,
    /// Size of the removed paths, as measured by the scan.
    pub bytes: u64,
}

pub fn removal_totals(report: &RemovalReport) -> RemovalTotals {
    let mut totals = RemovalTotals::default();
    for (item, result) in &report.items {
        if !was_removed(result) {
            continue;
        }
        match item.location {
            Location::Registry(_) | Location::RegistryValue { .. } => totals.registry_entries += 1,
            Location::Path(_) => {
                totals.paths += 1;
                totals.bytes += item.size.unwrap_or(0);
            }
        }
    }
    totals
}

fn was_removed(result: &RemovalResult) -> bool {
    match result {
        RemovalResult::Removed | RemovalResult::DeletedPermanently | RemovalResult::Unlinked => {
            true
        }
        RemovalResult::AlreadyGone | RemovalResult::Refused(_) | RemovalResult::Failed(_) => false,
    }
}

pub fn kind_label(kind: LeftoverKind) -> &'static str {
    match kind {
        LeftoverKind::Folder => "Pastas",
        LeftoverKind::File => "Arquivos",
        LeftoverKind::Registry => "Registro",
        LeftoverKind::Shortcut => "Atalhos",
    }
}

pub fn confidence_label(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::High => "Alta",
        Confidence::Medium => "Média",
        Confidence::Low => "Baixa",
    }
}

pub fn reason_label(reason: Reason) -> &'static str {
    match reason {
        Reason::InstallFolder => "Pasta de instalação",
        Reason::RelatedFolder => "Pasta do desinstalador ou do ícone",
        Reason::NameMatches => "Nome igual ao do programa",
        Reason::NameSimilar => "Nome parecido com o do programa",
        Reason::ExplicitReference => "Aponta para a pasta do programa",
        Reason::ExecutableReference => {
            "Valor do Windows que referencia o executável ou o instalador"
        }
        Reason::ShortcutTarget => "Atalho para o programa",
        Reason::BrokenShortcut => "Atalho quebrado com o nome do programa",
        Reason::UninstallEntry => "Entrada de desinstalação órfã",
    }
}

pub fn location_label(location: &Location) -> String {
    match location {
        Location::Path(path) => path.display().to_string(),
        Location::Registry(key) => key.to_string(),
        Location::RegistryValue { key, name } => format!("{name} | {key}"),
    }
}

pub fn refusal_label(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::DriveRoot => "raiz de unidade",
        Refusal::SystemFolder => "pasta do Windows",
        Refusal::KnownFolder => "pasta do sistema ou do usuário",
        Refusal::ContainsKnownFolder => "contém uma pasta do sistema ou do usuário",
        Refusal::OtherProgram => "pertence a outro programa instalado",
        Refusal::ProtectedKey => "chave protegida do registro",
    }
}

pub fn result_label(result: &RemovalResult) -> String {
    match result {
        RemovalResult::Removed => "Removido".to_owned(),
        RemovalResult::DeletedPermanently => {
            "Excluído permanentemente: não coube na Lixeira".to_owned()
        }
        RemovalResult::Unlinked => "Link removido; o destino foi preservado".to_owned(),
        RemovalResult::AlreadyGone => "Já não existia".to_owned(),
        RemovalResult::Refused(refusal) => format!("Recusado: {}", refusal_label(*refusal)),
        RemovalResult::Failed(reason) => format!("Falhou: {reason}"),
    }
}

/// One line per non-empty outcome, inflected by quantity.
pub fn report_summary(report: &RemovalReport) -> Vec<String> {
    let count = |wanted: fn(&RemovalResult) -> bool| {
        report
            .items
            .iter()
            .filter(|(_, result)| wanted(result))
            .count()
    };
    [
        (
            count(|r| {
                matches!(
                    r,
                    RemovalResult::Removed
                        | RemovalResult::DeletedPermanently
                        | RemovalResult::Unlinked
                )
            }),
            "item removido",
            "itens removidos",
        ),
        (
            count(|r| *r == RemovalResult::AlreadyGone),
            "item já não existia",
            "itens já não existiam",
        ),
        (
            count(|r| matches!(r, RemovalResult::Refused(_))),
            "item recusado pela proteção",
            "itens recusados pela proteção",
        ),
        (
            count(|r| matches!(r, RemovalResult::Failed(_))),
            "item falhou",
            "itens falharam",
        ),
    ]
    .into_iter()
    .filter(|(count, _, _)| *count > 0)
    .map(|(count, singular, many)| plural(count, singular, many))
    .collect()
}
