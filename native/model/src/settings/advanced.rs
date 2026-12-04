//! The Advanced pane's maintenance actions and their confirmations (`settings-config.ts`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvancedAction {
    OpenDataFolder,
    ClearWaveformCache,
    RebuildLibraryIndex,
    ResetAppState,
    ExportLibraryBackup,
    ImportLibraryBackup,
}

/// The confirmation a destructive action asks for first.
pub struct Confirmation {
    pub title: &'static str,
    pub description: &'static str,
    pub action_label: &'static str,
}

impl AdvancedAction {
    pub const ALL: [Self; 6] = [
        Self::OpenDataFolder,
        Self::ClearWaveformCache,
        Self::RebuildLibraryIndex,
        Self::ResetAppState,
        Self::ExportLibraryBackup,
        Self::ImportLibraryBackup,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::OpenDataFolder => "Open data folder",
            Self::ClearWaveformCache => "Clear waveform cache",
            Self::RebuildLibraryIndex => "Rebuild library index",
            Self::ResetAppState => "Reset app state",
            Self::ExportLibraryBackup => "Export library backup",
            Self::ImportLibraryBackup => "Import library backup",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::OpenDataFolder => "Open Playhead's app data folder.",
            Self::ClearWaveformCache => "Remove generated waveform files so they can be rebuilt.",
            Self::RebuildLibraryIndex => {
                "Rescan every folder and remove tracks that no longer exist."
            }
            Self::ResetAppState => {
                "Clear saved playback/session state without removing your library."
            }
            Self::ExportLibraryBackup => "Save a JSON backup of your library and settings.",
            Self::ImportLibraryBackup => "Restore a previously exported Playhead backup.",
        }
    }

    /// `None` for actions that run straight away.
    pub fn confirmation(self) -> Option<Confirmation> {
        let confirm = |title, description, action_label| {
            Some(Confirmation {
                title,
                description,
                action_label,
            })
        };
        match self {
            Self::ClearWaveformCache => confirm(
                "Clear waveform cache?",
                "Playhead will remove generated waveform files and rebuild them when needed.",
                "Clear Cache",
            ),
            Self::RebuildLibraryIndex => confirm(
                "Rebuild library index?",
                "Playhead will rescan every folder and remove tracks that no longer exist.",
                "Rebuild Index",
            ),
            Self::ResetAppState => confirm(
                "Reset app state?",
                "This clears saved playback position and last session. Your library stays here.",
                "Reset State",
            ),
            Self::ImportLibraryBackup => confirm(
                "Import library backup?",
                "This replaces your current library and settings with the selected backup.",
                "Import Backup",
            ),
            Self::OpenDataFolder | Self::ExportLibraryBackup => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_destructive_actions_ask_first() {
        let asking: Vec<_> = AdvancedAction::ALL
            .into_iter()
            .filter(|action| action.confirmation().is_some())
            .collect();
        assert_eq!(
            asking,
            vec![
                AdvancedAction::ClearWaveformCache,
                AdvancedAction::RebuildLibraryIndex,
                AdvancedAction::ResetAppState,
                AdvancedAction::ImportLibraryBackup,
            ]
        );
    }
}
