//! `use-proximity-hover.ts`: which item a pointer is "on" in a menu or list. The item under
//! the pointer wins; between items (gaps, separators, padding) the one whose centre is nearest
//! does, so the highlight never drops out while the pointer is inside the menu.

/// `spans` are `(start, size)` along the axis; `None` entries are skipped.
pub fn nearest(spans: &[Option<(f32, f32)>], position: f32) -> Option<usize> {
    let mut closest: Option<(usize, f32)> = None;
    let mut containing = None;
    for (index, span) in spans.iter().enumerate() {
        let Some((start, size)) = *span else { continue };
        if position >= start && position <= start + size {
            containing = Some(index);
        }
        let distance = (position - (start + size / 2.0)).abs();
        if closest.is_none_or(|(_, best)| distance < best) {
            closest = Some((index, distance));
        }
    }
    containing.or(closest.map(|(index, _)| index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_item_under_the_pointer_then_the_nearest() {
        let spans = [Some((0.0, 10.0)), None, Some((20.0, 10.0))];
        assert_eq!(nearest(&spans, 5.0), Some(0));
        assert_eq!(nearest(&spans, 16.0), Some(2));
        assert_eq!(nearest(&spans, 14.0), Some(0));
        assert_eq!(nearest(&spans, 99.0), Some(2));
        assert_eq!(nearest(&[None], 1.0), None);
    }
}
