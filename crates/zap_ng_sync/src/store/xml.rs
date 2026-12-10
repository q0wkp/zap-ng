// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The two XML answers the backends read: S3's ListObjectsV2 result and WebDAV's PROPFIND multistatus. Elements
//! are matched by local name, so that namespace prefixes (`D:`, `d:`, none) do not matter.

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
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    let mut current: Option<Vec<Option<String>>> = None;
    let mut field: Option<usize> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local(e.name().as_ref());
                if name == record {
                    current = Some(vec![None; fields.len()]);
                } else if current.is_some() {
                    field = fields.iter().position(|f| *f == name);
                }
            }
            Ok(Event::Empty(e)) => {
                // An empty element such as `<d:collection/>` counts as present with no text.
                let name = local(e.name().as_ref());
                if let (Some(rec), Some(i)) =
                    (current.as_mut(), fields.iter().position(|f| *f == name))
                    && rec[i].is_none()
                {
                    rec[i] = Some(String::new());
                }
            }
            Ok(Event::Text(t)) => {
                if let (Some(rec), Some(i)) = (current.as_mut(), field)
                    && rec[i].is_none()
                {
                    let text = t
                        .unescape()
                        .map_err(|e| StoreError::Other(format!("bad XML text: {e}")))?;
                    rec[i] = Some(text.into_owned());
                }
            }
            Ok(Event::End(e)) => {
                let name = local(e.name().as_ref());
                if name == record
                    && let Some(rec) = current.take()
                {
                    out.push(rec);
                }
                field = None;
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(StoreError::Other(format!("bad XML: {e}"))),
        }
    }
    Ok(out)
}

/// The text of the first element named `name`, anywhere in the document.
pub(super) fn first_text(xml: &str, name: &str) -> Result<Option<String>, StoreError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut inside = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => inside = local(e.name().as_ref()) == name,
            Ok(Event::Text(t)) if inside => {
                return t
                    .unescape()
                    .map(|t| Some(t.into_owned()))
                    .map_err(|e| StoreError::Other(format!("bad XML text: {e}")));
            }
            Ok(Event::End(_)) => inside = false,
            Ok(Event::Eof) => return Ok(None),
            Ok(_) => {}
            Err(e) => return Err(StoreError::Other(format!("bad XML: {e}"))),
        }
    }
}

fn local(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    match name.rsplit_once(':') {
        Some((_, local)) => local.to_string(),
        None => name.into_owned(),
    }
}
