//! Track list columns, ported from `track-list.ts` and `track-columns.ts`.

use crate::format;
use crate::records::LibraryTrack;
use crate::settings::{BpmRange, KeyNotation, TrackListSettings};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrackColumn {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Genre,
    Disc,
    Year,
    Composer,
    Bpm,
    Key,
    Duration,
    DateCreated,
}

impl TrackColumn {
    pub const ALL: [Self; 12] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::AlbumArtist,
        Self::Genre,
        Self::Disc,
        Self::Year,
        Self::Composer,
        Self::Bpm,
        Self::Key,
        Self::Duration,
        Self::DateCreated,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::AlbumArtist => "albumArtist",
            Self::Genre => "genre",
            Self::Disc => "disc",
            Self::Year => "year",
            Self::Composer => "composer",
            Self::Bpm => "bpm",
            Self::Key => "key",
            Self::Duration => "duration",
            Self::DateCreated => "fileCreatedAt",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|column| column.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::AlbumArtist => "Album artist",
            Self::Genre => "Genre",
            Self::Disc => "Disc",
            Self::Year => "Year",
            Self::Composer => "Composer",
            Self::Bpm => "BPM",
            Self::Key => "Key",
            Self::Duration => "Time",
            Self::DateCreated => "Date created",
        }
    }

    pub fn default_width(self) -> f32 {
        match self {
            Self::Title => 180.0,
            Self::Artist | Self::Album | Self::AlbumArtist | Self::Composer => 160.0,
            Self::Genre | Self::Key => 90.0,
            Self::Disc | Self::Year | Self::Bpm => 80.0,
            Self::Duration => 60.0,
            Self::DateCreated => 130.0,
        }
    }

    pub fn min_width(self) -> f32 {
        if self == Self::Title {
            180.0
        } else {
            60.0
        }
    }

    /// Cell text with keys and tempos as Settings › DJ asks.
    pub fn format_as(
        self,
        track: &LibraryTrack,
        musical_key: Option<&str>,
        notation: KeyNotation,
        bpm_range: BpmRange,
    ) -> String {
        match self {
            Self::Key => match musical_key.or(track.musical_key.as_deref()) {
                Some(raw) if !raw.trim().is_empty() => notation.format(raw),
                _ => "—".into(),
            },
            Self::Bpm => match track.bpm.filter(|bpm| *bpm > 0.0) {
                Some(bpm) if bpm_range != BpmRange::AsDetected => {
                    format_number((bpm_range.fold(bpm) * 10.0).round() / 10.0)
                }
                _ => self.format(track, musical_key),
            },
            _ => self.format(track, musical_key),
        }
    }

    /// Cell text; missing values show an em dash.
    pub fn format(self, track: &LibraryTrack, musical_key: Option<&str>) -> String {
        let text = |value: Option<&str>| value.filter(|v| !v.is_empty()).map(str::to_string);
        let number = |value: Option<f64>| value.filter(|v| v.is_finite()).map(format_number);
        let value = match self {
            Self::Title => text(Some(&track.title)),
            Self::Artist => text(Some(&track.artist)),
            Self::Album => text(track.album.as_deref()),
            Self::AlbumArtist => text(track.album_artist.as_deref()),
            Self::Genre => text(track.genre.as_deref()),
            Self::Composer => text(track.composer.as_deref()),
            Self::Disc => text(track.disc.as_deref()).or_else(|| number(track.disk_number)),
            Self::Year => number(track.year),
            Self::Bpm => number(track.bpm),
            Self::Key => text(musical_key.or(track.musical_key.as_deref())),
            Self::Duration => Some(format::duration(track.duration)),
            Self::DateCreated => track.file_created_at.and_then(format::file_created),
        };
        value.unwrap_or_else(|| "—".into())
    }
}

/// JavaScript's `String(number)` for the values the list shows.
fn format_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

