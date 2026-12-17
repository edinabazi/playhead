use super::{Change, Toast};
use crate::format;
use crate::records::{MarkerColor, TrackMarker};
use crate::shell::{LibraryShell, ShellKey};

/// Number of numbered hot cue slots (`1`..=`8`).
pub const MAX_HOT_CUES: u8 = 8;

fn default_slot_color(slot: u8) -> Option<MarkerColor> {
    MarkerColor::ALL.get(slot.checked_sub(1)? as usize).copied()
}

/// Resolves the effective hot cue slot (`1..=8`) for each marker in `markers`.
/// Explicit `marker.slot` values are honoured first; any remaining unslotted legacy markers claim
/// the lowest free slots in chronological order so older tracks immediately work with keys `1`–`8`.
pub fn marker_slot_map(markers: &[TrackMarker]) -> Vec<Option<u8>> {
    let mut used = [false; (MAX_HOT_CUES as usize) + 1];
    let mut slots = vec![None; markers.len()];
    for (index, marker) in markers.iter().enumerate() {
        if let Some(slot) = marker.slot.filter(|&s| (1..=MAX_HOT_CUES).contains(&s)) {
            if !used[slot as usize] {
                used[slot as usize] = true;
                slots[index] = Some(slot);
            }
        }
    }
    let mut next_free = 1u8;
    for (index, marker) in markers.iter().enumerate() {
        if slots[index].is_some() || marker.slot.is_some() {
            continue;
        }
        while next_free <= MAX_HOT_CUES && used[next_free as usize] {
            next_free += 1;
        }
        if next_free <= MAX_HOT_CUES {
            used[next_free as usize] = true;
            slots[index] = Some(next_free);
            next_free += 1;
        }
    }
    slots
}

/// Returns the marker currently bound to hot cue `slot` (`1..=8`), if any.
pub fn hot_cue_at(markers: &[TrackMarker], slot: u8) -> Option<&TrackMarker> {
    if !(1..=MAX_HOT_CUES).contains(&slot) {
        return None;
    }
    marker_slot_map(markers)
        .into_iter()
        .zip(markers.iter())
        .find_map(|(resolved, marker)| (resolved == Some(slot)).then_some(marker))
}

fn first_free_slot(markers: &[TrackMarker]) -> Option<u8> {
    let assigned = marker_slot_map(markers);
    (1..=MAX_HOT_CUES).find(|&slot| !assigned.contains(&Some(slot)))
}

fn update(shell: &mut LibraryShell, track_id: &str, change: impl FnOnce(&mut Vec<TrackMarker>)) {
    let mut markers = shell.track_markers.remove(track_id).unwrap_or_default();
    change(&mut markers);
    markers.sort_by(|a, b| a.time.total_cmp(&b.time));
    if !markers.is_empty() {
        shell.track_markers.insert(track_id.to_string(), markers);
    }
}

pub fn add_marker(shell: &mut LibraryShell, track_id: &str, time: f64) -> Change {
    update(shell, track_id, |markers| {
        let slot = first_free_slot(markers);
        let label = format!("Marker {}", markers.len() + 1);
        markers.push(TrackMarker {
            id: uuid::Uuid::new_v4().to_string(),
            time,
            label,
            color: slot.and_then(default_slot_color),
            slot,
            extra: Default::default(),
        });
    });
    Change::keys(&[ShellKey::TrackMarkers]).with_toast(Toast::message(format!(
        "Marker added at {}",
        format::duration(time)
    )))
}

/// Places or moves hot cue `slot` (`1..=8`) to `time` seconds.
pub fn set_hot_cue(shell: &mut LibraryShell, track_id: &str, slot: u8, time: f64) -> Change {
    if !(1..=MAX_HOT_CUES).contains(&slot) {
        return Change::default();
    }
    let time = time.max(0.0);
    update(shell, track_id, |markers| {
        let existing_id = hot_cue_at(markers, slot).map(|m| m.id.clone());
        if let Some(id) = existing_id {
            if let Some(marker) = markers.iter_mut().find(|m| m.id == id) {
                marker.time = time;
                marker.slot = Some(slot);
            }
        } else {
            markers.push(TrackMarker {
                id: uuid::Uuid::new_v4().to_string(),
                time,
                label: format!("Cue {slot}"),
                color: default_slot_color(slot),
                slot: Some(slot),
                extra: Default::default(),
            });
        }
    });
    Change::keys(&[ShellKey::TrackMarkers]).with_toast(Toast::message(format!(
        "Hot cue {slot} set at {}",
        format::duration(time)
    )))
}

