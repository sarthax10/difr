use std::fmt;
use std::path::Path;

use serde::Serialize;

use crate::Input;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Json,
    Yaml,
    Sheet,
    Word,
    Pdf,
    Text,
    Binary,
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Format::Json => "JSON",
            Format::Yaml => "YAML",
            Format::Sheet => "spreadsheet",
            Format::Word => "Word document",
            Format::Pdf => "PDF",
            Format::Text => "text",
            Format::Binary => "binary",
        })
    }
}

impl Format {
    pub fn detect(input: &Input) -> Self {
        let extension = Path::new(input.name)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);

        match extension.as_deref() {
            Some("json" | "geojson" | "webmanifest") => Format::Json,
            Some("yaml" | "yml") => Format::Yaml,
            Some("xlsx" | "xlsm" | "xlsb" | "xls" | "ods") => Format::Sheet,
            Some("docx" | "docm" | "dotx" | "dotm") => Format::Word,
            Some("pdf") => Format::Pdf,
            extension => sniff(input.bytes, extension.is_some()),
        }
    }
}

fn sniff(bytes: &[u8], has_extension: bool) -> Format {
    const OLE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0];

    if bytes.starts_with(b"%PDF-") {
        return Format::Pdf;
    }
    // Zip and OLE hold many formats, so only guess when the name says nothing.
    if !has_extension && (bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(OLE)) {
        // Zip archives list their file names uncompressed.
        let is_word = bytes.windows(5).any(|name| name == b"word/");
        return if is_word { Format::Word } else { Format::Sheet };
    }
    if bytes.contains(&0) {
        return Format::Binary;
    }
    match bytes.trim_ascii_start().first() {
        Some(b'{' | b'[') if !has_extension => Format::Json,
        _ => Format::Text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(name: &str, bytes: &[u8]) -> Format {
        Format::detect(&Input::new(name, bytes))
    }

    #[test]
    fn extension_wins_over_content() {
        assert_eq!(detect("a.YML", b"{}"), Format::Yaml);
        assert_eq!(detect("a.txt", b"{}"), Format::Text);
    }

    #[test]
    fn sniffs_when_there_is_no_extension() {
        assert_eq!(detect("-", b"%PDF-1.7"), Format::Pdf);
        assert_eq!(detect("-", b" {\"a\": 1}"), Format::Json);
        assert_eq!(detect("-", b"PK\x03\x04"), Format::Sheet);
        assert_eq!(detect("-", b"PK\x03\x04 word/document.xml"), Format::Word);
    }

    #[test]
    fn unknown_archives_are_binary() {
        assert_eq!(detect("a.zip", b"PK\x03\x04\0\0"), Format::Binary);
    }
}
