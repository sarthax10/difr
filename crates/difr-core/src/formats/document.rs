use std::borrow::Cow;
use std::collections::HashMap;
use std::error::Error as StdError;
use std::io::{Cursor, Read};

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use serde::Serialize;
use zip::ZipArchive;

use super::text::{Hunk, Segment, Tag};
use super::words;
use crate::align::{Pair, align};
use crate::{Error, Format, Input};

/// Parts besides the body, by the start of their file names.
const EXTRA_PARTS: [&str; 5] = ["header", "footer", "footnotes", "endnotes", "comments"];
const LABEL_WORDS: usize = 4;
const NOT_WORD: &str = "not a Word document";

type Result<T> = std::result::Result<T, Box<dyn StdError>>;
type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

#[derive(Debug, Clone, Serialize)]
pub struct DocumentPart {
    /// `body`, `header`, `footer`, `footnotes`, `endnotes` or `comments`.
    pub name: &'static str,
    /// Hunk positions are paragraph numbers, not counting blank paragraphs.
    pub hunks: Vec<Hunk>,
}

type Parts = Vec<(&'static str, Vec<String>)>;

pub fn diff(old: &Input, new: &Input) -> std::result::Result<Vec<DocumentPart>, Error> {
    let parse = |input: &Input| {
        read(input.bytes).map_err(|err| Error::parse(input.name, Format::Word, err))
    };
    let (old, new) = (parse(old)?, parse(new)?);

    Ok(old
        .iter()
        .zip(&new)
        .map(|((name, old), (_, new))| DocumentPart {
            name,
            hunks: diff_paragraphs(old, new),
        })
        .filter(|part| !part.hunks.is_empty())
        .collect())
}

fn diff_paragraphs(old: &[String], new: &[String]) -> Vec<Hunk> {
    let old_words: Vec<Vec<&str>> = old.iter().map(|p| p.split(' ').collect()).collect();
    let new_words: Vec<Vec<&str>> = new.iter().map(|p| p.split(' ').collect()).collect();
    let old_counts: Vec<_> = old_words.iter().map(|w| count(w)).collect();
    let new_counts: Vec<_> = new_words.iter().map(|w| count(w)).collect();

    let label = |words: &Vec<&str>| words.iter().take(LABEL_WORDS).copied().collect::<String>();
    let pairs = align(&old_words, &new_words, label, |i, j| {
        let shared: usize = old_counts[i]
            .iter()
            .map(|(word, n)| new_counts[j].get(word).map_or(0, |m| *n.min(m)))
            .sum();
        shared as f64 / old_words[i].len().max(new_words[j].len()) as f64
    });

    let mut hunks = Vec::new();
    let (mut old_next, mut new_next) = (1, 1);
    for pair in pairs {
        let whole = |tag, text: &String| Hunk {
            old_start: old_next,
            new_start: new_next,
            segments: vec![Segment {
                tag,
                text: text.clone(),
            }],
        };
        match pair {
            Pair::Both(i, j) => {
                let position = |_, _| (old_next, new_next);
                hunks.extend(words::diff(&old_words[i], &new_words[j], position));
                (old_next, new_next) = (old_next + 1, new_next + 1);
            }
            Pair::Old(i) => {
                hunks.push(whole(Tag::Removed, &old[i]));
                old_next += 1;
            }
            Pair::New(j) => {
                hunks.push(whole(Tag::Added, &new[j]));
                new_next += 1;
            }
        }
    }
    hunks
}

fn count<'a>(words: &[&'a str]) -> HashMap<&'a str, usize> {
    let mut counts = HashMap::new();
    for word in words {
        *counts.entry(*word).or_default() += 1;
    }
    counts
}

fn read(bytes: &[u8]) -> Result<Parts> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let body = body_path(&mut archive)?;
    let folder = body.rsplit_once('/').map_or("", |(folder, _)| folder);

    let mut files = archive
        .file_names()
        .map(|name| name.map(Cow::into_owned))
        .collect::<std::result::Result<Vec<String>, _>>()?;
    files.sort();

    let body = read_file(&mut archive, &body)?;
    if root_name(&body)?.as_deref() != Some("document") {
        return Err(NOT_WORD.into());
    }

    let mut parts = vec![("body", paragraphs(&body)?)];
    for part in EXTRA_PARTS {
        let mut found = Vec::new();
        for file in &files {
            let is_part = file
                .strip_prefix(folder)
                .map(|name| name.trim_start_matches('/'))
                .is_some_and(|name| {
                    name.starts_with(part) && name.ends_with(".xml") && !name.contains('/')
                });
            if is_part {
                found.extend(paragraphs(&read_file(&mut archive, file)?)?);
            }
        }
        parts.push((part, found));
    }
    Ok(parts)
}

