use super::{Change, Toast};
use crate::format;
use crate::records::{MarkerColor, TrackMarker};
use crate::shell::{LibraryShell, ShellKey};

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
        let label = format!("Marker {}", markers.len() + 1);
        markers.push(TrackMarker {
            id: uuid::Uuid::new_v4().to_string(),
            time,
            label,
            color: None,
            extra: Default::default(),
        });
    });
    Change::keys(&[ShellKey::TrackMarkers]).with_toast(Toast::message(format!(
        "Marker added at {}",
        format::duration(time)
    )))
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
