use std::borrow::Cow;
use std::io::{self, Write};

use anstyle::{AnsiColor, Style};
use difr_core::{
    Cell, Diff, DocumentPart, Hunk, SheetChange, SheetDiff, SheetStatus, Tag, TreeChange,
    TreeChangeKind,
};
use serde_json::Value;

const BOLD: Style = Style::new().bold();
const DIM: Style = Style::new().dimmed();
const ADDED: Style = AnsiColor::Green.on_default();
const REMOVED: Style = AnsiColor::Red.on_default();
const CHANGED: Style = AnsiColor::Yellow.on_default();
const POSITION: Style = AnsiColor::Cyan.on_default();

const MAX_LISTED_VALUES: usize = 10;
/// One edit can ripple through thousands of formulas and bury itself.
const MAX_RECALCULATED: usize = 10;

pub fn header(out: &mut impl Write, old: &str, new: &str) -> io::Result<()> {
    if old == new {
        return writeln!(out, "{BOLD}{}{BOLD:#}", printable(new));
    }
    let (old, new) = (printable(old), printable(new));
    writeln!(out, "{BOLD}{old} → {new}{BOLD:#}")
}

pub fn diff(out: &mut impl Write, diff: &Diff) -> io::Result<()> {
    match diff {
        Diff::Tree { changes } => changes.iter().try_for_each(|change| tree(out, change)),
        Diff::Workbook { sheets } => sheets.iter().try_for_each(|s| sheet(out, s)),
        Diff::Lines { hunks } => hunks.iter().try_for_each(|hunk| lines(out, hunk)),
        Diff::Document { parts } => parts.iter().try_for_each(|part| document(out, part)),
        Diff::Words { hunks } => hunks.iter().try_for_each(|hunk| {
            position(out, "page", hunk)?;
            words(out, hunk)
        }),
        Diff::Binary { .. } => writeln!(out, "Binary files differ"),
    }
}

fn tree(out: &mut impl Write, change: &TreeChange) -> io::Result<()> {
    let path = match change.path.as_str() {
        "" => Cow::Borrowed("(root)"),
        path => printable(path),
    };
    match &change.kind {
        TreeChangeKind::Added { new } => {
            writeln!(out, "{ADDED}+ {path}: {}{ADDED:#}", show(new))
        }
        TreeChangeKind::Removed { old } => {
            writeln!(out, "{REMOVED}- {path}: {}{REMOVED:#}", show(old))
        }
        TreeChangeKind::Changed { old, new } => {
            write!(out, "{CHANGED}~{CHANGED:#} {path}: ")?;
            before_and_after(out, &show(old), &show(new))?;
            writeln!(out)
        }
    }
}

fn sheet(out: &mut impl Write, sheet: &SheetDiff) -> io::Result<()> {
    let name = printable(&sheet.name);
    match sheet.status {
        SheetStatus::Added => return writeln!(out, "\n{ADDED}+ Sheet \"{name}\"{ADDED:#}"),
        SheetStatus::Removed => return writeln!(out, "\n{REMOVED}- Sheet \"{name}\"{REMOVED:#}"),
        SheetStatus::Changed => writeln!(out, "\n{BOLD}Sheet \"{name}\"{BOLD:#}")?,
    }

    let mut recalculated_cells = 0;
    for change in &sheet.changes {
        if let SheetChange::CellChanged {
            recalculated: true, ..
        } = change
        {
            recalculated_cells += 1;
            if recalculated_cells > MAX_RECALCULATED {
                continue;
            }
        }
        match change {
            SheetChange::RowAdded { row, values } => {
                writeln!(out, "{ADDED}+ row {row}: {}{ADDED:#}", list(values))?;
            }
            SheetChange::RowRemoved { row, values } => {
                writeln!(out, "{REMOVED}- row {row}: {}{REMOVED:#}", list(values))?;
            }
            SheetChange::ColumnAdded { column, values } => {
                writeln!(out, "{ADDED}+ column {column}: {}{ADDED:#}", list(values))?;
            }
            SheetChange::ColumnRemoved { column, values } => {
                writeln!(
                    out,
                    "{REMOVED}- column {column}: {}{REMOVED:#}",
                    list(values)
                )?;
            }
            SheetChange::CellChanged {
                old_ref,
                new_ref,
                old,
                new,
                recalculated,
            } => {
                write!(out, "{CHANGED}~{CHANGED:#} {new_ref}")?;
                if old_ref != new_ref {
                    write!(out, "{DIM} (was {old_ref}){DIM:#}")?;
                }
                write!(out, ": ")?;
                cell(out, old, new, *recalculated)?;
            }
        }
    }
    if recalculated_cells > MAX_RECALCULATED {
        let hidden = recalculated_cells - MAX_RECALCULATED;
        writeln!(out, "{DIM}  … {hidden} more recalculated cells{DIM:#}")?;
    }
    Ok(())
}