fn read_file(archive: &mut Archive, path: &str) -> Result<String> {
    let mut text = String::new();
    archive.by_name(path)?.read_to_string(&mut text)?;
    Ok(text)
}

/// Usually word/document.xml, but some editors use another name.
fn body_path(archive: &mut Archive) -> Result<String> {
    let relationships = read_file(archive, "_rels/.rels")?;
    let mut reader = Reader::from_str(&relationships);
    loop {
        match reader.read_event()? {
            Event::Start(tag) | Event::Empty(tag) => {
                let mut target = None;
                let mut is_body = false;
                for attribute in tag.attributes() {
                    let attribute = attribute?;
                    match attribute.key.local_name().into_inner() {
                        "Type" => is_body = attribute.value.ends_with("/officeDocument"),
                        "Target" => target = Some(attribute.value.into_owned()),
                        _ => {}
                    }
                }
                if let Some(target) = target.filter(|_| is_body) {
                    return Ok(target.trim_start_matches('/').to_owned());
                }
            }
            Event::Eof => return Err(NOT_WORD.into()),
            _ => {}
        }
    }
}

fn root_name(xml: &str) -> Result<Option<String>> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event()? {
            Event::Start(tag) | Event::Empty(tag) => {
                return Ok(Some(tag.local_name().into_inner().to_owned()));
            }
            Event::Eof => return Ok(None),
            _ => {}
        }
    }
}

/// The text of each paragraph that has any, as if all tracked changes had
/// been accepted.
fn paragraphs(xml: &str) -> Result<Vec<String>> {
    let mut reader = Reader::from_str(xml);
    let mut finished = Vec::new();
    // Text boxes put paragraphs inside paragraphs.
    let mut open: Vec<String> = Vec::new();
    let mut in_text = false;

    loop {
        let event = reader.read_event()?;
        match &event {
            Event::Start(tag) => match tag.local_name().into_inner() {
                // The old copy of moved text, and the copy of a drawing kept
                // for older versions of Word.
                "moveFrom" | "Fallback" => {
                    reader.read_to_end(tag.name())?;
                }
                "p" => open.push(String::new()),
                "t" => in_text = true,
                _ => {}
            },
            Event::End(tag) => match tag.local_name().into_inner() {
                "p" => {
                    let text = open.pop().unwrap_or_default();
                    let words: Vec<&str> = text.split_whitespace().collect();
                    if !words.is_empty() {
                        finished.push(words.join(" "));
                    }
                }
                "t" => in_text = false,
                _ => {}
            },
            Event::Empty(tag) => {
                if let Some(paragraph) = open.last_mut() {
                    match tag.local_name().into_inner() {
                        "tab" | "br" | "cr" => paragraph.push(' '),
                        "noBreakHyphen" => paragraph.push('-'),
                        _ => {}
                    }
                }
            }
            Event::Text(text) if in_text => {
                if let Some(paragraph) = open.last_mut() {
                    paragraph.push_str(&text.xml10_content());
                }
            }
            Event::GeneralRef(entity) if in_text => {
                if let Some(paragraph) = open.last_mut() {
                    if let Some(c) = entity.resolve_char_ref()? {
                        paragraph.push(c);
                    } else {
                        let name = entity.xml10_content();
                        let text = resolve_predefined_entity(&name)
                            .ok_or_else(|| format!("unknown entity &{name};"))?;
                        paragraph.push_str(text);
                    }
                }
            }
            Event::Eof => return Ok(finished),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_split_across_runs_is_joined() {
        let xml = "<w:p><w:r><w:t>Terms &amp; con</w:t></w:r><w:r><w:t>ditions&#8482;</w:t>\
                   <w:tab/><w:t>2026</w:t></w:r></w:p><w:p/><w:p><w:r><w:t> </w:t></w:r></w:p>";
        assert_eq!(paragraphs(xml).unwrap(), ["Terms & conditions™ 2026"]);
    }

    #[test]
    fn tracked_changes_count_as_accepted() {
        let xml = "<w:p><w:r><w:t>within </w:t></w:r>\
                   <w:del><w:r><w:delText>30</w:delText></w:r></w:del>\
                   <w:ins><w:r><w:t>15</w:t></w:r></w:ins>\
                   <w:moveFrom><w:r><w:t>moved</w:t></w:r></w:moveFrom></w:p>";
        assert_eq!(paragraphs(xml).unwrap(), ["within 15"]);
    }

    #[test]
    fn text_boxes_are_read_once() {
        let xml = "<w:p><w:r><w:t>outside</w:t><mc:AlternateContent>\
                   <mc:Choice><w:p><w:t>inside</w:t></w:p></mc:Choice>\
                   <mc:Fallback><w:p><w:t>inside</w:t></w:p></mc:Fallback>\
                   </mc:AlternateContent></w:r></w:p>";
        assert_eq!(paragraphs(xml).unwrap(), ["inside", "outside"]);
    }
}
