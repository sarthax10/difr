use similar::{DiffTag, group_diff_ops};

use super::text::{Hunk, Segment, Tag};
use crate::align::edit_script;

const CONTEXT_WORDS: usize = 6;

/// Compares two runs of words. `locate` turns the word indexes of a change
/// into the positions to report for it.
pub fn diff(
    old: &[&str],
    new: &[&str],
    locate: impl Fn(usize, usize) -> (usize, usize),
) -> Vec<Hunk> {
    group_diff_ops(edit_script(old, new), CONTEXT_WORDS)
        .into_iter()
        .map(|ops| {
            let mut segments = Vec::new();
            let mut push = |tag, words: &[&str]| {
                if !words.is_empty() {
                    segments.push(Segment {
                        tag,
                        text: words.join(" "),
                    });
                }
            };
            for op in &ops {
                if op.tag() == DiffTag::Equal {
                    push(Tag::Equal, &new[op.new_range()]);
                } else {
                    push(Tag::Removed, &old[op.old_range()]);
                    push(Tag::Added, &new[op.new_range()]);
                }
            }

            let first_change = ops.iter().find(|op| op.tag() != DiffTag::Equal);
            let (o, n) =
                first_change.map_or((0, 0), |op| (op.old_range().start, op.new_range().start));
            let (old_start, new_start) = locate(o, n);
            Hunk {
                old_start,
                new_start,
                segments,
            }
        })
        .collect()
}
