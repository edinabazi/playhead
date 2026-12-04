//! Small list helpers shared by queue and sidebar reordering.

use std::collections::HashSet;
use std::hash::Hash;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropEdge {
    Before,
    After,
}

/// Moves `moving` (kept in their current order) next to `target`. Returns `items` unchanged when
/// the target is one of the moving items or is missing.
pub fn move_before_or_after<T: Clone + Eq + Hash>(
    items: &[T],
    moving: &[T],
    target: &T,
    edge: DropEdge,
) -> Vec<T> {
    let moving_set: HashSet<&T> = moving.iter().collect();
    if moving_set.contains(target) {
        return items.to_vec();
    }
    let moving_items: Vec<T> = items
        .iter()
        .filter(|item| moving_set.contains(item))
        .cloned()
        .collect();
    if moving_items.is_empty() {
        return items.to_vec();
    }
    let mut remaining: Vec<T> = items
        .iter()
        .filter(|item| !moving_set.contains(item))
        .cloned()
        .collect();
    let Some(target_index) = remaining.iter().position(|item| item == target) else {
        return items.to_vec();
    };
    let insert_at = if edge == DropEdge::After {
        target_index + 1
    } else {
        target_index
    };
    remaining.splice(insert_at..insert_at, moving_items);
    remaining
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_items_after_target() {
        let items = ["a", "b", "c", "d"];
        assert_eq!(
            move_before_or_after(&items, &["a", "c"], &"d", DropEdge::After),
            ["b", "d", "a", "c"]
        );
        assert_eq!(
            move_before_or_after(&items, &["d"], &"a", DropEdge::Before),
            ["d", "a", "b", "c"]
        );
        assert_eq!(
            move_before_or_after(&items, &["a"], &"a", DropEdge::Before),
            items
        );
    }
}
