//! The server's XML, read as hostile: no DOCTYPE and so no entity but the five of XML itself,
//! bounded depth, elements and text, UTF-8 only. Elements go by their local name, since servers
//! differ in the namespace.

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;

use crate::errors::bad_answer;
use crate::types::Failure;

/// S3's answers nest four deep.
const MAX_DEPTH: usize = 16;
/// A page has 1000 keys with a dozen elements each.
const MAX_ELEMENTS: usize = 100_000;
/// The longest text of one element: a key of 1024 bytes, each written as `%XX`, is 3072.
const MAX_TEXT: usize = 8192;

/// Calls `each` at the end of every element with the names from the root down to it and the text
/// directly in it (after its last child).
pub(crate) fn walk(
    body: &[u8],
    mut each: impl FnMut(&[String], &str) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let mut reader = Reader::from_str(text_of(body)?);
    let mut open: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut elements = 0_usize;
    loop {
        match reader.read_event().map_err(|_| bad_answer())? {
            Event::Start(start) => {
                elements += 1;
                if open.len() == MAX_DEPTH || elements > MAX_ELEMENTS {
                    return Err(bad_answer());
                }
                open.push(start.local_name().into_inner().to_owned());
                text.clear();
            }
            Event::Empty(start) => {
                elements += 1;
                if elements > MAX_ELEMENTS {
                    return Err(bad_answer());
                }
                open.push(start.local_name().into_inner().to_owned());
                each(&open, "")?;
                open.pop();
                text.clear();
            }
            Event::End(_) => {
                each(&open, &text)?;
                open.pop();
                text.clear();
            }
            Event::Text(more) => text.push_str(&more.xml10_content()),
            Event::CData(more) => text.push_str(&more.into_inner()),
            Event::GeneralRef(reference) => {
                if reference.is_char_ref() {
                    let character = reference.resolve_char_ref().ok().flatten();
                    text.push(character.ok_or_else(bad_answer)?);
                } else {
                    text.push_str(resolve_predefined_entity(&reference).ok_or_else(bad_answer)?);
                }
            }
            Event::DocType(_) => return Err(bad_answer()),
            Event::Eof => break,
            _ => {}
        }
        if text.len() > MAX_TEXT {
            return Err(bad_answer());
        }
    }
    if elements == 0 || !open.is_empty() {
        return Err(bad_answer());
    }
    Ok(())
}

/// The name of the outermost element; `None` when `body` is no XML.
pub(crate) fn root(body: &[u8]) -> Option<String> {
    let mut reader = Reader::from_str(text_of(body).ok()?);
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) | Event::Empty(start) => {
                return Some(start.local_name().into_inner().to_owned());
            }
            Event::DocType(_) | Event::Eof => return None,
            _ => {}
        }
    }
}

/// A server that keeps a connection open while it works sends blanks before the XML.
fn text_of(body: &[u8]) -> Result<&str, Failure> {
    let text = std::str::from_utf8(body).map_err(|_| bad_answer())?;
    Ok(text.trim_start_matches(|c: char| c == '\u{feff}' || c.is_ascii_whitespace()))
}

/// `text` as the contents of an element.
pub(crate) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
#[path = "xml_tests.rs"]
mod tests;