pub fn clamp_width(column: TrackColumn, width: f32) -> f32 {
    width.clamp(column.min_width(), 1200.0).round()
}

/// Sets a column's width from a resize drag (clamped like `clampTrackColumnWidth`), or with
/// `None` goes back to the default ("Double-click to reset"). When another column is resized
/// first, the title keeps the width it had (`title_width`) so it stops filling the free space,
/// as `resizedWidths` in `TrackListHeader.tsx` does.
pub fn set_column_width(
    settings: &mut TrackListSettings,
    column: TrackColumn,
    width: Option<f32>,
    title_width: Option<f32>,
) {
    let Some(width) = width else {
        settings.widths.remove(column.id());
        return;
    };
    if column != TrackColumn::Title && !settings.widths.contains_key(TrackColumn::Title.id()) {
        if let Some(title) = title_width {
            let title = clamp_width(TrackColumn::Title, title);
            settings
                .widths
                .insert(TrackColumn::Title.id().to_string(), f64::from(title));
        }
    }
    settings.widths.insert(
        column.id().to_string(),
        f64::from(clamp_width(column, width)),
    );
}

/// Visible columns in display order; the title is always shown.
pub fn visible_columns(settings: &TrackListSettings) -> Vec<TrackColumn> {
    TrackColumn::ALL
        .into_iter()
        .filter(|column| {
            *column == TrackColumn::Title || settings.columns.iter().any(|id| id == column.id())
        })
        .collect()
}

/// Width of a column, or `None` for a title that fills the free space.
pub fn column_width(settings: &TrackListSettings, column: TrackColumn) -> Option<f32> {
    match settings.widths.get(column.id()) {
        Some(width) => Some(clamp_width(column, *width as f32)),
        None if column == TrackColumn::Title => None,
        None => Some(column.default_width()),
    }
}

/// Turns a column on or off. Sorting by a hidden column is cleared.
pub fn toggle_column(settings: &mut TrackListSettings, column: TrackColumn) {
    if column == TrackColumn::Title {
        return;
    }
    let id = column.id();
    if settings.columns.iter().any(|c| c == id) {
        settings.columns.retain(|c| c != id);
        if settings.sort.as_ref().is_some_and(|sort| sort.column == id) {
            settings.sort = None;
        }
    } else {
        settings.columns.push(id.to_string());
    }
    let order: Vec<String> = visible_columns(settings)
        .iter()
        .map(|c| c.id().to_string())
        .collect();
    settings.columns = order;
}

/// Header click (`TrackListHeader.tsx`): ascending, or descending when already ascending. The `#`
/// header clears the sort back to the source's own order.
pub fn cycle_sort(settings: &mut TrackListSettings, column: TrackColumn) {
    use crate::settings::{SortDirection, TrackListSort};
    let id = column.id().to_string();
    let ascending = settings
        .sort
        .as_ref()
        .is_some_and(|sort| sort.column == id && sort.direction == SortDirection::Asc);
    let direction = if ascending {
        SortDirection::Desc
    } else {
        SortDirection::Asc
    };
    settings.sort = Some(TrackListSort {
        column: id,
        direction,
    });
}

/// "Reset columns": the default columns at their default widths, keeping a still-visible sort.
pub fn reset_columns(settings: &mut TrackListSettings) {
    let defaults = TrackListSettings::default();
    settings.columns = defaults.columns;
    settings.show_like_button = defaults.show_like_button;
    settings.show_menu_button = defaults.show_menu_button;
    settings.widths.clear();
    let visible = visible_columns(settings);
    if settings
        .sort
        .as_ref()
        .is_some_and(|sort| !visible.iter().any(|column| column.id() == sort.column))
    {
        settings.sort = None;
    }
}