/// Clears hot cue `slot` (`1..=8`) if one exists on `track_id`.
pub fn clear_hot_cue(shell: &mut LibraryShell, track_id: &str, slot: u8) -> Change {
    if !(1..=MAX_HOT_CUES).contains(&slot) {
        return Change::default();
    }
    let Some(id) = hot_cue_at(shell.markers(track_id), slot).map(|m| m.id.clone()) else {
        return Change::default();
    };
    update(shell, track_id, |markers| {
        markers.retain(|marker| marker.id != id)
    });
    Change::keys(&[ShellKey::TrackMarkers])
        .with_toast(Toast::message(format!("Hot cue {slot} cleared")))
}

/// A hot cue to bring in from elsewhere (a DJ library file).
pub struct IncomingCue<'a> {
    pub slot: u8,
    pub time: f64,
    pub label: Option<&'a str>,
    pub color: Option<MarkerColor>,
}

/// Puts each incoming cue into its slot when that slot is free, never moving a cue the track
/// already has. Returns how many were added.
pub fn import_hot_cues(shell: &mut LibraryShell, track_id: &str, cues: &[IncomingCue]) -> usize {
    let mut added = 0;
    update(shell, track_id, |markers| {
        for cue in cues {
            if !(1..=MAX_HOT_CUES).contains(&cue.slot) || hot_cue_at(markers, cue.slot).is_some() {
                continue;
            }
            markers.push(TrackMarker {
                id: uuid::Uuid::new_v4().to_string(),
                time: cue.time.max(0.0),
                label: cue
                    .label
                    .filter(|label| !label.trim().is_empty())
                    .map_or_else(|| format!("Cue {}", cue.slot), str::to_string),
                color: cue.color.or_else(|| default_slot_color(cue.slot)),
                slot: Some(cue.slot),
                extra: Default::default(),
            });
            added += 1;
        }
    });
    added
}

pub fn update_marker(
    shell: &mut LibraryShell,
    track_id: &str,
    marker_id: &str,
    label: Option<&str>,
    color: Option<MarkerColor>,
    time: Option<f64>,
) -> Change {
    update(shell, track_id, |markers| {
        if let Some(marker) = markers.iter_mut().find(|marker| marker.id == marker_id) {
            if let Some(label) = label {
                marker.label = label.to_string();
            }
            if color.is_some() {
                marker.color = color;
            }
            if let Some(time) = time {
                marker.time = time.max(0.0);
            }
        }
    });
    Change::keys(&[ShellKey::TrackMarkers])
}

pub fn delete_marker(shell: &mut LibraryShell, track_id: &str, marker_id: &str) -> Change {
    update(shell, track_id, |markers| {
        markers.retain(|marker| marker.id != marker_id)
    });
    Change::keys(&[ShellKey::TrackMarkers])
}

/// Remove the track's waveform markers together, including legacy cues without a slot.
pub fn remove_cue_points(shell: &mut LibraryShell, track_id: &str) -> Change {
    if shell.markers(track_id).is_empty() {
        return Change::none();
    }
    shell.track_markers.remove(track_id);
    Change::keys(&[ShellKey::TrackMarkers]).with_toast(Toast::message("Cue points removed."))
}

