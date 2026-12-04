use super::collections::fallback_source;
use super::{now_iso, Change};
use crate::records::{
    FieldKind, MatchMode, SelectedSource, SmartPlaylist, SmartPlaylistField, SmartPlaylistRule,
    SourceType,
};
use crate::shell::{LibraryShell, ShellKey};

#[derive(Clone, Debug, PartialEq)]
pub struct SmartPlaylistDraft {
    pub name: String,
    pub match_mode: MatchMode,
    pub rules: Vec<SmartPlaylistRule>,
}

impl SmartPlaylistDraft {
    /// A new playlist starts with one Genre rule, as in Electron.
    pub fn blank() -> Self {
        Self {
            name: String::new(),
            match_mode: MatchMode::All,
            rules: vec![new_rule(SmartPlaylistField::Genre)],
        }
    }

    pub fn from_playlist(playlist: &SmartPlaylist) -> Self {
        Self {
            name: playlist.name.clone(),
            match_mode: playlist.match_mode,
            rules: playlist.rules.clone(),
        }
    }

    /// Create (or Save) needs a name and at least one rule.
    pub fn can_save(&self) -> bool {
        !self.name.trim().is_empty() && !self.rules.is_empty()
    }

    /// Changing a rule's field resets its operator and value to fit the new field.
    pub fn set_field(&mut self, rule_id: &str, field: SmartPlaylistField) {
        if let Some(rule) = self.rules.iter_mut().find(|rule| rule.id == rule_id) {
            if rule.field != field {
                let id = rule.id.clone();
                *rule = new_rule(field);
                rule.id = id;
            }
        }
    }

    pub fn rule_mut(&mut self, rule_id: &str) -> Option<&mut SmartPlaylistRule> {
        self.rules.iter_mut().find(|rule| rule.id == rule_id)
    }

    /// The last rule cannot be removed.
    pub fn remove_rule(&mut self, rule_id: &str) {
        if self.rules.len() > 1 {
            self.rules.retain(|rule| rule.id != rule_id);
        }
    }

    pub fn add_rule(&mut self) {
        self.rules.push(new_rule(SmartPlaylistField::Genre));
    }

    /// The rules as the core's draft count takes them.
    pub fn rules_json(&self) -> String {
        serde_json::to_string(&self.rules).unwrap_or_else(|_| "[]".into())
    }

    pub fn match_str(&self) -> &'static str {
        match self.match_mode {
            MatchMode::All => "all",
            MatchMode::Any => "any",
        }
    }
}

/// A rule for `field` with its first operator; dates start at 30 days.
pub fn new_rule(field: SmartPlaylistField) -> SmartPlaylistRule {
    let kind = field.kind();
    SmartPlaylistRule {
        id: uuid::Uuid::new_v4().to_string(),
        field,
        operator: kind.operators()[0],
        value: if kind == FieldKind::Date {
            "30".into()
        } else {
            String::new()
        },
        value2: None,
        extra: Default::default(),
    }
}

/// Creates (when `existing_id` is `None`) or updates a smart playlist, then selects it.
pub fn save_smart_playlist(
    shell: &mut LibraryShell,
    existing_id: Option<&str>,
    draft: SmartPlaylistDraft,
) -> Change {
    let now = now_iso();
    let id = match existing_id.and_then(|id| shell.smart_playlists.iter_mut().find(|p| p.id == id))
    {
        Some(playlist) => {
            playlist.name = draft.name;
            playlist.match_mode = draft.match_mode;
            playlist.rules = draft.rules;
            playlist.updated_at = now;
            playlist.id.clone()
        }
        None => {
            let playlist = SmartPlaylist {
                id: uuid::Uuid::new_v4().to_string(),
                name: draft.name,
                match_mode: draft.match_mode,
                rules: draft.rules,
                created_at: now.clone(),
                updated_at: now,
                extra: Default::default(),
            };
            let id = playlist.id.clone();
            shell.smart_playlists.push(playlist);
            id
        }
    };
    shell.selected_source = Some(SelectedSource::new(SourceType::SmartPlaylist, Some(id)));
    Change::keys(&[ShellKey::SmartPlaylists, ShellKey::SelectedSource])
}

pub fn delete_smart_playlist(shell: &mut LibraryShell, id: &str) -> Change {
    shell.smart_playlists.retain(|playlist| playlist.id != id);
    let mut keys = vec![ShellKey::SmartPlaylists];
    if shell
        .selected_source
        .as_ref()
        .is_some_and(|source| source.is(SourceType::SmartPlaylist, id))
    {
        shell.selected_source = fallback_source(shell, false);
        keys.push(ShellKey::SelectedSource);
    }
    Change::keys(&keys)
}

#[cfg(test)]
mod draft_tests {
    use super::*;

    #[test]
    fn changing_a_field_resets_its_rule() {
        let mut draft = SmartPlaylistDraft::blank();
        let id = draft.rules[0].id.clone();
        draft.rules[0].value = "house".into();
        draft.set_field(&id, SmartPlaylistField::Modified);
        let rule = &draft.rules[0];
        assert_eq!(rule.id, id);
        assert_eq!(rule.value, "30");
        assert_eq!(
            rule.operator,
            crate::records::SmartPlaylistOperator::InLastDays
        );
        draft.remove_rule(&id);
        assert_eq!(draft.rules.len(), 1);
        assert!(!draft.can_save());
    }
}
