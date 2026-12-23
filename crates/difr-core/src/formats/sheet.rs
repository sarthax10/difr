use std::collections::HashMap;
use std::io::Cursor;

use calamine::{Data, ExcelDateTime, Reader, SheetType, open_workbook_auto_from_rs};
use serde::Serialize;
use serde_json::Value;

use super::formula::{AxisMap, SheetMap, column_name, shape, translate};
use crate::align::{Pair, align};
use crate::{Error, Format, Input};

/// How many rows to look at when working out which columns match.
const COLUMN_SAMPLE: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Cell {
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SheetDiff {
    pub name: String,
    pub status: SheetStatus,
    pub changes: Vec<SheetChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetStatus {
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SheetChange {
    CellChanged {
        old_ref: String,
        new_ref: String,
        old: Cell,
        new: Cell,
        /// The formula is the same but its result is not.
        recalculated: bool,
    },
    RowAdded {
        row: usize,
        values: Vec<Value>,
    },
    RowRemoved {
        row: usize,
        values: Vec<Value>,
    },
    ColumnAdded {
        column: String,
        values: Vec<Value>,
    },
    ColumnRemoved {
        column: String,
        values: Vec<Value>,
    },
}

impl Cell {
    fn is_blank(&self) -> bool {
        self.value.is_null() && self.formula.is_none()
    }

    /// What to match cells on. Files written by scripts often have formulas
    /// without results, so those fall back to the formula itself.
    fn key(&self) -> Value {
        match &self.formula {
            Some(formula) if self.value.is_null() => Value::String(format!("={}", shape(formula))),
            _ => self.value.clone(),
        }
    }

    fn display_value(&self) -> Value {
        match &self.formula {
            Some(formula) if self.value.is_null() => Value::String(format!("={formula}")),
            _ => self.value.clone(),
        }
    }
}

#[derive(Default)]
struct Grid {
    rows: Vec<Vec<Cell>>,
    width: usize,
}

impl Grid {
    fn set(&mut self, row: usize, column: usize, update: impl FnOnce(&mut Cell)) {
        if self.rows.len() <= row {
            self.rows.resize_with(row + 1, Vec::new);
        }
        let cells = &mut self.rows[row];
        if cells.len() <= column {
            cells.resize_with(column + 1, Cell::default);
        }
        update(&mut cells[column]);
        self.width = self.width.max(column + 1);
    }

    fn get(&self, row: usize, column: usize) -> Option<&Cell> {
        self.rows[row].get(column)
    }

    fn row_values(&self, row: usize) -> Vec<Value> {
        self.rows[row].iter().map(Cell::display_value).collect()
    }

    fn column_values(&self, column: usize) -> Vec<Value> {
        let mut values: Vec<Value> = (0..self.rows.len())
            .map(|row| {
                self.get(row, column)
                    .map_or(Value::Null, Cell::display_value)
            })
            .collect();
        while values.last().is_some_and(Value::is_null) {
            values.pop();
        }
        values
    }

    fn column_keys(&self, column: usize) -> Vec<Value> {
        (0..self.rows.len().min(COLUMN_SAMPLE))
            .map(|row| self.get(row, column).map_or(Value::Null, Cell::key))
            .collect()
    }

    fn row_keys(&self, row: usize, columns: &[usize]) -> Vec<Value> {
        columns
            .iter()
            .map(|&column| self.get(row, column).map_or(Value::Null, Cell::key))
            .collect()
    }
}

struct Alignment {
    rows: Vec<Pair>,
    columns: Vec<Pair>,
}

pub fn diff(old: &Input, new: &Input) -> Result<Vec<SheetDiff>, Error> {
    let old = read(old)?;
    let new = read(new)?;
    let find = |sheets: &[(String, Grid)], name: &str| sheets.iter().position(|(n, _)| n == name);

    let mut alignments = HashMap::new();
    let mut maps = HashMap::new();
    for (name, old_grid) in &old {
        if let Some(i) = find(&new, name) {
            let alignment = align_grids(old_grid, &new[i].1);
            maps.insert(
                name.clone(),
                SheetMap {
                    rows: AxisMap::new(&alignment.rows),
                    columns: AxisMap::new(&alignment.columns),
                },
            );
            alignments.insert(name.as_str(), alignment);
        }
    }

    let mut diffs = Vec::new();
    for (name, _) in old.iter().filter(|(name, _)| find(&new, name).is_none()) {
        diffs.push(SheetDiff {
            name: name.clone(),
            status: SheetStatus::Removed,
            changes: Vec::new(),
        });
    }
    for (name, new_grid) in &new {
        let Some(i) = find(&old, name) else {
            diffs.push(SheetDiff {
                name: name.clone(),
                status: SheetStatus::Added,
                changes: Vec::new(),
            });
            continue;
        };
        let changes = diff_grids(&old[i].1, new_grid, &alignments[name.as_str()], |formula| {
            translate(formula, name, &maps)
        });
        if !changes.is_empty() {
            diffs.push(SheetDiff {
                name: name.clone(),
                status: SheetStatus::Changed,
                changes,
            });
        }
    }
    Ok(diffs)
}

fn align_grids(old: &Grid, new: &Grid) -> Alignment {
    let old_columns: Vec<_> = (0..old.width).map(|c| old.column_keys(c)).collect();
    let new_columns: Vec<_> = (0..new.width).map(|c| new.column_keys(c)).collect();
    let old_counts: Vec<_> = old_columns.iter().map(|c| count_values(c)).collect();
    let new_counts: Vec<_> = new_columns.iter().map(|c| count_values(c)).collect();
    let columns = align(
        &old_columns,
        &new_columns,
        |c| label(c).cloned(),
        |i, j| {
            let shared = shared_count(&old_counts[i], &new_counts[j]);
            score(shared, &old_columns[i], &new_columns[j])
        },
    );

    let (old_kept, new_kept): (Vec<_>, Vec<_>) = columns
        .iter()
        .filter_map(|pair| match *pair {
            Pair::Both(i, j) => Some((i, j)),
            _ => None,
        })
        .unzip();
    let old_rows: Vec<_> = (0..old.rows.len())
        .map(|r| old.row_keys(r, &old_kept))
        .collect();
    let new_rows: Vec<_> = (0..new.rows.len())
        .map(|r| new.row_keys(r, &new_kept))
        .collect();
    let rows = align(
        &old_rows,
        &new_rows,
        |r| label(r).cloned(),
        |i, j| {
            let (a, b) = (&old_rows[i], &new_rows[j]);
            let shared = a.iter().zip(b).filter(|(x, y)| !x.is_null() && x == y);
            score(shared.count(), a, b)
        },
    );

    Alignment { rows, columns }
}

/// The first filled cell: a header for columns, usually a name for rows.
fn label(cells: &[Value]) -> Option<&Value> {
    cells.iter().find(|value| !value.is_null())
}

fn score(shared: usize, a: &[Value], b: &[Value]) -> f64 {
    let filled = |cells: &[Value]| cells.iter().filter(|value| !value.is_null()).count();
    let ratio = shared as f64 / filled(a).max(filled(b)).max(1) as f64;
    let same_label = label(a).is_some_and(|l| l.is_string() && Some(l) == label(b));
    if same_label { ratio.max(0.5) } else { ratio }
}

fn count_values(cells: &[Value]) -> HashMap<&Value, usize> {
    let mut counts = HashMap::new();
    for value in cells.iter().filter(|value| !value.is_null()) {
        *counts.entry(value).or_default() += 1;
    }
    counts
}

fn shared_count(a: &HashMap<&Value, usize>, b: &HashMap<&Value, usize>) -> usize {
    a.iter()
        .map(|(value, count)| b.get(value).map_or(0, |other| *count.min(other)))
        .sum()
}

fn diff_grids(
    old: &Grid,
    new: &Grid,
    alignment: &Alignment,
    translate: impl Fn(&str) -> String,
) -> Vec<SheetChange> {
    let is_filled = |values: &Vec<Value>| values.iter().any(|value| !value.is_null());
    let mut changes = Vec::new();

    // With nothing on one side, listing the rows already covers every cell.
    if !old.rows.is_empty() && !new.rows.is_empty() {
        changes.extend(alignment.columns.iter().filter_map(|pair| match *pair {
            Pair::Both(..) => None,
            Pair::Old(c) => Some(old.column_values(c)).filter(is_filled).map(|values| {
                SheetChange::ColumnRemoved {
                    column: column_name(c),
                    values,
                }
            }),
            Pair::New(c) => Some(new.column_values(c)).filter(is_filled).map(|values| {
                SheetChange::ColumnAdded {
                    column: column_name(c),
                    values,
                }
            }),
        }));
    }

    let blank = Cell::default();
    for pair in &alignment.rows {
        match *pair {
            Pair::Old(row) => {
                let values = old.row_values(row);
                if is_filled(&values) {
                    changes.push(SheetChange::RowRemoved {
                        row: row + 1,
                        values,
                    });
                }
            }
            Pair::New(row) => {
                let values = new.row_values(row);
                if is_filled(&values) {
                    changes.push(SheetChange::RowAdded {
                        row: row + 1,
                        values,
                    });
                }
            }
            Pair::Both(old_row, new_row) => {
                for pair in &alignment.columns {
                    let Pair::Both(old_column, new_column) = *pair else {
                        continue;
                    };
                    let a = old.get(old_row, old_column).unwrap_or(&blank);
                    let b = new.get(new_row, new_column).unwrap_or(&blank);
                    let same_formula =
                        a.formula == b.formula || a.formula.as_deref().map(&translate) == b.formula;
                    if same_formula && a.value == b.value {
                        continue;
                    }
                    changes.push(SheetChange::CellChanged {
                        old_ref: format!("{}{}", column_name(old_column), old_row + 1),
                        new_ref: format!("{}{}", column_name(new_column), new_row + 1),
                        old: a.clone(),
                        new: b.clone(),
                        recalculated: same_formula && b.formula.is_some(),
                    });
                }
            }
        }
    }
    changes
}

fn read(input: &Input) -> Result<Vec<(String, Grid)>, Error> {
    let fail = |err: calamine::Error| Error::parse(input.name, Format::Sheet, err);
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(input.bytes)).map_err(fail)?;

    let names: Vec<String> = workbook
        .sheets_metadata()
        .iter()
        .filter(|sheet| sheet.typ == SheetType::WorkSheet)
        .map(|sheet| sheet.name.clone())
        .collect();

    let mut sheets = Vec::with_capacity(names.len());
    for name in names {
        let mut grid = Grid::default();

        let values = workbook.worksheet_range(&name).map_err(fail)?;
        let (top, left) = values.start().unwrap_or_default();
        for (row, column, data) in values.used_cells() {
            let value = to_value(data);
            if !value.is_null() {
                grid.set(top as usize + row, left as usize + column, |cell| {
                    cell.value = value
                });
            }
        }

        let formulas = workbook.worksheet_formula(&name).map_err(fail)?;
        let (top, left) = formulas.start().unwrap_or_default();
        for (row, column, formula) in formulas.used_cells() {
            if !formula.is_empty() {
                grid.set(top as usize + row, left as usize + column, |cell| {
                    cell.formula = Some(formula.clone());
                });
            }
        }

        for cells in &mut grid.rows {
            while cells.last().is_some_and(Cell::is_blank) {
                cells.pop();
            }
        }
        sheets.push((name, grid));
    }
    Ok(sheets)
}

fn to_value(data: &Data) -> Value {
    match data {
        Data::Empty => Value::Null,
        Data::String(s) if s.is_empty() => Value::Null,
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone().into(),
        Data::Int(n) => (*n).into(),
        Data::Float(n) => number(*n),
        Data::Bool(b) => (*b).into(),
        Data::DateTime(date) => format_date(date).into(),
        Data::Error(err) => err.to_string().into(),
    }
}

fn number(n: f64) -> Value {
    const MAX_EXACT: f64 = 9_007_199_254_740_992.0;
    if n.fract() == 0.0 && n.abs() < MAX_EXACT {
        (n as i64).into()
    } else {
        n.into()
    }
}

fn format_date(date: &ExcelDateTime) -> String {
    let serial = date.as_f64();
    if date.is_duration() {
        let seconds = (serial.abs() * 86_400.0).round() as u64;
        let sign = if serial < 0.0 { "-" } else { "" };
        let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        return format!("{sign}{h}:{m:02}:{s:02}");
    }

    let (year, month, day, h, m, s, ms) = date.to_ymd_hms_milli();
    let mut time = format!("{h:02}:{m:02}:{s:02}");
    if ms != 0 {
        time.push_str(&format!(".{ms:03}"));
    }
    if (0.0..1.0).contains(&serial) {
        time
    } else if serial.fract() == 0.0 {
        format!("{year:04}-{month:02}-{day:02}")
    } else {
        format!("{year:04}-{month:02}-{day:02} {time}")
    }
}
