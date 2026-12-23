use std::collections::HashMap;

use crate::align::Pair;

/// Where each old row or column ended up in the new sheet.
#[derive(Debug, Default)]
pub struct AxisMap {
    moved: Vec<Option<usize>>,
    new_len: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Single,
    RangeStart,
    RangeEnd,
}

impl AxisMap {
    pub fn new(pairs: &[Pair]) -> Self {
        let mut map = Self::default();
        for pair in pairs {
            match *pair {
                Pair::Both(_, j) => {
                    map.moved.push(Some(j));
                    map.new_len += 1;
                }
                Pair::Old(_) => map.moved.push(None),
                Pair::New(_) => map.new_len += 1,
            }
        }
        map
    }

    /// Like a spreadsheet does, shrinks ranges whose first or last line is gone.
    fn get(&self, index: usize, role: Role) -> Option<usize> {
        if index >= self.moved.len() {
            return Some(index - self.moved.len() + self.new_len);
        }
        match role {
            Role::Single => self.moved[index],
            Role::RangeStart => self.moved[index..].iter().find_map(|m| *m),
            Role::RangeEnd => self.moved[..=index].iter().rev().find_map(|m| *m),
        }
    }
}

#[derive(Debug, Default)]
pub struct SheetMap {
    pub rows: AxisMap,
    pub columns: AxisMap,
}

/// Rewrites the references in an old formula to where those cells are now, so
/// that formulas which only shifted compare equal.
pub fn translate(formula: &str, sheet: &str, maps: &HashMap<String, SheetMap>) -> String {
    rewrite(formula, |qualifier, reference, role| {
        let map = match qualifier {
            Qualifier::None => maps.get(sheet),
            Qualifier::Sheet(name) => maps.get(*name),
            Qualifier::External => None,
        };
        map.and_then(|map| reference.moved(map, role))
            .map(|moved| moved.to_string())
    })
}

/// The formula with every reference blanked out.
pub fn shape(formula: &str) -> String {
    rewrite(formula, |_, _, _| Some("#".to_owned()))
}

enum Qualifier<'a> {
    None,
    Sheet(&'a str),
    External,
}

struct Reference {
    column: Option<(bool, usize)>,
    row: Option<(bool, usize)>,
}

impl Reference {
    fn parse(word: &str) -> Option<Self> {
        let (column_fixed, rest) = strip_dollar(word);
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (column, row) = rest.split_at(letters);
        let (row_fixed, digits) = if column.is_empty() {
            (column_fixed, row)
        } else {
            strip_dollar(row)
        };

        if column.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if digits.is_empty() && row_fixed && !column.is_empty() {
            return None;
        }
        let row = match digits {
            "" => None,
            digits => Some((row_fixed, digits.parse::<usize>().ok()?.checked_sub(1)?)),
        };
        let column = (!column.is_empty()).then(|| (column_fixed, column_index(column)));
        (column.is_some() || row.is_some()).then_some(Self { column, row })
    }

    fn is_cell(&self) -> bool {
        self.column.is_some() && self.row.is_some()
    }

    fn moved(&self, map: &SheetMap, role: Role) -> Option<Self> {
        let axis = |position: Option<(bool, usize)>, map: &AxisMap| match position {
            Some((fixed, index)) => Some(Some((fixed, map.get(index, role)?))),
            None => Some(None),
        };
        Some(Self {
            column: axis(self.column, &map.columns)?,
            row: axis(self.row, &map.rows)?,
        })
    }
}

impl std::fmt::Display for Reference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let dollar = |fixed| if fixed { "$" } else { "" };
        if let Some((fixed, column)) = self.column {
            write!(f, "{}{}", dollar(fixed), column_name(column))?;
        }
        if let Some((fixed, row)) = self.row {
            write!(f, "{}{}", dollar(fixed), row + 1)?;
        }
        Ok(())
    }
}

fn strip_dollar(s: &str) -> (bool, &str) {
    s.strip_prefix('$').map_or((false, s), |rest| (true, rest))
}

fn column_index(letters: &str) -> usize {
    letters.bytes().fold(0, |n, b| {
        n * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1
    }) - 1
}

pub fn column_name(mut index: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push(b'A' + (index % 26) as u8);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    name.iter().rev().map(|&b| b as char).collect()
}

