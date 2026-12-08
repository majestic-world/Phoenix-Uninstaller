//! Screen state independent of GPUI.

use std::cmp::Reverse;
use std::collections::HashSet;

use phoenix_core::date::Date;
use phoenix_core::inventory::{InstalledProgram, ProgramId, Size};

use crate::format::plural;

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeFilter {
    #[default]
    Any,
    Under100Mb,
    From100MbTo1Gb,
    From1To10Gb,
    Over10Gb,
}

impl SizeFilter {
    pub const ALL: [Self; 5] = [
        Self::Any,
        Self::Under100Mb,
        Self::From100MbTo1Gb,
        Self::From1To10Gb,
        Self::Over10Gb,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Qualquer tamanho",
            Self::Under100Mb => "< 100 MB",
            Self::From100MbTo1Gb => "100 MB–1 GB",
            Self::From1To10Gb => "1–10 GB",
            Self::Over10Gb => "> 10 GB",
        }
    }

    /// `< 100 MB`, `[100 MB, 1 GB)`, `[1 GB, 10 GB]` and `> 10 GB`.
    fn accepts(self, size: Option<Size>) -> bool {
        let Some(bytes) = size.map(|size| size.bytes) else {
            return self == Self::Any;
        };
        match self {
            Self::Any => true,
            Self::Under100Mb => bytes < 100 * MB,
            Self::From100MbTo1Gb => (100 * MB..GB).contains(&bytes),
            Self::From1To10Gb => (GB..=10 * GB).contains(&bytes),
            Self::Over10Gb => bytes > 10 * GB,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateFilter {
    #[default]
    Any,
    Last7Days,
    Last30Days,
    Last6Months,
    OverOneYear,
}

impl DateFilter {
    pub const ALL: [Self; 5] = [
        Self::Any,
        Self::Last7Days,
        Self::Last30Days,
        Self::Last6Months,
        Self::OverOneYear,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Qualquer data",
            Self::Last7Days => "Últimos 7 dias",
            Self::Last30Days => "Últimos 30 dias",
            Self::Last6Months => "Últimos 6 meses",
            Self::OverOneYear => "Mais de 1 ano",
        }
    }

    fn accepts(self, date: Option<Date>, today: Date) -> bool {
        if self == Self::Any {
            return true;
        }
        let Some(date) = date else { return false };
        let days_ago = date.days_until(today);
        match self {
            Self::Any => true,
            Self::Last7Days => days_ago < 7,
            Self::Last30Days => days_ago < 30,
            Self::Last6Months => days_ago < 183,
            Self::OverOneYear => days_ago > 365,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    Name,
    /// Largest first; unknown sizes last (`None` sorts after every `Some` once reversed).
    #[default]
    Size,
    /// Newest first; unknown dates last.
    InstallDate,
}

impl SortOrder {
    pub const ALL: [Self; 3] = [Self::Name, Self::Size, Self::InstallDate];

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Nome",
            Self::Size => "Tamanho",
            Self::InstallDate => "Data de instalação",
        }
    }
}

/// Programs screen: search, filters, sort and the selection.
pub struct ProgramList {
    programs: Vec<InstalledProgram>,
    today: Date,
    search: String,
    size_filter: SizeFilter,
    date_filter: DateFilter,
    sort: SortOrder,
    selection: HashSet<ProgramId>,
    /// Indices into `programs` in sort order.
    order: Vec<usize>,
    /// Indices into `programs` that pass search and filters, in sort order.
    visible: Vec<usize>,
}

impl ProgramList {
    pub fn new(programs: Vec<InstalledProgram>, today: Date) -> Self {
        let mut list = Self {
            programs: Vec::new(),
            today,
            search: String::new(),
            size_filter: SizeFilter::default(),
            date_filter: DateFilter::default(),
            sort: SortOrder::default(),
            selection: HashSet::new(),
            order: Vec::new(),
            visible: Vec::new(),
        };
        list.set_programs(programs, today);
        list
    }

    /// Replaces the inventory (after a reload); the selection keeps only programs still present.
    pub fn set_programs(&mut self, programs: Vec<InstalledProgram>, today: Date) {
        self.programs = programs;
        self.today = today;
        let present: HashSet<&ProgramId> = self.programs.iter().map(|p| &p.id).collect();
        self.selection.retain(|id| present.contains(id));
        self.resort();
    }

    /// Replaces a program's size, keeping it where it is in the inventory.
    pub fn set_size(&mut self, id: &ProgramId, size: Size) {
        if let Some(program) = self.programs.iter_mut().find(|p| &p.id == id) {
            program.size = Some(size);
            self.resort();
        }
    }

    pub fn programs(&self) -> &[InstalledProgram] {
        &self.programs
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn set_search(&mut self, search: &str) {
        self.search = search.trim().to_lowercase();
        self.refilter();
    }

    pub fn size_filter(&self) -> SizeFilter {
        self.size_filter
    }

    pub fn set_size_filter(&mut self, filter: SizeFilter) {
        self.size_filter = filter;
        self.refilter();
    }

    pub fn date_filter(&self) -> DateFilter {
        self.date_filter
    }

    pub fn set_date_filter(&mut self, filter: DateFilter) {
        self.date_filter = filter;
        self.refilter();
    }

    pub fn sort(&self) -> SortOrder {
        self.sort
    }

    pub fn set_sort(&mut self, sort: SortOrder) {
        self.sort = sort;
        self.resort();
    }

    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    pub fn visible_at(&self, index: usize) -> &InstalledProgram {
        &self.programs[self.visible[index]]
    }

    pub fn visible(&self) -> impl Iterator<Item = &InstalledProgram> {
        self.visible.iter().map(|&i| &self.programs[i])
    }

    pub fn toggle(&mut self, id: &ProgramId) {
        if !self.selection.remove(id) {
            self.selection.insert(id.clone());
        }
    }

    pub fn is_selected(&self, id: &ProgramId) -> bool {
        self.selection.contains(id)
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    pub fn selected_count(&self) -> usize {
        self.selection.len()
    }

    /// Every selected program, including those hidden by search or filters, in sort order.
    pub fn selected(&self) -> impl Iterator<Item = &InstalledProgram> {
        self.order
            .iter()
            .map(|&i| &self.programs[i])
            .filter(|p| self.selection.contains(&p.id))
    }

    pub fn can_uninstall(&self) -> bool {
        !self.selection.is_empty()
    }

    pub fn uninstall_label(&self) -> String {
        match self.selection.len() {
            0 => "Desinstalar".to_owned(),
            count => format!("Desinstalar ({count})"),
        }
    }

    pub fn count_label(&self) -> String {
        match self.visible.len() {
            0 => "Nenhum programa encontrado".to_owned(),
            count => plural(count, "programa encontrado", "programas encontrados"),
        }
    }

    /// The three most recently installed programs with a relative date.
    pub fn recent(&self) -> impl Iterator<Item = (&InstalledProgram, String)> {
        let mut dated: Vec<(&InstalledProgram, Date)> = self
            .programs
            .iter()
            .filter_map(|p| Some((p, p.install_date?)))
            .collect();
        dated.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
        dated
            .into_iter()
            .take(3)
            .map(|(program, date)| (program, relative_date(date, self.today)))
    }

    fn resort(&mut self) {
        let programs = &self.programs;
        let mut order: Vec<usize> = (0..programs.len()).collect();
        let name = |i: usize| programs[i].name.to_lowercase();
        match self.sort {
            SortOrder::Name => order.sort_by_cached_key(|&i| name(i)),
            SortOrder::Size => order.sort_by_cached_key(|&i| {
                (Reverse(programs[i].size.map(|size| size.bytes)), name(i))
            }),
            SortOrder::InstallDate => {
                order.sort_by_cached_key(|&i| (Reverse(programs[i].install_date), name(i)))
            }
        }
        self.order = order;
        self.refilter();
    }

    fn refilter(&mut self) {
        let visible = self
            .order
            .iter()
            .copied()
            .filter(|&i| {
                let program = &self.programs[i];
                (self.search.is_empty() || program.name.to_lowercase().contains(&self.search))
                    && self.size_filter.accepts(program.size)
                    && self.date_filter.accepts(program.install_date, self.today)
            })
            .collect();
        self.visible = visible;
    }
}

/// `Hoje`, `Ontem` or `N dias atrás`.
pub fn relative_date(date: Date, today: Date) -> String {
    match date.days_until(today) {
        ..=0 => "Hoje".to_owned(),
        1 => "Ontem".to_owned(),
        days => format!("{days} dias atrás"),
    }
}
