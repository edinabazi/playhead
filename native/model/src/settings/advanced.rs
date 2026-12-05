//! The Advanced pane's maintenance actions and their confirmations (`settings-config.ts`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvancedAction {
    OpenDataFolder,
    ClearWaveformCache,
    RebuildLibraryIndex,
    ResetAppState,
    ExportLibraryBackup,
    ImportLibraryBackup,
    ClearPlayHistory,
}

/// The confirmation a destructive action asks for first.
pub struct Confirmation {
    pub title: &'static str,
    pub description: &'static str,
    pub action_label: &'static str,
}

impl AdvancedAction {
    pub const ALL: [Self; 7] = [
        Self::OpenDataFolder,
        Self::ClearWaveformCache,
        Self::RebuildLibraryIndex,
        Self::ResetAppState,
        Self::ExportLibraryBackup,
        Self::ImportLibraryBackup,
        Self::ClearPlayHistory,
    ];

    /// The order the Advanced pane lists them in: the one that removes something last.
    pub const LISTED: [Self; 7] = [
        Self::OpenDataFolder,
        Self::ClearWaveformCache,
        Self::RebuildLibraryIndex,
        Self::ExportLibraryBackup,
        Self::ImportLibraryBackup,
        Self::ClearPlayHistory,
        Self::ResetAppState,
    ];

    /// The word on its button.
    pub fn verb(self) -> &'static str {
        match self {
            Self::OpenDataFolder => "Open",
            Self::ClearWaveformCache => "Clear",
            Self::RebuildLibraryIndex => "Rebuild",
            Self::ResetAppState => "Reset",
            Self::ExportLibraryBackup => "Export",
            Self::ImportLibraryBackup => "Import",
            Self::ClearPlayHistory => "Clear",
        }
    }

    /// Whether it throws something away, so its button is a danger word.
    pub fn is_destructive(self) -> bool {
        matches!(self, Self::ResetAppState | Self::ClearPlayHistory)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::OpenDataFolder => "Open data folder",
            Self::ClearWaveformCache => "Clear waveform cache",
            Self::RebuildLibraryIndex => "Rebuild library index",
            Self::ResetAppState => "Reset app state",
            Self::ExportLibraryBackup => "Export library backup",
            Self::ImportLibraryBackup => "Import library backup",
            Self::ClearPlayHistory => "Clear listening history",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::OpenDataFolder => "Playhead's app data on this computer",
            Self::ClearWaveformCache => "They're drawn again when needed",
            Self::RebuildLibraryIndex => "Rescans every folder and drops missing tracks",
            Self::ResetAppState => "Playback and session state. Your library stays",
            Self::ExportLibraryBackup => "Your library and settings as JSON",
            Self::ImportLibraryBackup => "From an exported Playhead backup",
            Self::ClearPlayHistory => "Recently Played starts empty. Play counts stay",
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
            Self::ClearPlayHistory => confirm(
                "Clear listening history?",
                "Recently Played empties and your listening summary starts again. Play counts \
                 and Last.fm scrobbles stay.",
                "Clear History",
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
                AdvancedAction::ClearPlayHistory,
            ]
        );
    }
}