/// Copies a formula, replacing each reference with what `replace` returns.
fn rewrite(
    formula: &str,
    replace: impl Fn(&Qualifier, &Reference, Role) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(formula.len());
    let mut rest = formula;
    let mut qualifier = Qualifier::None;
    let mut after_bracket = false;
    let mut in_range = false;

    while let Some(c) = rest.chars().next() {
        let len = match c {
            '"' | '\'' => quoted_len(rest, c),
            '[' => bracketed_len(rest),
            c if is_word(c) => rest.find(|c| !is_word(c)).unwrap_or(rest.len()),
            c => c.len_utf8(),
        };
        let (token, tail) = rest.split_at(len);
        rest = tail;

        if (c == '\'' || is_word(c)) && tail.starts_with('!') {
            let name = token.trim_matches('\'');
            qualifier = if after_bracket || name.contains('[') {
                Qualifier::External
            } else {
                Qualifier::Sheet(name)
            };
            out.push_str(token);
            out.push('!');
            rest = &tail[1..];
            continue;
        }

        let starts_range = tail.starts_with(':');
        let reference = Reference::parse(token).filter(|r| {
            is_word(c) && !tail.starts_with('(') && (r.is_cell() || starts_range || in_range)
        });
        match reference {
            Some(reference) => {
                let role = match (in_range, starts_range) {
                    (true, _) => Role::RangeEnd,
                    (false, true) => Role::RangeStart,
                    (false, false) => Role::Single,
                };
                match replace(&qualifier, &reference, role) {
                    Some(replacement) => out.push_str(&replacement),
                    None => out.push_str(token),
                }
                if starts_range && !in_range {
                    out.push(':');
                    rest = &tail[1..];
                    in_range = true;
                    continue;
                }
            }
            None => out.push_str(token),
        }
        qualifier = Qualifier::None;
        in_range = false;
        after_bracket = c == '[';
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '\\')
}

fn quoted_len(s: &str, quote: char) -> usize {
    s[1..].find(quote).map_or(s.len(), |end| end + 2)
}

fn bracketed_len(s: &str) -> usize {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i + 1;
        }
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(len: usize) -> Vec<Pair> {
        (0..len).map(|i| Pair::Both(i, i)).collect()
    }

    /// Row 3 is new, row 9 of ten is gone.
    fn translate_rows(formula: &str) -> String {
        let mut rows = vec![Pair::Both(0, 0), Pair::Both(1, 1), Pair::New(2)];
        rows.extend((2..8).map(|i| Pair::Both(i, i + 1)));
        rows.extend([Pair::Old(8), Pair::Both(9, 9)]);
        let map = SheetMap {
            rows: AxisMap::new(&rows),
            columns: AxisMap::new(&identity(5)),
        };
        translate(formula, "Data", &HashMap::from([("Data".to_owned(), map)]))
    }

    #[test]
    fn references_follow_their_cells() {
        assert_eq!(translate_rows("SUM(B2:B5)*$C$4"), "SUM(B2:B6)*$C$5");
        assert_eq!(translate_rows("B100"), "B100");
    }

    #[test]
    fn ranges_shrink_when_their_end_is_removed() {
        assert_eq!(translate_rows("SUM(B2:B9)"), "SUM(B2:B9)");
        assert_eq!(translate_rows("SUM(5:9)"), "SUM(6:9)");
    }

    #[test]
    fn only_real_references_move() {
        assert_eq!(
            translate_rows(r#"IF(A4="A4",LOG10(5),x.A4)"#),
            r#"IF(A5="A4",LOG10(5),x.A4)"#
        );
        assert_eq!(translate_rows("'It''s'!A4+Data!A4"), "'It''s'!A4+Data!A5");
        assert_eq!(
            translate_rows("[1]Data!A4+'[b.xlsx]Data'!A4"),
            "[1]Data!A4+'[b.xlsx]Data'!A4"
        );
        assert_eq!(translate_rows("SUM(Data!A4:A5,A4)"), "SUM(Data!A5:A6,A5)");
        assert_eq!(translate_rows("SUM(A:C)+Table1[Q4]"), "SUM(A:C)+Table1[Q4]");
    }

    #[test]
    fn column_names_round_trip() {
        for (index, name) in [(0, "A"), (25, "Z"), (26, "AA"), (701, "ZZ"), (702, "AAA")] {
            assert_eq!(column_name(index), name);
            assert_eq!(column_index(name), index);
        }
    }
}
