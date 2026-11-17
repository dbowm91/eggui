//! PPTX reference fill.
//!
//! Only existing slides are edited: a token map replaces literal text in
//! `<a:t>` runs. A run that contains a token is split into up to three runs
//! that carry the original `<a:rPr>`, so bold/colour/font of the placeholder is
//! kept. A token that spans several runs cannot be replaced without merging
//! their formatting, so it is reported as a warning and the deck is unchanged
//! for that token. Every other zip part is copied byte-for-byte.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::sync::atomic::AtomicBool;

use quick_xml::Reader as XmlReader;
use quick_xml::escape::{escape, unescape};
use quick_xml::events::Event;
use zip::ZipArchive;

use super::safety::{self, ContainerKind};
use super::spec::{SlideSpec, WriteRequest};
use super::{DocumentError, MAX_DOCUMENT_BYTES, cancelled};

/// Fill a reference deck. The reference was already inspected by the caller.
pub fn fill(
    request: &WriteRequest,
    reference: &[u8],
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Vec<String>), DocumentError> {
    let spec: &SlideSpec = request
        .slide_spec
        .as_ref()
        .ok_or_else(|| DocumentError::spec("pptx requires a slide spec."))?;
    if cancelled(cancel) {
        return Err(DocumentError::new(
            "document_cancelled",
            "The run was cancelled before the deck was filled.",
        ));
    }
    safety::inspect_reference(reference, "reference.pptx", ContainerKind::Pptx)?;
    let parts = slide_parts(reference)?;
    if parts.is_empty() {
        return Err(DocumentError::reference(
            "The reference deck has no slides.",
        ));
    }
    let mut replacements: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut warnings = Vec::new();
    for slide in &spec.slides {
        let index = slide.index as usize;
        let Some(part) = parts.get(index - 1) else {
            return Err(DocumentError::new(
                "document_slide_not_found",
                format!("The reference deck has no slide {}.", slide.index),
            ));
        };
        if cancelled(cancel) {
            return Err(DocumentError::new(
                "document_cancelled",
                "The run was cancelled while the deck was filled.",
            ));
        }
        let xml = read_entry(reference, part)?;
        let xml = std::str::from_utf8(&xml)
            .map_err(|_| DocumentError::reference("A slide part is not UTF-8 XML."))?;
        let Some(filled) = replace_tokens(xml, &slide.replace, &mut warnings)? else {
            continue;
        };
        replacements.insert(part.clone(), filled.into_bytes());
    }
    let bytes = rebuild(reference, &replacements)?;
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(DocumentError::too_large());
    }
    safety::inspect_output(&bytes, ContainerKind::Pptx)?;
    for part in replacements.keys() {
        let xml = read_entry(&bytes, part)?;
        let text = std::str::from_utf8(&xml)
            .map_err(|_| DocumentError::output("A filled slide part is not UTF-8."))?;
        well_formed(text)
            .map_err(|_| DocumentError::output("A filled slide part is not well-formed XML."))?;
    }
    if replacements.is_empty() {
        warnings.push("No requested token was present in the reference deck.".into());
    }
    Ok((bytes, warnings))
}

/// Presentation-order slide parts. The order comes from `p:sldIdLst`, not from
/// the file names, so a reordered deck fills the slide the owner sees.
fn slide_parts(bytes: &[u8]) -> Result<Vec<String>, DocumentError> {
    let presentation = read_entry(bytes, "ppt/presentation.xml")?;
    let presentation = std::str::from_utf8(&presentation)
        .map_err(|_| DocumentError::reference("The presentation part is not UTF-8."))?;
    let rels = read_entry(bytes, "ppt/_rels/presentation.xml.rels")?;
    let rels = std::str::from_utf8(&rels)
        .map_err(|_| DocumentError::reference("The presentation relationships are not UTF-8."))?;
    let targets = relationship_targets(rels)?;
    let mut order = Vec::new();
    let mut reader = XmlReader::from_str(presentation);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() != "sldId" {
                    continue;
                }
                let id = attribute(&element, "r:id").or_else(|| attribute(&element, "id"));
                let Some(id) = id else { continue };
                let Some(target) = targets.get(&id) else {
                    return Err(DocumentError::reference(
                        "The deck references a slide that is missing.",
                    ));
                };
                order.push(target.clone());
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err(DocumentError::reference(
                    "The presentation part is not valid XML.",
                ));
            }
        }
    }
    Ok(order)
}

