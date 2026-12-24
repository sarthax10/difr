//! Content-aware file comparison.
//!
//! ```
//! use difr_core::{Diff, Input, compare};
//!
//! let old = Input::new("a.json", br#"{"port": 80}"#);
//! let new = Input::new("b.json", br#"{"port": 8080}"#);
//! let result = compare(&old, &new, None)?;
//!
//! let Diff::Tree { changes } = result.diff else { unreachable!() };
//! assert_eq!(changes[0].path, "port");
//! # Ok::<(), difr_core::Error>(())
//! ```

mod align;
mod detect;
mod error;
mod formats;

use serde::Serialize;

pub use detect::Format;
pub use error::Error;
pub use formats::document::DocumentPart;
pub use formats::pdf::PDF_THREAD_NAME;
pub use formats::sheet::{Cell, SheetChange, SheetDiff, SheetStatus};
pub use formats::text::{Hunk, Segment, Tag};
pub use formats::tree::{TreeChange, TreeChangeKind};

pub struct Input<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

impl<'a> Input<'a> {
    pub fn new(name: &'a str, bytes: &'a [u8]) -> Self {
        Self { name, bytes }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub format: Format,
    /// Why the files were compared as plain text instead of their own format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    #[serde(flatten)]
    pub diff: Diff,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Diff {
    Tree {
        changes: Vec<TreeChange>,
    },
    Workbook {
        sheets: Vec<SheetDiff>,
    },
    Document {
        parts: Vec<DocumentPart>,
    },
    /// Line-by-line changes.
    Lines {
        hunks: Vec<Hunk>,
    },
    /// Word-by-word changes, where hunk positions are page numbers.
    Words {
        hunks: Vec<Hunk>,
    },
    Binary {
        differs: bool,
    },
}

impl Diff {
    fn empty(format: Format) -> Self {
        match format {
            Format::Json | Format::Yaml => Diff::Tree { changes: vec![] },
            Format::Sheet => Diff::Workbook { sheets: vec![] },
            Format::Word => Diff::Document { parts: vec![] },
            Format::Pdf => Diff::Words { hunks: vec![] },
            Format::Text => Diff::Lines { hunks: vec![] },
            Format::Binary => Diff::Binary { differs: false },
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Diff::Tree { changes } => changes.is_empty(),
            Diff::Workbook { sheets } => sheets.is_empty(),
            Diff::Document { parts } => parts.is_empty(),
            Diff::Lines { hunks } | Diff::Words { hunks } => hunks.is_empty(),
            Diff::Binary { differs } => !differs,
        }
    }
}

/// Compares two files. The format is detected from each file's name and
/// content unless `format` is given.
pub fn compare(old: &Input, new: &Input, format: Option<Format>) -> Result<Comparison, Error> {
    let (old_format, new_format) = match format {
        Some(format) => (format, format),
        None => (Format::detect(old), Format::detect(new)),
    };

    if old_format == new_format && old.bytes == new.bytes {
        return Ok(Comparison {
            format: new_format,
            fallback: None,
            diff: Diff::empty(new_format),
        });
    }

    let diff = match (old_format, new_format) {
        (Format::Json | Format::Yaml, Format::Json | Format::Yaml) => {
            let parsed = formats::tree::parse(old, old_format)
                .and_then(|a| Ok((a, formats::tree::parse(new, new_format)?)));
            match parsed {
                Ok((a, b)) => Diff::Tree {
                    changes: formats::tree::diff(&a, &b),
                },
                Err(err) if format.is_none() => {
                    return Ok(Comparison {
                        format: Format::Text,
                        fallback: Some(err.to_string()),
                        diff: formats::text::diff(old.bytes, new.bytes),
                    });
                }
                Err(err) => return Err(err),
            }
        }
        (Format::Sheet, Format::Sheet) => Diff::Workbook {
            sheets: formats::sheet::diff(old, new)?,
        },
        (Format::Word, Format::Word) => Diff::Document {
            parts: formats::document::diff(old, new)?,
        },
        (Format::Pdf, Format::Pdf) => formats::pdf::diff(old, new)?,
        (Format::Text, Format::Text) => formats::text::diff(old.bytes, new.bytes),
        (Format::Binary, Format::Binary) => Diff::Binary {
            differs: old.bytes != new.bytes,
        },
        (old, new) => return Err(Error::FormatMismatch { old, new }),
    };

    Ok(Comparison {
        format: new_format,
        fallback: None,
        diff,
    })
}