/// The direction a column is sorted in, if it is the sort column.
pub fn sort_direction(
    settings: &TrackListSettings,
    column: TrackColumn,
) -> Option<crate::settings::SortDirection> {
    settings
        .sort
        .as_ref()
        .filter(|sort| sort.column == column.id())
        .map(|sort| sort.direction)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_buttons_default_on_and_persist_independently_until_reset() {
        let mut settings: TrackListSettings =
            serde_json::from_str(r#"{"columns":["title","artist"]}"#).unwrap();
        assert!(settings.show_like_button && settings.show_menu_button);
        cycle_sort(&mut settings, TrackColumn::Title);
        for (like, menu) in [(true, false), (false, true), (false, false)] {
            settings.show_like_button = like;
            settings.show_menu_button = menu;
            let saved = serde_json::to_string(&settings).unwrap();
            settings = serde_json::from_str(&saved).unwrap();
            assert_eq!(
                (settings.show_like_button, settings.show_menu_button),
                (like, menu)
            );
        }
        reset_columns(&mut settings);
        assert!(settings.show_like_button && settings.show_menu_button);
        assert_eq!(
            sort_direction(&settings, TrackColumn::Title),
            Some(crate::settings::SortDirection::Asc)
        );
    }

    #[test]
    fn columns_keep_canonical_order_and_title() {
        let mut settings = TrackListSettings::default();
        toggle_column(&mut settings, TrackColumn::Bpm);
        toggle_column(&mut settings, TrackColumn::Artist);
        assert_eq!(settings.columns, ["title", "artist", "bpm", "duration"]);
        cycle_sort(&mut settings, TrackColumn::Bpm);
        toggle_column(&mut settings, TrackColumn::Bpm);
        assert!(settings.sort.is_none());
        assert_eq!(column_width(&settings, TrackColumn::Title), None);
        assert_eq!(column_width(&settings, TrackColumn::Duration), Some(60.0));
    }

    #[test]
    fn resizing_fixes_the_title_and_double_click_resets() {
        let mut settings = TrackListSettings::default();
        set_column_width(
            &mut settings,
            TrackColumn::Duration,
            Some(90.4),
            Some(412.0),
        );
        assert_eq!(column_width(&settings, TrackColumn::Duration), Some(90.0));
        assert_eq!(column_width(&settings, TrackColumn::Title), Some(412.0));
        set_column_width(
            &mut settings,
            TrackColumn::Duration,
            Some(5000.0),
            Some(100.0),
        );
        assert_eq!(column_width(&settings, TrackColumn::Duration), Some(1200.0));
        assert_eq!(column_width(&settings, TrackColumn::Title), Some(412.0));
        set_column_width(&mut settings, TrackColumn::Title, None, None);
        assert_eq!(column_width(&settings, TrackColumn::Title), None);
    }

    #[test]
    fn file_created_column() {
        use chrono::TimeZone;

        let column = TrackColumn::from_id("fileCreatedAt").unwrap();
        assert_eq!(column.label(), "Date created");
        let mut settings = TrackListSettings::default();
        assert!(!visible_columns(&settings).contains(&column));
        toggle_column(&mut settings, column);
        let saved = serde_json::to_string(&settings).unwrap();
        let restored = serde_json::from_str(&saved).unwrap();
        assert!(visible_columns(&restored).contains(&column));

        let mut track = LibraryTrack::default();
        assert_eq!(column.format(&track, None), "—");
        let local = chrono::Local.with_ymd_and_hms(2026, 12, 9, 0, 1, 0).unwrap();
        track.file_created_at = Some(local.timestamp_millis());
        assert_eq!(column.format(&track, None), "9 Dec 2026");
    }

    #[test]
    fn formats_cells_like_electron() {
        let track = LibraryTrack {
            duration: 187.9,
            year: Some(1999.0),
            ..Default::default()
        };
        assert_eq!(TrackColumn::Duration.format(&track, None), "3:07");
        assert_eq!(TrackColumn::Year.format(&track, None), "1999");
        assert_eq!(TrackColumn::Genre.format(&track, None), "—");
    }
}
