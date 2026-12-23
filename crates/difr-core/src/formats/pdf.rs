use std::thread;

use pdf_extract::{Document, OutputError, PlainTextOutput, output_doc_page};
use similar::{DiffTag, group_diff_ops};

use super::text::{Hunk, Segment, Tag};
use crate::align::edit_script;
use crate::{Diff, Error, Format, Input};

const CONTEXT_WORDS: usize = 6;
const STACK_SIZE: usize = 16 * 1024 * 1024;

/// `pdf_extract` panics on some malformed files. Extraction runs on a thread
/// with this name so that a panic hook can tell those panics apart.
pub const PDF_THREAD_NAME: &str = "difr-pdf";

struct Word {
    text: String,
    page: usize,
}

/// Compares PDFs word by word, since one edit can rewrap a whole paragraph.
pub fn diff(old: &Input, new: &Input) -> Result<Diff, Error> {
    let old = words(old)?;
    let new = words(new)?;
    let old_text: Vec<&str> = old.iter().map(|w| w.text.as_str()).collect();
    let new_text: Vec<&str> = new.iter().map(|w| w.text.as_str()).collect();

    let hunks = group_diff_ops(edit_script(&old_text, &new_text), CONTEXT_WORDS)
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
                    push(Tag::Equal, &new_text[op.new_range()]);
                } else {
                    push(Tag::Removed, &old_text[op.old_range()]);
                    push(Tag::Added, &new_text[op.new_range()]);
                }
            }

            let first_change = ops.iter().find(|op| op.tag() != DiffTag::Equal);
            let (o, n) =
                first_change.map_or((0, 0), |op| (op.old_range().start, op.new_range().start));
            Hunk {
                old_start: page_at(&old, o),
                new_start: page_at(&new, n),
                segments,
            }
        })
        .collect();
    Ok(Diff::Words { hunks })
}

fn page_at(words: &[Word], index: usize) -> usize {
    words.get(index).or(words.last()).map_or(1, |w| w.page)
}

fn words(input: &Input) -> Result<Vec<Word>, Error> {
    let pages = extract_pages(input)?;
    let words: Vec<Word> = pages
        .iter()
        .enumerate()
        .flat_map(|(i, text)| {
            text.split_whitespace().map(move |word| Word {
                text: word.to_owned(),
                page: i + 1,
            })
        })
        .collect();

    if words.is_empty() {
        return Err(Error::NoText {
            name: input.name.to_owned(),
        });
    }
    Ok(words)
}

fn extract_pages(input: &Input) -> Result<Vec<String>, Error> {
    let fail = |message: String| Error::parse(input.name, Format::Pdf, message);

    thread::scope(|scope| {
        thread::Builder::new()
            .name(PDF_THREAD_NAME.to_owned())
            .stack_size(STACK_SIZE)
            .spawn_scoped(scope, || read_pages(input.bytes))
            .map_err(|err| fail(err.to_string()))?
            .join()
            .map_err(|_| fail("could not extract text".to_owned()))?
            .map_err(|err| fail(err.to_string()))
    })
}

fn read_pages(bytes: &[u8]) -> Result<Vec<String>, OutputError> {
    let mut doc = Document::load_mem(bytes)?;
    if doc.is_encrypted() {
        doc.decrypt("")?;
    }

    // The library's own per-page helper stops silently at the first bad page.
    doc.get_pages()
        .into_keys()
        .map(|page| {
            let mut text = String::new();
            output_doc_page(&doc, &mut PlainTextOutput::new(&mut text), page)?;
            Ok(text)
        })
        .collect()
}
