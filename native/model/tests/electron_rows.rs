//! Reads library rows shaped exactly like the Electron app writes them and checks that saving
//! them back changes nothing.

use playhead_core::library::{LibraryDb, LibraryPatch, TrackQuery};
use playhead_model::shell::ShellKey;
use playhead_model::store::Store;
use serde_json::Value;

const FIXTURE: &str = include_str!("fixtures/electron-library.json");

const ALL_KEYS: [ShellKey; 9] = [
    ShellKey::Folders,
    ShellKey::Playlists,
    ShellKey::Tags,
    ShellKey::FavoriteTrackIds,
    ShellKey::TrackMarkers,
    ShellKey::SmartPlaylists,
    ShellKey::TrackKeys,
    ShellKey::SelectedSource,
    ShellKey::Settings,
];

fn seed(path: &std::path::Path) -> Value {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let mut db = LibraryDb::open(path).unwrap();
    let state = fixture["state"].as_object().unwrap();
    let tracks = fixture["tracks"].as_array().unwrap();
    db.apply(&LibraryPatch {
        replace_tracks: true,
        upserts: tracks
            .iter()
            .map(|t| (t["id"].as_str().unwrap().to_string(), t.to_string()))
            .collect(),
        deletes: Vec::new(),
        state: state
            .iter()
            .map(|(k, v)| (k.clone(), v.to_string()))
            .collect(),
    })
    .unwrap();
    fixture
}

/// Electron reads a stored `null` collection as empty, so treat them alike.
fn normalize(key: &str, value: &Value) -> Value {
    match (key, value) {
        ("smartPlaylists", Value::Null) => Value::Array(Vec::new()),
        ("trackKeys", Value::Null) => Value::Object(Default::default()),
        _ => value.clone(),
    }
}

#[test]
fn shell_round_trips_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite");
    let fixture = seed(&path);
    let mut store = Store::open(&path).unwrap();
    let shell = store.load_shell().unwrap();
    assert_eq!(shell.settings.appearance.app_transparency, 80.0);
    assert_eq!(shell.playlists[0].name, "Warmup");
    assert_eq!(shell.markers("track-a")[0].label, "Drop");
    store.save(&shell, &ALL_KEYS).unwrap();
    drop(store);

    let saved: Value =
        serde_json::from_str(&LibraryDb::open(&path).unwrap().load_shell_json().unwrap()).unwrap();
    for (key, original) in fixture["state"].as_object().unwrap() {
        assert_eq!(
            saved[key],
            normalize(key, original),
            "state key {key} changed"
        );
    }
}

