use super::collections::fallback_source;
use super::{now_iso, Change};
use crate::records::{
    FieldKind, MatchMode, SelectedSource, SmartPlaylist, SmartPlaylistEntry, SmartPlaylistField,
    SmartPlaylistRule, SmartPlaylistRuleGroup, SourceType,
};
use crate::shell::{LibraryShell, ShellKey};

#[derive(Clone, Debug, PartialEq)]
pub struct SmartPlaylistDraft {
    pub name: String,
    pub match_mode: MatchMode,
    pub rules: Vec<SmartPlaylistEntry>,
}

impl SmartPlaylistDraft {
    /// A new playlist starts with one Genre rule, as in Electron.
    pub fn blank() -> Self {
        Self {
            name: String::new(),
            match_mode: MatchMode::All,
            rules: vec![SmartPlaylistEntry::Rule(new_rule(SmartPlaylistField::Genre))],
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

    /// Every leaf rule across top-level entries and nested groups.
    pub fn leaf_rules(&self) -> Vec<&SmartPlaylistRule> {
        let mut out = Vec::new();
        for entry in &self.rules {
            match entry {
                SmartPlaylistEntry::Rule(rule) => out.push(rule),
                SmartPlaylistEntry::Group(group) => out.extend(group.rules.iter()),
            }
        }
        out
    }

    /// Changing a rule's field resets its operator and value to fit the new field.
    pub fn set_field(&mut self, rule_id: &str, field: SmartPlaylistField) {
        if let Some(rule) = self.rule_mut(rule_id) {
            if rule.field != field {
                let id = rule.id.clone();
                *rule = new_rule(field);
                rule.id = id;
            }
        }
    }

    pub fn rule_mut(&mut self, rule_id: &str) -> Option<&mut SmartPlaylistRule> {
        for entry in &mut self.rules {
            match entry {
                SmartPlaylistEntry::Rule(rule) if rule.id == rule_id => return Some(rule),
                SmartPlaylistEntry::Group(group) => {
                    if let Some(rule) = group.rules.iter_mut().find(|r| r.id == rule_id) {
                        return Some(rule);
                    }
                }
                _ => {}
            }
        }
        None
    }

    pub fn group_mut(&mut self, group_id: &str) -> Option<&mut SmartPlaylistRuleGroup> {
        self.rules.iter_mut().find_map(|entry| match entry {
            SmartPlaylistEntry::Group(group) if group.id == group_id => Some(group),
            _ => None,
        })
    }

    /// Removes a top-level rule/group (keeping at least one top-level entry) or a rule inside a
    /// group (keeping at least one rule per group, or removing the group if other entries exist).
    pub fn remove_rule(&mut self, id: &str) {
        if self.rules.iter().any(|entry| entry.id() == id) {
            if self.rules.len() > 1 {
                self.rules.retain(|entry| entry.id() != id);
            }
            return;
        }
        let mut drop_group = None;
        for entry in &mut self.rules {
            if let SmartPlaylistEntry::Group(group) = entry {
                if group.rules.iter().any(|r| r.id == id) {
                    if group.rules.len() > 1 {
                        group.rules.retain(|r| r.id != id);
                    } else {
                        drop_group = Some(group.id.clone());
                    }
                    break;
                }
            }
        }
        if let Some(group_id) = drop_group {
            if self.rules.len() > 1 {
                self.rules.retain(|entry| entry.id() != group_id);
            }
        }
    }

    pub fn add_rule(&mut self) {
        self.rules
            .push(SmartPlaylistEntry::Rule(new_rule(SmartPlaylistField::Genre)));
    }

    /// Adds a nested rule group defaulting to the opposite match mode (`any` inside `all`, or
    /// `all` inside `any`) so multi-value OR groups inside an AND playlist work immediately.
    pub fn add_group(&mut self) {
        self.rules.push(SmartPlaylistEntry::Group(SmartPlaylistRuleGroup {
            id: uuid::Uuid::new_v4().to_string(),
            match_mode: self.match_mode.opposite(),
            rules: vec![new_rule(SmartPlaylistField::Genre)],
            extra: Default::default(),
        }));
    }

    /// Adds a rule inside `group_id`, inheriting the field and operator of the group's last rule
    /// so adding several values (e.g. multiple genres) takes one click.
    pub fn add_rule_in_group(&mut self, group_id: &str) {
        if let Some(group) = self.group_mut(group_id) {
            let mut next = match group.rules.last() {
                Some(prev) => {
                    let mut rule = new_rule(prev.field);
                    rule.operator = prev.operator;
                    rule
                }
                None => new_rule(SmartPlaylistField::Genre),
            };
            next.value.clear();
            next.value2 = None;
            group.rules.push(next);
        }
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
    use crate::records::SmartPlaylistOperator;

    #[test]
    fn changing_a_field_resets_its_rule() {
        let mut draft = SmartPlaylistDraft::blank();
        let id = draft.rules[0].id().to_string();
        draft.rule_mut(&id).unwrap().value = "house".into();
        draft.set_field(&id, SmartPlaylistField::Modified);
        let rule = draft.rule_mut(&id).unwrap();
        assert_eq!(rule.id, id);
        assert_eq!(rule.value, "30");
        assert_eq!(rule.operator, SmartPlaylistOperator::InLastDays);
        draft.remove_rule(&id);
        assert_eq!(draft.rules.len(), 1);
        assert!(!draft.can_save());
    }

    #[test]
    fn nested_group_defaults_to_opposite_match_and_inherits_field_operator() {
        let mut draft = SmartPlaylistDraft::blank();
        draft.add_group();
        let group_id = draft.rules[1].id().to_string();
        let group = draft.group_mut(&group_id).unwrap();
        assert_eq!(group.match_mode, MatchMode::Any);
        let first_id = group.rules[0].id.clone();
        draft.rule_mut(&first_id).unwrap().operator = SmartPlaylistOperator::ContainsExact;
        draft.rule_mut(&first_id).unwrap().value = "House".into();
        draft.add_rule_in_group(&group_id);
        let group = draft.group_mut(&group_id).unwrap();
        assert_eq!(group.rules.len(), 2);
        assert_eq!(group.rules[1].field, SmartPlaylistField::Genre);
        assert_eq!(group.rules[1].operator, SmartPlaylistOperator::ContainsExact);
        assert!(group.rules[1].value.is_empty());
    }
}
