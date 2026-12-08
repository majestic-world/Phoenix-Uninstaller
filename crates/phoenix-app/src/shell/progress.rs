//! Work units, not elapsed time: the queue occupies the first 70%, its scan the rest.

use phoenix_core::leftovers::ScanPhase;

const UNINSTALL_SHARE: usize = 70;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum ExternalReading {
    #[default]
    Awaiting,
    Measured(u8),
    Paused(u8),
}

impl ExternalReading {
    pub fn observe(self, sample: Option<u8>) -> Self {
        match (sample, self) {
            (Some(value), _) => Self::Measured(value),
            (None, Self::Measured(last) | Self::Paused(last)) => Self::Paused(last),
            (None, Self::Awaiting) => Self::Awaiting,
        }
    }

    pub fn percent(self) -> u8 {
        match self {
            Self::Awaiting => 0,
            Self::Measured(value) | Self::Paused(value) => value,
        }
    }
}

pub(super) fn uninstall_percent(index: usize, total: usize, reported: u8) -> u8 {
    ((100 * index + usize::from(reported)) * UNINSTALL_SHARE / (100 * total)) as u8
}

#[derive(Clone, Copy)]
pub(super) struct ScanProgress {
    pub percent: u8,
    pub detail: &'static str,
}

impl ScanProgress {
    pub const START: Self = Self {
        percent: UNINSTALL_SHARE as u8,
        detail: "Atualizando a lista de programas instalados…",
    };

    pub fn entering(index: usize, total: usize, phase: ScanPhase) -> Self {
        let (completed, detail) = match phase {
            ScanPhase::Folders => (0, "Procurando arquivos e pastas…"),
            ScanPhase::Registry => (1, "Verificando o Registro do Windows…"),
            ScanPhase::Shortcuts => (2, "Verificando atalhos…"),
            ScanPhase::Review => (
                3,
                "Conferindo os itens encontrados e o conteúdo das pastas…",
            ),
        };
        let percent =
            UNINSTALL_SHARE + (100 - UNINSTALL_SHARE) * (4 * index + completed) / (4 * total);
        Self {
            percent: percent as u8,
            detail,
        }
    }

    pub const READY: Self = Self {
        percent: 100,
        detail: "A lista de resíduos está pronta.",
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_samples_hold_position_before_during_and_after_uninstall() {
        let mut reading = ExternalReading::default();
        for (sample, expected) in [
            (None, ExternalReading::Awaiting),
            (Some(50), ExternalReading::Measured(50)),
            (None, ExternalReading::Paused(50)),
            (Some(100), ExternalReading::Measured(100)),
            (None, ExternalReading::Paused(100)),
            (None, ExternalReading::Paused(100)),
        ] {
            reading = reading.observe(sample);
            assert_eq!(reading, expected);
        }
        assert_eq!(
            uninstall_percent(0, 1, reading.percent()),
            ScanProgress::START.percent
        );
    }

    #[test]
    fn installer_and_verification_share_one_scale() {
        assert_eq!(uninstall_percent(0, 1, 50), 35);
        assert_eq!(uninstall_percent(0, 1, 100), ScanProgress::START.percent);
        assert_eq!(uninstall_percent(0, 2, 100), uninstall_percent(1, 2, 0));
        assert_eq!(uninstall_percent(1, 2, 50), 52);
        let phases = [
            ScanPhase::Folders,
            ScanPhase::Registry,
            ScanPhase::Shortcuts,
            ScanPhase::Review,
        ];
        let percentages: Vec<_> = (0..2)
            .flat_map(|i| phases.map(|phase| ScanProgress::entering(i, 2, phase).percent))
            .collect();
        assert_eq!(percentages, [70, 73, 77, 81, 85, 88, 92, 96]);
        assert_eq!(ScanProgress::READY.percent, 100);
    }
}