fn cell(out: &mut impl Write, old: &Cell, new: &Cell, recalculated: bool) -> io::Result<()> {
    if recalculated {
        before_and_after(out, &show_cell(&old.value), &show_cell(&new.value))?;
        return writeln!(out, "{DIM} (recalculated){DIM:#}");
    }
    if old.formula.is_none() && new.formula.is_none() {
        before_and_after(out, &show_cell(&old.value), &show_cell(&new.value))?;
        return writeln!(out);
    }

    let describe = |cell: &Cell| match &cell.formula {
        Some(formula) if cell.value.is_null() => format!("={}", printable(formula)),
        Some(formula) => format!("={} [{}]", printable(formula), show_cell(&cell.value)),
        None => show_cell(&cell.value),
    };
    before_and_after(out, &describe(old), &describe(new))?;
    writeln!(out)
}

fn lines(out: &mut impl Write, hunk: &Hunk) -> io::Result<()> {
    let (old, new) = (hunk.old_start, hunk.new_start);
    writeln!(out, "\n{POSITION}line {old} → {new}{POSITION:#}")?;
    for segment in &hunk.segments {
        let text = printable(&segment.text);
        match segment.tag {
            Tag::Equal => writeln!(out, "  {text}")?,
            Tag::Removed => writeln!(out, "{REMOVED}- {text}{REMOVED:#}")?,
            Tag::Added => writeln!(out, "{ADDED}+ {text}{ADDED:#}")?,
        }
    }
    Ok(())
}

fn document(out: &mut impl Write, part: &DocumentPart) -> io::Result<()> {
    let unit = match part.name {
        "body" => "paragraph".to_owned(),
        name => format!("{name}, paragraph"),
    };
    for hunk in &part.hunks {
        position(out, &unit, hunk)?;
        words(out, hunk)?;
    }
    Ok(())
}

fn position(out: &mut impl Write, unit: &str, hunk: &Hunk) -> io::Result<()> {
    let (old, new) = (hunk.old_start, hunk.new_start);
    let only = |tag| hunk.segments.iter().all(|segment| segment.tag == tag);
    let at = if old == new || only(Tag::Added) {
        new.to_string()
    } else if only(Tag::Removed) {
        old.to_string()
    } else {
        format!("{old} → {new}")
    };
    writeln!(out, "\n{POSITION}{unit} {at}{POSITION:#}")
}

fn words(out: &mut impl Write, hunk: &Hunk) -> io::Result<()> {
    write!(out, " ")?;
    for segment in &hunk.segments {
        let text = printable(&segment.text);
        match segment.tag {
            Tag::Equal => write!(out, " {text}")?,
            Tag::Removed => write!(out, " {REMOVED}[-{text}-]{REMOVED:#}")?,
            Tag::Added => write!(out, " {ADDED}{{+{text}+}}{ADDED:#}")?,
        }
    }
    writeln!(out)
}

fn before_and_after(out: &mut impl Write, old: &str, new: &str) -> io::Result<()> {
    write!(out, "{REMOVED}{old}{REMOVED:#} → {ADDED}{new}{ADDED:#}")
}

fn list(values: &[Value]) -> String {
    let listed: Vec<String> = values
        .iter()
        .take(MAX_LISTED_VALUES)
        .map(show_cell)
        .collect();
    let mut text = listed.join(", ");
    if values.len() > MAX_LISTED_VALUES {
        text.push_str(&format!(", … {} more", values.len() - MAX_LISTED_VALUES));
    }
    text
}

fn show_cell(value: &Value) -> String {
    match value {
        Value::Null => "(empty)".to_owned(),
        value => show(value),
    }
}

fn show(value: &Value) -> String {
    printable(&value.to_string()).into_owned()
}

/// Escapes control characters so file contents cannot drive the terminal.
fn printable(text: &str) -> Cow<'_, str> {
    let is_unsafe = |c: char| c.is_control() && c != '\t';
    if !text.contains(is_unsafe) {
        return Cow::Borrowed(text);
    }
    text.chars()
        .map(|c| {
            if is_unsafe(c) {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect::<String>()
        .into()
}