fn relationship_targets(xml: &str) -> Result<BTreeMap<String, String>, DocumentError> {
    let mut targets = BTreeMap::new();
    let mut reader = XmlReader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() != "Relationship" {
                    continue;
                }
                let (Some(id), Some(target)) =
                    (attribute(&element, "Id"), attribute(&element, "Target"))
                else {
                    continue;
                };
                let target = target.trim().trim_start_matches('/');
                let target = if target.starts_with("ppt/") {
                    target.to_owned()
                } else {
                    format!("ppt/{target}")
                };
                targets.insert(id, target);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err(DocumentError::reference(
                    "A relationship part is not valid XML.",
                ));
            }
        }
    }
    Ok(targets)
}

/// Replace tokens in one slide. Returns `None` when no token matched, so an
/// untouched slide is not rewritten.
fn replace_tokens(
    xml: &str,
    tokens: &BTreeMap<String, String>,
    warnings: &mut Vec<String>,
) -> Result<Option<String>, DocumentError> {
    well_formed(xml).map_err(|_| DocumentError::reference("A slide part is not valid XML."))?;
    let mut output = String::with_capacity(xml.len());
    let mut cursor = 0usize;
    let mut changed = false;
    let paragraphs = paragraph_spans(xml);
    for (start, end) in paragraphs {
        let paragraph = &xml[start..end];
        let runs = run_spans(paragraph);
        let concatenated: String = runs.iter().map(|run| run.text.as_str()).collect::<String>();
        let mut replaced_runs = Vec::new();
        let mut paragraph_changed = false;
        for run in &runs {
            if !tokens.keys().any(|token| run.text.contains(token)) {
                continue;
            }
            if !run.simple {
                // A run with a break, field or other child cannot be split
                // without dropping that child; keep it and report the loss.
                for token in tokens.keys().filter(|token| run.text.contains(*token)) {
                    let warning = format!(
                        "token_in_complex_run: {token} is in a run with other content and was not replaced"
                    );
                    let warning: String = warning.chars().take(200).collect();
                    if !warnings.contains(&warning) {
                        warnings.push(warning);
                    }
                }
                continue;
            }
            let rebuilt = rebuild_run(run, tokens);
            paragraph_changed = true;
            replaced_runs.push((run.start, run.end, rebuilt));
        }
        // Tokens that exist in the paragraph but not inside one run are split
        // across runs. Replacing them would require merging formatting, so the
        // original runs are kept and the loss is reported.
        for token in tokens.keys() {
            if concatenated.contains(token) && !runs.iter().any(|run| run.text.contains(token)) {
                let warning = format!(
                    "token_split_across_runs: {token} spans more than one run on a slide and was not replaced"
                );
                let warning: String = warning.chars().take(200).collect();
                if !warnings.contains(&warning) {
                    warnings.push(warning);
                }
            }
        }
        if !paragraph_changed {
            continue;
        }
        output.push_str(&xml[cursor..start]);
        let mut rebuilt = String::with_capacity(paragraph.len());
        let mut run_cursor = 0usize;
        for (run_start, run_end, replacement) in replaced_runs {
            rebuilt.push_str(&paragraph[run_cursor..run_start]);
            rebuilt.push_str(&replacement);
            run_cursor = run_end;
        }
        rebuilt.push_str(&paragraph[run_cursor..]);
        output.push_str(&rebuilt);
        cursor = end;
        changed = true;
    }
    if !changed {
        for token in tokens.keys() {
            let warning = format!("token_not_found: {token} was not present in the selected slide");
            let warning: String = warning.chars().take(200).collect();
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
        return Ok(None);
    }
    output.push_str(&xml[cursor..]);
    Ok(Some(output))
}

struct Run<'a> {
    start: usize,
    end: usize,
    /// The raw `<a:rPr>...</a:rPr>` (or empty).
    properties: &'a str,
    text: String,
    /// True when the run contains nothing but `rPr` and one `a:t`.
    simple: bool,
}

