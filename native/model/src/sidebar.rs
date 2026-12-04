//! Sidebar group order (`Sidebar.tsx`): the saved order cleaned up, and moving a dragged group.

use crate::settings::SidebarGroupId;

/// Electron's `normalizeSidebarGroupOrder`: known ids once each, missing ones appended.
pub fn group_order(saved: &[SidebarGroupId]) -> Vec<SidebarGroupId> {
    let mut order: Vec<SidebarGroupId> = Vec::new();
    for id in saved.iter().chain(SidebarGroupId::DEFAULT_ORDER.iter()) {
        if !order.contains(id) {
            order.push(*id);
        }
    }
    order
}

/// Moves `dragged` next to `target` while dragging over it: before it when the pointer is in its
/// upper half, after it in the lower half, so a group can reach either end and does not flip
/// back when the groups have different heights. Electron's `moveSidebarGroup` always inserts
/// before the target.
pub fn move_group(
    order: &[SidebarGroupId],
    dragged: SidebarGroupId,
    target: SidebarGroupId,
    after: bool,
) -> Vec<SidebarGroupId> {
    if dragged == target || !order.contains(&dragged) {
        return order.to_vec();
    }
    let mut next: Vec<SidebarGroupId> = order.iter().copied().filter(|id| *id != dragged).collect();
    let Some(index) = next.iter().position(|id| *id == target) else {
        return order.to_vec();
    };
    next.insert(index + usize::from(after), dragged);
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use SidebarGroupId::{Library, Playlists, Soundcloud, Tags};

    #[test]
    fn order_keeps_saved_ids_once_and_appends_missing() {
        assert_eq!(
            group_order(&[Tags, Tags, Library]),
            vec![Tags, Library, Playlists, Soundcloud]
        );
    }

    #[test]
    fn moves_before_or_after_the_target() {
        let order = [Library, Playlists, Tags];
        assert_eq!(
            move_group(&order, Library, Tags, true),
            vec![Playlists, Tags, Library]
        );
        assert_eq!(
            move_group(&order, Library, Tags, false),
            vec![Playlists, Library, Tags]
        );
        assert_eq!(
            move_group(&order, Tags, Library, false),
            vec![Tags, Library, Playlists]
        );
        assert_eq!(
            move_group(&order, Playlists, Playlists, true),
            order.to_vec()
        );
        assert_eq!(move_group(&order, Soundcloud, Tags, true), order.to_vec());
    }
}