/// Clear the entire library in one edit, independent of the current source or selection.
pub fn remove_all_cue_points(shell: &mut LibraryShell) -> Change {
    if shell.track_markers.values().all(Vec::is_empty) {
        return Change::none();
    }
    shell.track_markers.clear();
    Change::keys(&[ShellKey::TrackMarkers]).with_toast(Toast::message("All cue points removed."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_the_library_only_removes_cue_points() {
        let mut shell = LibraryShell::default();
        shell.favorite_track_ids.push("a".into());
        shell.track_keys.insert("b".into(), "Cm".into());
        shell.settings.playback.marker_playback.start_marker = "Intro, Verse".into();
        let original = shell.clone();
        set_hot_cue(&mut shell, "a", 1, 10.0);
        add_marker(&mut shell, "b", 12.0);
        shell.track_markers.get_mut("b").unwrap()[0].slot = None;
        let change = remove_all_cue_points(&mut shell);
        assert_eq!(change.keys, [ShellKey::TrackMarkers]);
        assert_eq!(shell, original);
        assert_eq!(remove_all_cue_points(&mut shell), Change::none());
    }

    #[test]
    fn removing_cue_points_only_changes_the_requested_track() {
        let mut shell = LibraryShell::default();
        set_hot_cue(&mut shell, "a", 8, 60.0);
        add_marker(&mut shell, "a", 12.0);
        shell.track_markers.get_mut("a").unwrap()[0].slot = None;
        set_hot_cue(&mut shell, "b", 2, 42.0);
        let other = shell.markers("b").to_vec();

        let change = remove_cue_points(&mut shell, "a");
        assert_eq!(change.keys, [ShellKey::TrackMarkers]);
        assert!(!shell.track_markers.contains_key("a"));
        assert_eq!(shell.markers("b"), other);
        assert_eq!(remove_cue_points(&mut shell, "a"), Change::none());
    }

    #[test]
    fn markers_stay_sorted_and_empty_lists_vanish() {
        let mut shell = LibraryShell::default();
        add_marker(&mut shell, "t", 30.0);
        add_marker(&mut shell, "t", 10.0);
        let markers = shell.markers("t");
        assert_eq!(markers[0].time, 10.0);
        assert_eq!(markers[0].label, "Marker 2");
        let ids: Vec<String> = markers.iter().map(|m| m.id.clone()).collect();
        for id in ids {
            delete_marker(&mut shell, "t", &id);
        }
        assert!(!shell.track_markers.contains_key("t"));
    }

    #[test]
    fn hot_cues_assign_jump_and_clear_by_slot() {
        let mut shell = LibraryShell::default();
        set_hot_cue(&mut shell, "t", 3, 45.0);
        set_hot_cue(&mut shell, "t", 1, 12.0);
        assert_eq!(hot_cue_at(shell.markers("t"), 1).unwrap().time, 12.0);
        assert_eq!(hot_cue_at(shell.markers("t"), 3).unwrap().time, 45.0);
        assert!(hot_cue_at(shell.markers("t"), 2).is_none());

        // `add_marker` fills the lowest free slot (2), leaving 1 and 3 intact.
        add_marker(&mut shell, "t", 25.0);
        assert_eq!(hot_cue_at(shell.markers("t"), 2).unwrap().time, 25.0);

        clear_hot_cue(&mut shell, "t", 3);
        assert!(hot_cue_at(shell.markers("t"), 3).is_none());
        assert_eq!(shell.markers("t").len(), 2);
    }

    #[test]
    fn legacy_unslotted_markers_resolve_to_sequential_hot_cues() {
        let markers = vec![
            TrackMarker {
                id: "a".into(),
                time: 5.0,
                label: "Intro".into(),
                color: None,
                slot: None,
                extra: Default::default(),
            },
            TrackMarker {
                id: "b".into(),
                time: 32.0,
                label: "Drop".into(),
                color: None,
                slot: Some(1),
                extra: Default::default(),
            },
        ];
        // Explicit slot 1 wins for "b"; legacy marker "a" gets the next free slot (2).
        assert_eq!(marker_slot_map(&markers), vec![Some(2), Some(1)]);
        assert_eq!(hot_cue_at(&markers, 1).unwrap().id, "b");
        assert_eq!(hot_cue_at(&markers, 2).unwrap().id, "a");
    }
    #[test]
    fn imported_cues_fill_only_free_slots() {
        let mut shell = LibraryShell::default();
        set_hot_cue(&mut shell, "t", 1, 12.0);
        let incoming = [
            IncomingCue {
                slot: 1,
                time: 99.0,
                label: Some("Theirs"),
                color: None,
            },
            IncomingCue {
                slot: 2,
                time: 30.0,
                label: Some(" "),
                color: Some(MarkerColor::Blue),
            },
            IncomingCue {
                slot: 9,
                time: 40.0,
                label: None,
                color: None,
            },
        ];
        assert_eq!(import_hot_cues(&mut shell, "t", &incoming), 1);
        assert_eq!(hot_cue_at(shell.markers("t"), 1).unwrap().time, 12.0);
        let second = hot_cue_at(shell.markers("t"), 2).unwrap();
        assert_eq!((second.time, second.label.as_str()), (30.0, "Cue 2"));
        assert_eq!(second.color, Some(MarkerColor::Blue));
    }
}
