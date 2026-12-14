//! Wrapped rows per line, with prefix sums in a Fenwick tree so that the y of a line and
//! the line at a y both cost O(log n). A line's rows are an estimate until it is measured.
use std::ops::Range;

pub(crate) struct Rows {
    rows: Vec<u32>,
    measured: Vec<bool>,
    /// Fenwick tree over rows, 1-based.
    tree: Vec<u32>,
}

fn low_bit(i: usize) -> usize {
    i.isolate_lowest_one()
}

impl Rows {
    /// Lines with estimated rows.
    pub(crate) fn new(rows: Vec<u32>) -> Self {
        let mut this = Self {
            measured: vec![false; rows.len()],
            rows,
            tree: vec![],
        };
        this.rebuild();
        this
    }

    fn rebuild(&mut self) {
        let n = self.rows.len();
        self.tree = vec![0; n + 1];
        for i in 1..=n {
            self.tree[i] += self.rows[i - 1];
            let parent = i + low_bit(i);
            if parent <= n {
                self.tree[parent] += self.tree[i];
            }
        }
    }

    /// Record a line's rows as laid out. While they were an estimate, returns how far the
    /// measurement moved them; None once the line was measured before.
    pub(crate) fn measure(&mut self, line: usize, rows: u32) -> Option<i64> {
        let old = self.rows[line];
        if rows != old {
            self.set(line, rows);
        }
        let estimated = !std::mem::replace(&mut self.measured[line], true);
        estimated.then(|| i64::from(rows) - i64::from(old))
    }

    fn set(&mut self, line: usize, rows: u32) {
        let old = std::mem::replace(&mut self.rows[line], rows);
        let mut i = line + 1;
        while i < self.tree.len() {
            self.tree[i] = self.tree[i] + rows - old;
            i += low_bit(i);
        }
    }

    /// Rows above a line.
    pub(crate) fn before(&self, line: usize) -> u32 {
        let (mut i, mut sum) = (line, 0);
        while i > 0 {
            sum += self.tree[i];
            i -= low_bit(i);
        }
        sum
    }

    pub(crate) fn total(&self) -> u32 {
        self.before(self.rows.len())
    }

    /// The line holding a row; past the end, the last line.
    pub(crate) fn line_at(&self, row: u32) -> usize {
        let n = self.rows.len();
        let (mut line, mut rest) = (0, row);
        let mut step = n.next_power_of_two();
        while step > 0 {
            let next = line + step;
            if next <= n && self.tree[next] <= rest {
                line = next;
                rest -= self.tree[next];
            }
            step >>= 1;
        }
        line.min(n - 1)
    }

    /// Replace lines with estimated rows; same-length replacements update in place.
    pub(crate) fn splice(&mut self, lines: Range<usize>, rows: Vec<u32>) {
        self.measured
            .splice(lines.clone(), std::iter::repeat_n(false, rows.len()));
        if lines.len() == rows.len() {
            for (line, r) in lines.zip(rows) {
                self.set(line, r);
            }
        } else {
            self.rows.splice(lines, rows);
            self.rebuild();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::{prelude::*, sample::Index};

    #[derive(Clone, Debug)]
    enum Op {
        Measure(Index, u32),
        Splice(Index, Index, Vec<u32>),
    }

    fn op() -> impl Strategy<Value = Op> {
        let rows = || 1..6u32;
        prop_oneof![
            (any::<Index>(), rows()).prop_map(|(line, r)| Op::Measure(line, r)),
            (
                any::<Index>(),
                any::<Index>(),
                prop::collection::vec(rows(), 0..4)
            )
                .prop_map(|(a, b, r)| Op::Splice(a, b, r)),
        ]
    }

    proptest! {
        /// The tree is patched in place: a wrong sum puts a line at the wrong y, or the
        /// wrong line under a row.
        #[test]
        fn lookups_agree_with_plain_sums_through_edits(
            start in prop::collection::vec(1..6u32, 1..12),
            ops in prop::collection::vec(op(), 0..12),
        ) {
            let mut rows = Rows::new(start.clone());
            let mut measured = vec![false; start.len()];
            let mut plain = start;
            for op in ops {
                match op {
                    Op::Measure(line, r) => {
                        let line = line.index(plain.len());
                        let moved = (!measured[line]).then(|| i64::from(r) - i64::from(plain[line]));
                        prop_assert_eq!(rows.measure(line, r), moved);
                        (plain[line], measured[line]) = (r, true);
                    }
                    Op::Splice(a, b, new) => {
                        let (a, b) = (a.index(plain.len() + 1), b.index(plain.len() + 1));
                        let lines = a.min(b)..a.max(b);
                        // The text always has a line.
                        if lines.len() == plain.len() && new.is_empty() {
                            continue;
                        }
                        measured.splice(lines.clone(), std::iter::repeat_n(false, new.len()));
                        plain.splice(lines.clone(), new.clone());
                        rows.splice(lines, new);
                    }
                }
                for line in 0..=plain.len() {
                    prop_assert_eq!(rows.before(line), plain[..line].iter().sum::<u32>());
                }
                let mut row = 0;
                for (line, &r) in plain.iter().enumerate() {
                    for _ in 0..r {
                        prop_assert_eq!(rows.line_at(row), line, "row {}", row);
                        row += 1;
                    }
                }
                prop_assert_eq!(rows.total(), row);
                prop_assert_eq!(rows.line_at(row + 10), plain.len() - 1);
            }
        }
    }
}