/// Top-level `<a:p>` spans. Paragraphs never nest in PresentationML.
fn paragraph_spans(xml: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    while let Some(start) = xml[cursor..].find("<a:p") {
        let start = cursor + start;
        let Some(open_end) = xml[start..].find('>') else {
            break;
        };
        let body_start = start + open_end + 1;
        let Some(close) = xml[body_start..].find("</a:p>") else {
            break;
        };
        let end = body_start + close + "</a:p>".len();
        spans.push((start, end));
        cursor = end;
    }
    spans
}

fn run_spans(paragraph: &str) -> Vec<Run<'_>> {
    let mut runs = Vec::new();
    let mut cursor = 0usize;
    while let Some(start) = paragraph[cursor..].find("<a:r") {
        let start = cursor + start;
        if !paragraph[start..].starts_with("<a:r>") && !paragraph[start..].starts_with("<a:r ") {
            cursor = start + 4;
            continue;
        }
        let Some(open_end) = paragraph[start..].find('>') else {
            break;
        };
        let body_start = start + open_end + 1;
        let Some(close) = paragraph[body_start..].find("</a:r>") else {
            break;
        };
        let body_end = body_start + close;
        let end = body_end + "</a:r>".len();
        let body = &paragraph[body_start..body_end];
        let properties = element_raw(body, "<a:rPr", "</a:rPr>").unwrap_or("");
        let text_inner = element_inner(body, "<a:t", "</a:t>");
        let simple = is_simple_run(body);
        let text = text_inner
            .map(|inner| {
                unescape(inner)
                    .map(|value| value.into_owned())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        runs.push(Run {
            start,
            end,
            properties,
            text,
            simple,
        });
        cursor = end;
    }
    runs
}

fn is_simple_run(body: &str) -> bool {
    let without_properties = remove_element(body, "<a:rPr", "</a:rPr>");
    let without_text = remove_element(&without_properties, "<a:t", "</a:t>");
    without_text.trim().is_empty()
}

fn remove_element(body: &str, open: &str, close: &str) -> String {
    match element_raw(body, open, close) {
        Some(element) => {
            let start = body.find(open).unwrap_or(0);
            let end = start + element.len();
            format!("{}{}", &body[..start], &body[end..])
        }
        None => body.to_owned(),
    }
}

fn rebuild_run(run: &Run<'_>, tokens: &BTreeMap<String, String>) -> String {
    let mut segments: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut cursor = 0usize;
    while cursor < run.text.len() {
        let rest = &run.text[cursor..];
        let next = tokens
            .iter()
            .filter_map(|(token, replacement)| {
                rest.starts_with(token)
                    .then_some((token.len(), replacement))
            })
            .max_by_key(|(length, _)| *length);
        match next {
            Some((length, replacement)) => {
                if !text.is_empty() {
                    segments.push(std::mem::take(&mut text));
                }
                segments.push(replacement.clone());
                cursor += length;
            }
            None => {
                let character = rest.chars().next().unwrap_or_default();
                text.push(character);
                cursor += character.len_utf8();
            }
        }
    }
    if !text.is_empty() {
        segments.push(text);
    }
    if segments.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for segment in segments {
        out.push_str("<a:r>");
        out.push_str(run.properties);
        out.push_str("<a:t xml:space=\"preserve\">");
        out.push_str(&escape(segment));
        out.push_str("</a:t></a:r>");
    }
    out
}

/// The raw element including its tags. A self-closing element is returned
/// through its `/>`; an element with children through its closing tag.
fn element_raw<'a>(body: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = body.find(open)?;
    let open_end = body[start..].find('>')? + start;
    if body[start..=open_end].ends_with("/>") {
        return Some(&body[start..=open_end]);
    }
    let close_start = body[open_end + 1..].find(close)? + open_end + 1;
    Some(&body[start..close_start + close.len()])
}

