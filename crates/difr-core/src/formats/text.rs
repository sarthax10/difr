use serde::Serialize;
use similar::{DiffTag, group_diff_ops};

use crate::Diff;
use crate::align::edit_script;

const CONTEXT_LINES: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct Hunk {
    pub old_start: usize,
    pub new_start: usize,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Segment {
    pub tag: Tag,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tag {
    Equal,
    Removed,
    Added,
}

pub fn diff(old: &[u8], new: &[u8]) -> Diff {
    let old = String::from_utf8_lossy(old);
    let new = String::from_utf8_lossy(new);
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();

    let hunks = group_diff_ops(edit_script(&old, &new), CONTEXT_LINES)
        .into_iter()
        .map(|ops| {
            let mut segments = Vec::new();
            let mut push = |tag, lines: &[&str]| {
                segments.extend(lines.iter().map(|line| Segment {
                    tag,
                    text: line.to_string(),
                }));
            };
            for op in &ops {
                if op.tag() == DiffTag::Equal {
                    push(Tag::Equal, &new[op.new_range()]);
                } else {
                    push(Tag::Removed, &old[op.old_range()]);
                    push(Tag::Added, &new[op.new_range()]);
                }
            }
            Hunk {
                old_start: ops[0].old_range().start + 1,
                new_start: ops[0].new_range().start + 1,
                segments,
            }
        })
        .collect();
    Diff::Lines { hunks }
}