#[test]
fn tracks_parse_and_serialize_identically() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite");
    let fixture = seed(&path);
    let store = Store::open(&path).unwrap();
    let page = store
        .query_tracks(&TrackQuery {
            source_type: "folder".into(),
            source_id: Some("folder-1".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(page.total, 2);
    for track in &page.tracks {
        let original = fixture["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == track.id.as_str())
            .unwrap();
        assert_eq!(
            &serde_json::to_value(track).unwrap(),
            original,
            "track {} changed",
            track.id
        );
    }
    assert_eq!(
        page.tracks
            .iter()
            .find(|t| t.id == "track-b")
            .unwrap()
            .display_artist(),
        "Various"
    );
}

/// Set `PLAYHEAD_TEST_DATA_DIR` to a copy of a real data folder to check every stored row.
#[test]
fn real_library_round_trips_when_available() {
    let Some(dir) = std::env::var_os("PLAYHEAD_TEST_DATA_DIR") else {
        return;
    };
    let source = std::path::Path::new(&dir).join("library.sqlite");
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("library.sqlite");
    LibraryDb::open(&source).unwrap().backup_to(&path).unwrap();
    let db = LibraryDb::open(&path).unwrap();
    let original: Value = serde_json::from_str(&db.load_json().unwrap()).unwrap();
    drop(db);
    let mut store = Store::open(&path).unwrap();
    let shell = store.load_shell().unwrap();
    store.save(&shell, &ALL_KEYS).unwrap();
    let ids: Vec<String> = original["tracks"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    for track in store.tracks_by_ids(&ids).unwrap() {
        assert_eq!(
            serde_json::to_value(&track).unwrap(),
            original["tracks"][&track.id],
            "track {}",
            track.id
        );
    }
    drop(store);
    let saved: Value =
        serde_json::from_str(&LibraryDb::open(&path).unwrap().load_shell_json().unwrap()).unwrap();
    for key in ALL_KEYS {
        let key = key.as_str();
        // Positions are a map; key order is not meaningful.
        assert_eq!(
            saved[key],
            normalize(key, &original[key]),
            "state key {key} changed"
        );
    }
}

/// Rescans each stored folder from scratch and compares with what the Electron scanner stored.
#[test]
fn rescans_match_electron_tracks_when_available() {
    let Some(dir) = std::env::var_os("PLAYHEAD_TEST_DATA_DIR") else {
        return;
    };
    let source = std::path::Path::new(&dir).join("library.sqlite");
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("library.sqlite");
    LibraryDb::open(&source).unwrap().backup_to(&path).unwrap();
    let store = Store::open(&path).unwrap();
    let shell = store.load_shell().unwrap();
    let extensions = shell.settings.library.enabled_audio_extensions.clone();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut compared = 0;
    for folder in shell.folders.iter().take(2) {
        let stored = store.tracks_by_ids(&folder.track_ids).unwrap();
        let scanned = playhead_model::scan::scan_folder(
            &folder.path,
            &playhead_model::scan::ScanOptions::formats(&extensions),
            &Default::default(),
            temp.path(),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(scanned.folder.id, folder.id);
        for track in &scanned.tracks {
            let Some(old) = stored.iter().find(|t| t.id == track.id) else {
                continue;
            };
            let mut a = serde_json::to_value(track).unwrap();
            let mut b = serde_json::to_value(old).unwrap();
            for value in [&mut a, &mut b] {
                let object = value.as_object_mut().unwrap();
                object.remove("artwork");
                object.remove("fileChangedAt");
                // Node rounds sub-millisecond mtimes differently; only whole milliseconds matter.
                let mtime = object["fileModifiedAt"].as_f64().unwrap_or(0.0).trunc();
                object.insert("fileModifiedAt".into(), Value::from(mtime));
                // The last digit of a computed float can differ between readers.
                for key in ["duration", "bitRate"] {
                    if let Some(number) = object.get(key).and_then(Value::as_f64) {
                        object.insert(key.into(), Value::from((number * 1e3).round() / 1e3));
                    }
                }
                if object.get("bpmSource") == Some(&Value::from("analysis")) {
                    object.remove("bpm");
                    object.remove("bpmSource");
                }
            }
            assert_eq!(a, b, "{}", track.path);
            compared += 1;
        }
    }
    assert!(compared > 0);
}

#[test]
fn search_finds_tracks_and_ranks_title_matches_first() {
    use playhead_model::search::{self, SearchMode, SearchResult};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite");
    seed(&path);
    let store = Store::open(&path).unwrap();
    let shell = store.load_shell().unwrap();
    let titles = |results: Vec<SearchResult>| -> Vec<String> {
        results
            .into_iter()
            .filter_map(|result| match result {
                SearchResult::Track(track) => Some(track.title),
                _ => None,
            })
            .collect()
    };
    let all = search::run(&store, &shell, SearchMode::All, "").unwrap();
    assert_eq!(titles(all), vec!["Track A", "Track B"]);
    let found = search::run(&store, &shell, SearchMode::All, "track b").unwrap();
    assert_eq!(titles(found).first().map(String::as_str), Some("Track B"));
    assert!(search::run(&store, &shell, SearchMode::All, "zzz")
        .unwrap()
        .is_empty());
}

#[test]
fn shuffle_keys_from_columns_match_the_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite");
    let fixture = seed(&path);
    let store = Store::open(&path).unwrap();
    let mut ids: Vec<String> = fixture["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect();
    let tracks = store.tracks_by_ids(&ids).unwrap();
    let expected = playhead_model::queue::shuffle_keys(&tracks);
    ids.push("missing".into());
    let keys = store.shuffle_keys(&ids).unwrap();
    assert!(!keys.is_empty());
    assert_eq!(keys, expected);
}
