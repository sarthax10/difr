use std::hash::Hash;
use std::ops::Range;
use std::time::{Duration, Instant};

use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

const MIN_SIMILARITY: f64 = 0.5;
const MAX_COMPARISONS: usize = 1_000_000;
const TIME_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pair {
    Both(usize, usize),
    Old(usize),
    New(usize),
}

/// Shortest edit script, settling for a longer one on huge unrelated inputs.
pub fn edit_script<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<DiffOp> {
    let deadline = Instant::now() + TIME_LIMIT;
    capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(deadline))
}

/// Pairs up items from both sides in order: identical items first, then items
/// that `similarity` (0.0 to 1.0) considers versions of each other.
///
/// `label` names an item, such as a row's first cell. It keeps large edited
/// regions aligned when comparing every pair would be too slow.
pub fn align<T, L>(
    old: &[T],
    new: &[T],
    label: impl Fn(&T) -> L,
    similarity: impl Fn(usize, usize) -> f64,
) -> Vec<Pair>
where
    T: Eq + Hash,
    L: Eq + Hash,
{
    let mut pairs = Vec::with_capacity(old.len().max(new.len()));
    for op in edit_script(old, new) {
        let (o, n) = (op.old_range(), op.new_range());
        if matches!(op, DiffOp::Equal { .. }) {
            pairs.extend(o.zip(n).map(|(i, j)| Pair::Both(i, j)));
        } else if o.len() * n.len() <= MAX_COMPARISONS {
            pair_similar(o, n, &similarity, &mut pairs);
        } else {
            let old_labels: Vec<L> = old[o.clone()].iter().map(&label).collect();
            let new_labels: Vec<L> = new[n.clone()].iter().map(&label).collect();
            for op in edit_script(&old_labels, &new_labels) {
                let sub_o = shift(op.old_range(), o.start);
                let sub_n = shift(op.new_range(), n.start);
                if matches!(op, DiffOp::Equal { .. }) {
                    pairs.extend(sub_o.zip(sub_n).map(|(i, j)| Pair::Both(i, j)));
                } else if sub_o.len() * sub_n.len() <= MAX_COMPARISONS {
                    pair_similar(sub_o, sub_n, &similarity, &mut pairs);
                } else {
                    pair_gap(sub_o, sub_n, &mut pairs);
                }
            }
        }
    }
    pairs
}

fn shift(range: Range<usize>, by: usize) -> Range<usize> {
    range.start + by..range.end + by
}

/// Finds the in-order pairing with the highest total similarity.
fn pair_similar(
    old: Range<usize>,
    new: Range<usize>,
    similarity: &impl Fn(usize, usize) -> f64,
    pairs: &mut Vec<Pair>,
) {
    if old.is_empty() || new.is_empty() {
        return pair_gap(old, new, pairs);
    }

    let width = new.len() + 1;
    let mut similarities = vec![0.0; old.len() * new.len()];
    let mut best = vec![0.0; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let s = similarity(old.start + i, new.start + j);
            similarities[i * new.len() + j] = s;
            let skip = f64::max(best[(i + 1) * width + j], best[i * width + j + 1]);
            best[i * width + j] = if s >= MIN_SIMILARITY {
                skip.max(s + best[(i + 1) * width + j + 1])
            } else {
                skip
            };
        }
    }

    let (mut i, mut j) = (0, 0);
    let (mut gap_i, mut gap_j) = (0, 0);
    while i < old.len() && j < new.len() {
        let s = similarities[i * new.len() + j];
        if s >= MIN_SIMILARITY && best[i * width + j] == s + best[(i + 1) * width + j + 1] {
            pair_gap(
                old.start + gap_i..old.start + i,
                new.start + gap_j..new.start + j,
                pairs,
            );
            pairs.push(Pair::Both(old.start + i, new.start + j));
            (i, j) = (i + 1, j + 1);
            (gap_i, gap_j) = (i, j);
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pair_gap(
        old.start + gap_i..old.end,
        new.start + gap_j..new.end,
        pairs,
    );
}

/// Items left between matches are edits in place if both sides have as many.
fn pair_gap(old: Range<usize>, new: Range<usize>, pairs: &mut Vec<Pair>) {
    if old.len() == new.len() {
        pairs.extend(old.zip(new).map(|(i, j)| Pair::Both(i, j)));
    } else {
        pairs.extend(old.map(Pair::Old));
        pairs.extend(new.map(Pair::New));
    }
}

#[cfg(test)]
mod tests {
    use super::Pair::*;
    use super::*;

    fn align_words(old: &[&str], new: &[&str]) -> Vec<Pair> {
        let first_char = |i: usize, j: usize| {
            if old[i].chars().next() == new[j].chars().next() {
                0.5
            } else {
                0.0
            }
        };
        align(old, new, |s| s.chars().next(), first_char)
    }

    #[test]
    fn insertion_keeps_later_items_paired() {
        assert_eq!(
            align_words(&["a", "b"], &["a", "x", "b"]),
            [Both(0, 0), New(1), Both(1, 2)]
        );
    }

    #[test]
    fn edited_item_next_to_an_insertion() {
        assert_eq!(
            align_words(&["a1", "b1"], &["a2", "x", "b2"]),
            [Both(0, 0), New(1), Both(1, 2)]
        );
    }

    #[test]
    fn equal_gaps_are_edits_in_place() {
        assert_eq!(align_words(&["a"], &["z"]), [Both(0, 0)]);
    }

    #[test]
    fn large_edited_regions_use_labels() {
        let old: Vec<(usize, u8)> = (0..1500).map(|i| (i, 0)).collect();
        let mut new: Vec<(usize, u8)> = (0..1500).map(|i| (i, 1)).collect();
        new.insert(10, (9999, 1));
        let pairs = align(&old, &new, |item| item.0, |_, _| unreachable!());
        assert_eq!(pairs[10], New(10));
        assert_eq!(pairs[1500], Both(1499, 1500));
    }
}
