//! Running a search against the store: a page of tracks from the library (or the open source),
//! plus artists and albums in library mode, ranked together like Electron's paged mode.

use playhead_core::library::{AlbumSummary, ArtistSummary, TrackQuery};

use super::{best_field_score, normalize, rank, SearchMode, COLLECTION_LIMIT, RESULT_LIMIT};
use crate::error::Result;
use crate::records::LibraryTrack;
use crate::settings::LibraryMode;
use crate::shell::LibraryShell;
use crate::source;
use crate::store::Store;

#[derive(Clone, Debug)]
pub enum SearchResult {
    Track(Box<LibraryTrack>),
    Artist(ArtistSummary),
    Album(AlbumSummary),
}

fn track_query(shell: &LibraryShell, mode: SearchMode, search: Option<String>) -> TrackQuery {
    let scoped = (mode == SearchMode::Scope)
        .then(|| {
            let selected = shell.selected_source.as_ref()?;
            source::track_query(
                selected,
                shell.settings.session.track_list.sort.as_ref(),
                shell.settings.library.show_subfolders,
            )
        })
        .flatten();
    let base = scoped.unwrap_or_else(|| TrackQuery {
        source_type: "library-tracks".into(),
        sort_column: Some("title".into()),
        sort_direction: Some("asc".into()),
        ..Default::default()
    });
    TrackQuery {
        search,
        offset: Some(0),
        limit: Some(RESULT_LIMIT as u64),
        ..base
    }
}

/// Everything a search needs from the library shell, so it can run on another thread with its
/// own connection while the shell stays on the main thread.
#[derive(Clone, Debug)]
pub struct SearchRequest {
    text: String,
    tracks: TrackQuery,
    collections: bool,
}

impl SearchRequest {
    pub fn new(shell: &LibraryShell, mode: SearchMode, text: &str) -> Self {
        let trimmed = text.trim();
        let search = (!trimmed.is_empty()).then(|| trimmed.to_string());
        Self {
            text: trimmed.to_string(),
            tracks: track_query(shell, mode, search),
            collections: !trimmed.is_empty()
                && shell.settings.library.mode == LibraryMode::Library
                && mode == SearchMode::All,
        }
    }
}

pub fn run(
    store: &Store,
    shell: &LibraryShell,
    mode: SearchMode,
    text: &str,
) -> Result<Vec<SearchResult>> {
    execute(store, &SearchRequest::new(shell, mode, text))
}

pub fn execute(store: &Store, request: &SearchRequest) -> Result<Vec<SearchResult>> {
    let trimmed = request.text.as_str();
    let tracks = store.query_tracks(&request.tracks)?.tracks;
    if !request.collections {
        return Ok(tracks
            .into_iter()
            .map(|track| SearchResult::Track(Box::new(track)))
            .collect());
    }
    let query = normalize(trimmed);
    let mut scored = Vec::new();
    for track in tracks {
        let fields = [
            (normalize(&track.title), 0.0),
            (normalize(&track.artist), 3.0),
            (normalize(track.album.as_deref().unwrap_or_default()), 4.0),
            (normalize(&track.file_name), 5.0),
        ];
        let score = best_field_score(&borrowed(&fields), &query);
        let label = track.title.clone();
        scored.push((SearchResult::Track(Box::new(track)), label, score));
    }
    for artist in store.artists(Some(trimmed), 0, COLLECTION_LIMIT)?.items {
        let score = best_field_score(&[(&normalize(&artist.name), 0.0)], &query);
        let label = artist.name.clone();
        scored.push((SearchResult::Artist(artist), label, score));
    }
    for album in store.albums(Some(trimmed), 0, COLLECTION_LIMIT)?.items {
        let fields = [
            (normalize(&album.title), 0.0),
            (normalize(&album.artist), 2.0),
        ];
        let score = best_field_score(&borrowed(&fields), &query);
        let label = album.title.clone();
        scored.push((SearchResult::Album(album), label, score));
    }
    Ok(rank(scored, RESULT_LIMIT))
}

fn borrowed(fields: &[(String, f64)]) -> Vec<(&str, f64)> {
    fields
        .iter()
        .map(|(value, weight)| (value.as_str(), *weight))
        .collect()
}
