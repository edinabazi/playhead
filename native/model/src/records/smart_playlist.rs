use serde::{Deserialize, Serialize};

use super::Extra;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmartPlaylistField {
    Title,
    Artist,
    Album,
    Genre,
    Composer,
    Format,
    Disc,
    Year,
    Bpm,
    Duration,
    Modified,
    Loved,
    Tag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Number,
    Date,
    Boolean,
    Tag,
}

impl SmartPlaylistField {
    pub const ALL: [Self; 13] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::Genre,
        Self::Composer,
        Self::Format,
        Self::Disc,
        Self::Year,
        Self::Bpm,
        Self::Duration,
        Self::Modified,
        Self::Loved,
        Self::Tag,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Genre => "Genre",
            Self::Composer => "Composer",
            Self::Format => "Format",
            Self::Disc => "Disc",
            Self::Year => "Year",
            Self::Bpm => "BPM",
            Self::Duration => "Length (minutes)",
            Self::Modified => "File modified",
            Self::Loved => "Loved",
            Self::Tag => "Tag",
        }
    }

    pub fn kind(self) -> FieldKind {
        match self {
            Self::Title
            | Self::Artist
            | Self::Album
            | Self::Genre
            | Self::Composer
            | Self::Format => FieldKind::Text,
            Self::Disc | Self::Year | Self::Bpm | Self::Duration => FieldKind::Number,
            Self::Modified => FieldKind::Date,
            Self::Loved => FieldKind::Boolean,
            Self::Tag => FieldKind::Tag,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmartPlaylistOperator {
    Contains,
    NotContains,
    ContainsExact,
    NotContainsExact,
    Is,
    IsNot,
    StartsWith,
    GreaterThan,
    LessThan,
    Between,
    InLastDays,
}

impl SmartPlaylistOperator {
    pub fn label(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::NotContains => "doesn't contain",
            Self::ContainsExact => "contains exact",
            Self::NotContainsExact => "doesn't contain exact",
            Self::Is => "is",
            Self::IsNot => "is not",
            Self::StartsWith => "starts with",
            Self::GreaterThan => "is greater than",
            Self::LessThan => "is less than",
            Self::Between => "is between",
            Self::InLastDays => "in the last (days)",
        }
    }
}

impl FieldKind {
    /// Operators offered for this kind, in menu order.
    pub fn operators(self) -> &'static [SmartPlaylistOperator] {
        use SmartPlaylistOperator::*;
        match self {
            Self::Text => &[
                Contains,
                NotContains,
                ContainsExact,
                NotContainsExact,
                Is,
                IsNot,
                StartsWith,
            ],
            Self::Number => &[Is, IsNot, GreaterThan, LessThan, Between],
            Self::Date => &[InLastDays],
            Self::Boolean | Self::Tag => &[Is, IsNot],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartPlaylistRule {
    pub id: String,
    pub field: SmartPlaylistField,
    pub operator: SmartPlaylistOperator,
    #[serde(default)]
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value2: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartPlaylistRuleGroup {
    pub id: String,
    #[serde(rename = "match", default)]
    pub match_mode: MatchMode,
    pub rules: Vec<SmartPlaylistRule>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// One entry in a smart playlist's rule list: either a single rule or a nested `all`/`any` group.
/// Single rules serialize identically to flat 0.4 rules.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SmartPlaylistEntry {
    Rule(SmartPlaylistRule),
    Group(SmartPlaylistRuleGroup),
}

impl SmartPlaylistEntry {
    pub fn id(&self) -> &str {
        match self {
            Self::Rule(rule) => &rule.id,
            Self::Group(group) => &group.id,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MatchMode {
    #[default]
    All,
    Any,
}

impl MatchMode {
    pub fn opposite(self) -> Self {
        match self {
            Self::All => Self::Any,
            Self::Any => Self::All,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartPlaylist {
    pub id: String,
    pub name: String,
    #[serde(rename = "match", default)]
    pub match_mode: MatchMode,
    #[serde(default)]
    pub rules: Vec<SmartPlaylistEntry>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_flat_rules_and_nested_groups() {
        let playlist = SmartPlaylist {
            id: "sp1".into(),
            name: "Club Disc 1".into(),
            match_mode: MatchMode::All,
            rules: vec![
                SmartPlaylistEntry::Rule(SmartPlaylistRule {
                    id: "r1".into(),
                    field: SmartPlaylistField::Disc,
                    operator: SmartPlaylistOperator::Is,
                    value: "1".into(),
                    value2: None,
                    extra: Default::default(),
                }),
                SmartPlaylistEntry::Group(SmartPlaylistRuleGroup {
                    id: "g1".into(),
                    match_mode: MatchMode::Any,
                    rules: vec![SmartPlaylistRule {
                        id: "r2".into(),
                        field: SmartPlaylistField::Genre,
                        operator: SmartPlaylistOperator::ContainsExact,
                        value: "House".into(),
                        value2: None,
                        extra: Default::default(),
                    }],
                    extra: Default::default(),
                }),
            ],
            created_at: String::new(),
            updated_at: String::new(),
            extra: Default::default(),
        };
        let json = serde_json::to_string(&playlist).unwrap();
        let parsed: SmartPlaylist = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, playlist);
    }
}