fn element_inner<'a>(body: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = body.find(open)?;
    let open_end = body[start..].find('>')? + start;
    if body[start..=open_end].ends_with("/>") {
        return None;
    }
    let inner_start = open_end + 1;
    let inner_end = body[inner_start..].find(close)? + inner_start;
    Some(&body[inner_start..inner_end])
}

fn well_formed(xml: &str) -> Result<(), ()> {
    let mut reader = XmlReader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(_) => return Err(()),
        }
    }
}

fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.as_ref() == name)
        .and_then(|attribute| {
            attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
        })
        .map(|value| value.into_owned())
}

fn read_entry(bytes: &[u8], name: &str) -> Result<Vec<u8>, DocumentError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| DocumentError::reference("The deck is not a valid OOXML container."))?;
    let mut entry = archive
        .by_name(name)
        .map_err(|_| DocumentError::reference("A required deck part is missing."))?;
    let mut out = Vec::new();
    entry
        .by_ref()
        .take(safety::MAX_REFERENCE_BYTES as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| DocumentError::reference("A deck part could not be read."))?;
    Ok(out)
}

/// Copy every part, replacing only the slide parts that changed.
fn rebuild(
    bytes: &[u8],
    replacements: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, DocumentError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| DocumentError::reference("The deck is not a valid OOXML container."))?;
    let mut written = BTreeSet::new();
    let mut buffer = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|_| DocumentError::reference("A deck part could not be read."))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .name()
                .map_err(|_| DocumentError::reference("A deck part name is not valid UTF-8."))?
                .to_string();
            let body = if let Some(replacement) = replacements.get(&name) {
                written.insert(name.clone());
                replacement.clone()
            } else {
                let mut body = Vec::new();
                entry
                    .by_ref()
                    .take(safety::MAX_REFERENCE_BYTES as u64 + 1)
                    .read_to_end(&mut body)
                    .map_err(|_| DocumentError::reference("A deck part could not be read."))?;
                body
            };
            writer
                .start_file(name, options)
                .map_err(|_| DocumentError::output("The filled deck could not be written."))?;
            writer
                .write_all(&body)
                .map_err(|_| DocumentError::output("The filled deck could not be written."))?;
        }
        writer
            .finish()
            .map_err(|_| DocumentError::output("The filled deck could not be written."))?;
    }
    if written.len() != replacements.len() {
        return Err(DocumentError::reference(
            "A slide part named by the presentation is missing.",
        ));
    }
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::spec::{WriteRequest, parse_write};
    use std::io::Read;

    fn deck() -> Vec<u8> {
        let mut buffer = Vec::new();
        {
            let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let entries: Vec<(&str, &[u8])> = vec![
                (
                    "[Content_Types].xml",
                    br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/></Types>"#,
                ),
                (
                    "ppt/presentation.xml",
                    br#"<?xml version="1.0" encoding="UTF-8"?><p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="1" r:id="rId2"/></p:sldIdLst></p:presentation>"#,
                ),
                (
                    "ppt/_rels/presentation.xml.rels",
                    br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="slide" Target="slides/slide1.xml"/></Relationships>"#,
                ),
                ("ppt/slides/slide1.xml", SLIDE.as_bytes()),
            ];
            for (name, body) in entries {
                writer.start_file(name, options).unwrap();
                writer.write_all(body).unwrap();
            }
            writer.finish().unwrap();
        }
        buffer
    }

    fn fill_request(index: u64, token: &str, value: &str) -> WriteRequest {
        let arguments = serde_json::json!({
            "format": "pptx",
            "title": "Deck",
            "reference_attachment_id": "ref",
            "spec": { "slides": [{ "index": index, "replace": { token: value } }] }
        });
        parse_write(arguments.as_object().unwrap()).unwrap()
    }

    fn entry(bytes: &[u8], name: &str) -> String {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    #[test]
    fn a_reference_deck_is_filled_and_unrelated_parts_are_copied() {
        let reference = deck();
        let request = fill_request(1, "{{title}}", "Q3 review");
        let (filled, warnings) = fill(&request, &reference, &AtomicBool::new(false)).unwrap();
        assert!(warnings.is_empty());
        assert!(entry(&filled, "ppt/slides/slide1.xml").contains("Q3 review"));
        assert_eq!(
            entry(&filled, "ppt/presentation.xml"),
            entry(&reference, "ppt/presentation.xml")
        );
        assert_eq!(
            entry(&filled, "ppt/_rels/presentation.xml.rels"),
            entry(&reference, "ppt/_rels/presentation.xml.rels")
        );
        assert!(filled.len() < crate::documents::MAX_DOCUMENT_BYTES);
    }

    #[test]
    fn a_missing_slide_index_is_refused_and_a_missing_token_warns() {
        let reference = deck();
        let request = fill_request(7, "{{title}}", "x");
        assert_eq!(
            fill(&request, &reference, &AtomicBool::new(false))
                .unwrap_err()
                .code,
            "document_slide_not_found"
        );
        let request = fill_request(1, "{{absent}}", "x");
        let (_, warnings) = fill(&request, &reference, &AtomicBool::new(false)).unwrap();
        assert!(
            warnings
                .iter()
                .any(|warning| warning.starts_with("token_not_found"))
        );
    }

    const SLIDE: &str = r#"<?xml version="1.0" encoding="UTF-8"?><p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:rPr b="1"/><a:t>{{title}}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;

    #[test]
    fn a_token_is_replaced_and_the_run_properties_are_kept() {
        let mut tokens = BTreeMap::new();
        tokens.insert("{{title}}".to_owned(), "Quarterly report".to_owned());
        let mut warnings = Vec::new();
        let out = replace_tokens(SLIDE, &tokens, &mut warnings)
            .unwrap()
            .unwrap();
        assert!(out.contains("<a:rPr b=\"1\"/>"));
        assert!(out.contains("Quarterly report"));
        assert!(!out.contains("{{title}}"));
        assert!(warnings.is_empty());
    }

    #[test]
    fn surrounding_text_is_split_into_runs_with_the_same_formatting() {
        let xml = SLIDE.replace(
            "<a:t>{{title}}</a:t>",
            "<a:t>Report: {{title}} (final)</a:t>",
        );
        let mut tokens = BTreeMap::new();
        tokens.insert("{{title}}".to_owned(), "Q3".to_owned());
        let mut warnings = Vec::new();
        let out = replace_tokens(&xml, &tokens, &mut warnings)
            .unwrap()
            .unwrap();
        assert_eq!(out.matches("<a:rPr b=\"1\"/>").count(), 3);
        assert!(out.contains("Report: "));
        assert!(out.contains("Q3"));
        assert!(out.contains(" (final)"));
    }

    #[test]
    fn a_missing_token_is_a_warning_not_an_error() {
        let mut tokens = BTreeMap::new();
        tokens.insert("{{missing}}".to_owned(), "x".to_owned());
        let mut warnings = Vec::new();
        assert!(
            replace_tokens(SLIDE, &tokens, &mut warnings)
                .unwrap()
                .is_none()
        );
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("token_not_found:"));
    }
}
