// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The two XML answers the backends read: S3's ListObjectsV2 result and WebDAV's PROPFIND multistatus. Elements
//! are matched by local name, so that namespace prefixes (`D:`, `d:`, none) do not matter.

use quick_xml::escape::unescape;
use quick_xml::events::Event;
use quick_xml::reader::Reader;

use super::StoreError;

/// Collects, for each element named `record`, the text of its children named in `fields`, in document order.
/// A field that appears more than once in a record keeps its first value.
pub(super) fn records(
    xml: &str,
    record: &str,
    fields: &[&str],
) -> Result<Vec<Vec<Option<String>>>, StoreError> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut current: Option<Vec<Option<String>>> = None;
    let mut field: Option<usize> = None;
    let mut text = RawText::default();
    loop {
        let event = next_event(&mut reader)?;
        if text.push(&event)? {
            continue;
        }
        // Any other event ends the text before it.
        let ended = text.take()?;
        if let (Some(rec), Some(i), Some(ended)) = (current.as_mut(), field, ended)
            && rec[i].is_none()
        {
            rec[i] = Some(ended);
        }
        match event {
            Event::Start(e) => {
                let name = local(e.name().as_ref());
                if name == record {
                    current = Some(vec![None; fields.len()]);
                } else if current.is_some() {
                    field = fields.iter().position(|f| *f == name);
                }
            }
            Event::Empty(e) => {
                // An empty element such as `<d:collection/>` counts as present with no text.
                let name = local(e.name().as_ref());
                if let (Some(rec), Some(i)) =
                    (current.as_mut(), fields.iter().position(|f| *f == name))
                    && rec[i].is_none()
                {
                    rec[i] = Some(String::new());
                }
            }
            Event::End(e) => {
                let name = local(e.name().as_ref());
                if name == record
                    && let Some(rec) = current.take()
                {
                    out.push(rec);
                }
                field = None;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// The text of the first element named `name`, anywhere in the document.
pub(super) fn first_text(xml: &str, name: &str) -> Result<Option<String>, StoreError> {
    let mut reader = Reader::from_str(xml);
    let mut inside = false;
    let mut text = RawText::default();
    loop {
        let event = next_event(&mut reader)?;
        if text.push(&event)? {
            continue;
        }
        let ended = text.take()?;
        if inside && ended.is_some() {
            return Ok(ended);
        }
        match event {
            Event::Start(e) => inside = local(e.name().as_ref()) == name,
            Event::End(_) => inside = false,
            Event::Eof => return Ok(None),
            _ => {}
        }
    }
}

fn next_event<'a>(reader: &mut Reader<&'a [u8]>) -> Result<Event<'a>, StoreError> {
    reader
        .read_event()
        .map_err(|e| StoreError::Other(format!("bad XML: {e}")))
}

/// The text between two tags, as it is written in the document. The reader hands over each
/// reference in it (`&amp;`, `&#38;`) as an event of its own, so the text is put together
/// first, and only the whole is trimmed and unescaped.
#[derive(Default)]
struct RawText(String);

impl RawText {
    /// Takes `event` in when it is a part of a text, and says whether it was.
    fn push(&mut self, event: &Event) -> Result<bool, StoreError> {
        let bad = |e| StoreError::Other(format!("bad XML text: {e}"));
        match event {
            Event::Text(part) => self.0.push_str(&part.decode().map_err(bad)?),
            Event::GeneralRef(name) => {
                self.0.push('&');
                self.0.push_str(&name.decode().map_err(bad)?);
                self.0.push(';');
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The text so far, leaving none; `None` when there is nothing but white space.
    fn take(&mut self) -> Result<Option<String>, StoreError> {
        let raw = std::mem::take(&mut self.0);
        let raw = raw.trim_matches([' ', '\t', '\r', '\n']);
        if raw.is_empty() {
            return Ok(None);
        }
        unescape(raw)
            .map(|text| Some(text.into_owned()))
            .map_err(|e| StoreError::Other(format!("bad XML text: {e}")))
    }
}

fn local(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    match name.rsplit_once(':') {
        Some((_, local)) => local.to_string(),
        None => name.into_owned(),
    }
}

#[cfg(test)]
#[path = "xml_tests.rs"]
mod tests;
