use crate::Format;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{name}: invalid {format}: {message}")]
    Parse {
        name: String,
        format: Format,
        message: String,
    },
    #[error("{name}: no text found (it may be a scan)")]
    NoText { name: String },
    #[error("cannot compare {old} with {new}")]
    FormatMismatch { old: Format, new: Format },
}

impl Error {
    pub(crate) fn parse(name: &str, format: Format, err: impl ToString) -> Self {
        Self::Parse {
            name: name.to_owned(),
            format,
            message: err.to_string(),
        }
    }
}
