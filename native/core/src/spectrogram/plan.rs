//! Where the FFT windows fall: a few spread across each column, in file order.

/// More windows than this per column add time without changing the picture.
const MAX_PER_COLUMN: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// First frame of the window.
    pub start: u64,
    pub column: usize,
}

/// Windows of `size` frames for a file of `total` frames drawn in `columns` columns, sorted by
/// start. Each fits inside the file.
pub fn windows(total: u64, columns: usize, size: usize) -> Vec<Window> {
    let size = size as u64;
    let last_start = total.saturating_sub(size);
    let mut plan = Vec::new();
    for column in 0..columns {
        let from = total * column as u64 / columns as u64;
        let to = total * (column as u64 + 1) / columns as u64;
        let span = to - from;
        let count = (span / size).clamp(1, MAX_PER_COLUMN);
        for index in 0..count {
            plan.push(Window {
                start: (from + span * index / count).min(last_start),
                column,
            });
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_column_gets_a_window_inside_the_file() {
        let plan = windows(10_000, 50, 2048);
        assert!((0..50).all(|column| plan.iter().any(|w| w.column == column)));
        assert!(plan.iter().all(|w| w.start + 2048 <= 10_000));
        assert!(plan.windows(2).all(|pair| pair[0].start <= pair[1].start));
    }

    #[test]
    fn long_columns_are_capped() {
        let plan = windows(44_100 * 3_600, 1_000, 2048);
        assert_eq!(plan.len(), 8_000);
    }
}
