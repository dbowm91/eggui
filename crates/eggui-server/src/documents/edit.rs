//! Preservation-first DOCX and XLSX editing.
//!
//! A DOCX edit goes through `docrs`: only the parts an operation touched are
//! patched, every other part keeps its original bytes. An XLSX edit rewrites
//! exactly one worksheet part and copies every other zip part unchanged. The
//! original attachment is never mutated; the caller stores a new attachment.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::sync::atomic::AtomicBool;

use calamine::Reader;
use docrs::anchor::BlockTarget;
use docrs::blocks::{RichBlock, RichParagraph, TextRun};
use docrs::{Document, FindOptions, RefusalKind, ReplaceAllOptions, ReplaceOptions};
use quick_xml::Writer;
use quick_xml::escape::escape;
use quick_xml::events::{BytesEnd, BytesStart, Event};
use zip::ZipArchive;

use super::docx;
use super::safety::{self, ContainerKind};
use super::spec::{CellValue, EditOperation, EditRequest, cell_name, parse_cell_reference};
use super::{DocumentError, DocumentFormat, MAX_DOCUMENT_BYTES, cancelled};

/// Apply an edit and return the new bytes plus bounded change descriptions.
pub fn edit(
    format: DocumentFormat,
    bytes: &[u8],
    request: &EditRequest,
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Vec<String>), DocumentError> {
    if cancelled(cancel) {
        return Err(DocumentError::new(
            "document_cancelled",
            "The run was cancelled before the edit began.",
        ));
    }
    match format {
        DocumentFormat::Docx => edit_docx(bytes, request, cancel),
        DocumentFormat::Xlsx => edit_xlsx(bytes, request, cancel),
        DocumentFormat::Pptx => Err(DocumentError::new(
            "document_edit_unsupported",
            "PPTX editing is not available in this milestone.",
        )),
        DocumentFormat::Md => Err(DocumentError::new(
            "document_edit_unsupported",
            "Markdown editing is not available; rewrite the Markdown instead.",
        )),
    }
}

fn edit_docx(
    bytes: &[u8],
    request: &EditRequest,
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Vec<String>), DocumentError> {
    safety::inspect_reference(bytes, "document.docx", ContainerKind::Docx)?;
    let mut document = Document::open_bytes(bytes, &docx::limits()).map_err(|error| {
        DocumentError::reference(format!(
            "The document is not an editable DOCX ({}).",
            error.redacted_message()
        ))
    })?;
    let mut changes = Vec::new();
    for operation in &request.operations {
        if cancelled(cancel) {
            return Err(DocumentError::new(
                "document_cancelled",
                "The run was cancelled while the document was edited.",
            ));
        }
        match operation {
            EditOperation::ReplaceText {
                old,
                new,
                replace_all,
            } => {
                let changed = if *replace_all {
                    let report = document
                        .replace_all(old, new, &ReplaceAllOptions::default())
                        .map_err(|error| map_edit_error(error, old))?;
                    report.replaced_count
                } else {
                    let span = document
                        .find_one(old, &FindOptions::default())
                        .map_err(|error| map_edit_error(error, old))?;
                    if document
                        .find_text(old, &FindOptions::default())
                        .map_err(|error| map_edit_error(error, old))?
                        .len()
                        > 1
                    {
                        return Err(ambiguous());
                    }
                    document
                        .replace(&span, new, &ReplaceOptions::default())
                        .map_err(|error| map_edit_error(error, old))?
                        .changed as usize
                };
                if changed == 0 {
                    return Err(no_match());
                }
                changes.push(format!("Replaced {changed} occurrence(s) of a text match."));
            }
            EditOperation::InsertParagraphAfter { anchor, text } => {
                let span = document
                    .find_one(anchor, &FindOptions::default())
                    .map_err(|error| map_edit_error(error, anchor))?;
                if document
                    .find_text(anchor, &FindOptions::default())
                    .map_err(|error| map_edit_error(error, anchor))?
                    .len()
                    > 1
                {
                    return Err(ambiguous());
                }
                document
                    .insert_blocks_after(
                        BlockTarget::Span(&span),
                        &[RichBlock::Paragraph(RichParagraph {
                            runs: vec![TextRun {
                                text: text.clone(),
                                bold: false,
                                italic: false,
                            }],
                            style: None,
                        })],
                        false,
                        None,
                        None,
                    )
                    .map_err(|error| map_edit_error(error, anchor))?;
                changes.push("Inserted one paragraph after the anchor.".into());
            }
            EditOperation::SetTableCell {
                table: table_index,
                row,
                column,
                text,
            } => {
                let tables = document.tables().map_err(|_| {
                    DocumentError::new("edit_no_match", "The document has no readable tables.")
                })?;
                let Some(table) = tables.get(table_index - 1) else {
                    return Err(DocumentError::new(
                        "edit_no_match",
                        "The requested table does not exist.",
                    ));
                };
                let cell = table
                    .cell(&document, *row, *column)
                    .map_err(|error| map_edit_error(error, text))?;
                cell.set_text(&mut document, text)
                    .map_err(|error| map_edit_error(error, text))?;
                changes.push(format!(
                    "Set table {} cell ({}, {}).",
                    table_index + 1,
                    row + 1,
                    column + 1
                ));
            }
            _ => {
                return Err(DocumentError::new(
                    "edit_operation_invalid",
                    "That operation only applies to XLSX.",
                ));
            }
        }
    }
    let (bytes, _) = document.patch_bytes().map_err(map_output_error)?;
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(DocumentError::too_large());
    }
    safety::inspect_output(&bytes, ContainerKind::Docx)?;
    Document::open_bytes(&bytes, &docx::limits()).map_err(map_output_error)?;
    Ok((bytes, changes))
}

fn edit_xlsx(
    bytes: &[u8],
    request: &EditRequest,
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Vec<String>), DocumentError> {
    safety::inspect_reference(bytes, "document.xlsx", ContainerKind::Xlsx)?;
    let parts = workbook_sheet_parts(bytes)?;
    // Later operations win for the same cell; operation order is preserved in
    // the change list but the sheet is rewritten once.
    let mut updates: BTreeMap<String, BTreeMap<(u32, u32), CellValue>> = BTreeMap::new();
    let mut changes = Vec::new();
    for operation in &request.operations {
        if cancelled(cancel) {
            return Err(DocumentError::new(
                "document_cancelled",
                "The run was cancelled while the workbook was edited.",
            ));
        }
        match operation {
            EditOperation::SetCell { sheet, cell, value } => {
                if !parts.contains_key(sheet) {
                    return Err(DocumentError::new(
                        "edit_no_match",
                        "The requested sheet does not exist.",
                    ));
                }
                let (column, row) = parse_cell_reference(cell).ok_or_else(|| {
                    DocumentError::new("edit_operation_invalid", "cell is not A1.")
                })?;
                ensure_bounds(column, row)?;
                updates
                    .entry(sheet.clone())
                    .or_default()
                    .insert((column, row), value.clone());
                changes.push(format!("Set {sheet}!{cell}."));
            }
            EditOperation::SetRange { sheet, start, rows } => {
                if !parts.contains_key(sheet) {
                    return Err(DocumentError::new(
                        "edit_no_match",
                        "The requested sheet does not exist.",
                    ));
                }
                let (start_column, start_row) = parse_cell_reference(start).ok_or_else(|| {
                    DocumentError::new("edit_operation_invalid", "start is not A1.")
                })?;
                for (row_offset, values) in rows.iter().enumerate() {
                    for (column_offset, value) in values.iter().enumerate() {
                        let column = start_column + column_offset as u32;
                        let row = start_row + row_offset as u32;
                        ensure_bounds(column, row)?;
                        updates
                            .entry(sheet.clone())
                            .or_default()
                            .insert((column, row), value.clone());
                    }
                }
                changes.push(format!(
                    "Set {sheet}!{start} through {} cell(s).",
                    rows.iter().map(Vec::len).sum::<usize>()
                ));
            }
            _ => {
                return Err(DocumentError::new(
                    "edit_operation_invalid",
                    "That operation only applies to DOCX.",
                ));
            }
        }
    }
    let mut replacements = BTreeMap::new();
    for (sheet, cells) in updates {
        let part = parts.get(&sheet).ok_or_else(|| {
            DocumentError::new("edit_no_match", "The requested sheet does not exist.")
        })?;
        let xml = read_entry(bytes, part)?;
        let xml = std::str::from_utf8(&xml)
            .map_err(|_| DocumentError::reference("A worksheet part is not UTF-8 XML."))?;
        let rewritten = rewrite_sheet(xml, &cells)?;
        replacements.insert(part.clone(), rewritten.into_bytes());
    }
    let bytes = rebuild(bytes, &replacements)?;
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(DocumentError::too_large());
    }
    safety::inspect_output(&bytes, ContainerKind::Xlsx)?;
    let check = calamine::Xlsx::new(Cursor::new(&bytes))
        .map_err(|_| DocumentError::output("The edited XLSX could not be re-opened."))?;
    let names = check.sheet_names();
    for sheet in replacements
        .keys()
        .filter_map(|part| sheet_name_for_part(&parts, part))
    {
        if !names.iter().any(|name| name == sheet) {
            return Err(DocumentError::output("The edited XLSX lost a sheet."));
        }
    }
    Ok((bytes, changes))
}

fn ensure_bounds(column: u32, row: u32) -> Result<(), DocumentError> {
    if column == 0
        || row == 0
        || column as usize > super::spec::MAX_SHEET_COLUMNS
        || row as usize > super::spec::MAX_SHEET_ROWS
    {
        return Err(DocumentError::new(
            "edit_operation_invalid",
            "The cell is outside the 1,000 × 64 sheet bounds.",
        ));
    }
    Ok(())
}

fn sheet_name_for_part<'a>(parts: &'a BTreeMap<String, String>, part: &str) -> Option<&'a String> {
    parts
        .iter()
        .find(|(_, value)| value.as_str() == part)
        .map(|(name, _)| name)
}

fn ambiguous() -> DocumentError {
    DocumentError::new(
        "edit_ambiguous",
        "The text occurs more than once. Use replace_all, or include more surrounding text.",
    )
}

fn no_match() -> DocumentError {
    DocumentError::new("edit_no_match", "The text was not found in the document.")
}

fn map_edit_error(error: docrs::Error, _needle: &str) -> DocumentError {
    if error.refusal_kind() == Some(RefusalKind::AmbiguousTarget) {
        return ambiguous();
    }
    if error.refusal_kind() == Some(RefusalKind::TargetNotFound) {
        return no_match();
    }
    match error.kind() {
        docrs::ErrorKind::ResourceLimit => DocumentError::too_large(),
        docrs::ErrorKind::InvalidArgument => DocumentError::new(
            "edit_operation_invalid",
            format!("The edit was refused ({}).", error.redacted_message()),
        ),
        _ => DocumentError::new(
            "document_edit_failed",
            format!(
                "The edit could not be applied ({}).",
                error.redacted_message()
            ),
        ),
    }
}

fn map_output_error(error: docrs::Error) -> DocumentError {
    match error.kind() {
        docrs::ErrorKind::ResourceLimit => DocumentError::too_large(),
        _ => DocumentError::output(format!(
            "The edited DOCX could not be validated ({}).",
            error.redacted_message()
        )),
    }
}

// ---------------------------------------------------------------------------
// XLSX parts
// ---------------------------------------------------------------------------

/// Map each sheet name to its worksheet part. The workbook's rels are the
/// authority; a sheet without a part is refused rather than guessed.
fn workbook_sheet_parts(bytes: &[u8]) -> Result<BTreeMap<String, String>, DocumentError> {
    let workbook = read_entry(bytes, "xl/workbook.xml")?;
    let workbook = std::str::from_utf8(&workbook)
        .map_err(|_| DocumentError::reference("The workbook part is not UTF-8."))?;
    let rels = read_entry(bytes, "xl/_rels/workbook.xml.rels")?;
    let rels = std::str::from_utf8(&rels)
        .map_err(|_| DocumentError::reference("The workbook relationships are not UTF-8."))?;
    let targets = relationship_targets(rels)?;
    let mut sheets = BTreeMap::new();
    let mut reader = quick_xml::Reader::from_str(workbook);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() != "sheet" {
                    continue;
                }
                let (Some(name), Some(id)) = (
                    xml_attribute(&element, "name"),
                    xml_attribute(&element, "r:id").or_else(|| xml_attribute(&element, "id")),
                ) else {
                    continue;
                };
                let Some(target) = targets.get(&id) else {
                    return Err(DocumentError::reference(
                        "The workbook references a missing worksheet.",
                    ));
                };
                sheets.insert(name, target.clone());
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err(DocumentError::reference(
                    "The workbook part is not valid XML.",
                ));
            }
        }
    }
    if sheets.is_empty() {
        return Err(DocumentError::reference("The workbook has no worksheets."));
    }
    Ok(sheets)
}

fn relationship_targets(xml: &str) -> Result<BTreeMap<String, String>, DocumentError> {
    let mut targets = BTreeMap::new();
    let mut reader = quick_xml::Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() != "Relationship" {
                    continue;
                }
                let (Some(id), Some(target)) = (
                    xml_attribute(&element, "Id"),
                    xml_attribute(&element, "Target"),
                ) else {
                    continue;
                };
                let target = target.trim().trim_start_matches('/');
                let target = if target.starts_with("xl/") {
                    target.to_owned()
                } else {
                    format!("xl/{target}")
                };
                targets.insert(id, target);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                return Err(DocumentError::reference(
                    "A workbook relationship part is not valid XML.",
                ));
            }
        }
    }
    Ok(targets)
}

fn xml_attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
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
        .map_err(|_| DocumentError::reference("The workbook is not a valid OOXML container."))?;
    let mut entry = archive
        .by_name(name)
        .map_err(|_| DocumentError::reference("A required workbook part is missing."))?;
    let mut out = Vec::new();
    entry
        .by_ref()
        .take(safety::MAX_REFERENCE_BYTES as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| DocumentError::reference("A workbook part could not be read."))?;
    Ok(out)
}

// ---------------------------------------------------------------------------
// Worksheet rewrite
// ---------------------------------------------------------------------------

/// Rewrite one worksheet's `sheetData`. Every event outside that element is
/// preserved exactly; inside it, rows are kept in order and cells are written
/// in ascending column order. An untouched cell's events are copied verbatim.
fn rewrite_sheet(
    xml: &str,
    updates: &BTreeMap<(u32, u32), CellValue>,
) -> Result<String, DocumentError> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut events: Vec<Event<'static>> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(event) => events.push(event.into_owned()),
            Err(_) => {
                return Err(DocumentError::reference(
                    "A worksheet part is not valid XML.",
                ));
            }
        }
    }
    let Some((data_start, data_end)) = sheet_data_span(&events) else {
        return Err(DocumentError::reference("The worksheet has no sheetData."));
    };
    let mut rows: BTreeMap<u32, Vec<Event<'static>>> = BTreeMap::new();
    let mut current: Option<(u32, Vec<Event<'static>>)> = None;
    for event in &events[data_start + 1..data_end] {
        match event {
            Event::Start(start) if start.local_name().as_ref() == "row" => {
                let row = xml_attribute(start, "r")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or((rows.len() as u32) + 1);
                current = Some((row, vec![event.clone()]));
            }
            Event::End(end) if end.local_name().as_ref() == "row" => {
                if let Some((row, mut chunk)) = current.take() {
                    chunk.push(event.clone());
                    rows.insert(row, chunk);
                }
            }
            Event::Empty(start) if start.local_name().as_ref() == "row" => {
                let row = xml_attribute(start, "r")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or((rows.len() as u32) + 1);
                rows.insert(
                    row,
                    vec![
                        Event::Start(row_start(row)),
                        Event::End(BytesEnd::new("row")),
                    ],
                );
            }
            _ => {
                if let Some((_, chunk)) = current.as_mut() {
                    chunk.push(event.clone());
                }
            }
        }
    }
    let mut by_row: BTreeMap<u32, BTreeMap<u32, CellValue>> = BTreeMap::new();
    for ((column, row), value) in updates {
        by_row
            .entry(*row)
            .or_default()
            .insert(*column, value.clone());
    }
    for (row, cells) in &by_row {
        let events = rows.entry(*row).or_insert_with(|| {
            vec![
                Event::Start(row_start(*row)),
                Event::End(BytesEnd::new("row")),
            ]
        });
        *events = rewrite_row(*row, std::mem::take(events), cells);
    }
    let mut out = Writer::new(Vec::new());
    for event in &events[..=data_start] {
        out.write_event(event.clone())
            .map_err(|_| DocumentError::output("The worksheet could not be rewritten."))?;
    }
    for events in rows.into_values() {
        for event in events {
            out.write_event(event)
                .map_err(|_| DocumentError::output("The worksheet could not be rewritten."))?;
        }
    }
    for event in &events[data_end..] {
        out.write_event(event.clone())
            .map_err(|_| DocumentError::output("The worksheet could not be rewritten."))?;
    }
    String::from_utf8(out.into_inner())
        .map_err(|_| DocumentError::output("The worksheet is not UTF-8."))
}

fn sheet_data_span(events: &[Event<'static>]) -> Option<(usize, usize)> {
    let start = events.iter().position(|event| {
        matches!(event, Event::Start(element) if element.local_name().as_ref() == "sheetData")
    })?;
    let end = events.iter().rposition(|event| {
        matches!(event, Event::End(element) if element.local_name().as_ref() == "sheetData")
    })?;
    (end > start).then_some((start, end))
}

fn row_start(row: u32) -> BytesStart<'static> {
    let xml = format!("<row r=\"{row}\">");
    match parse_fragment(&xml).into_iter().next() {
        Some(Event::Start(start)) => start,
        _ => BytesStart::new("row"),
    }
}

struct CellChunk {
    column: Option<u32>,
    events: Vec<Event<'static>>,
}

/// Rewrite the cells of one row. Existing cells keep their events (including
/// their `s` style); updated cells are rebuilt with the same style.
fn rewrite_row(
    row: u32,
    events: Vec<Event<'static>>,
    cells: &BTreeMap<u32, CellValue>,
) -> Vec<Event<'static>> {
    let mut opening: Option<Event<'static>> = None;
    let mut closing = Event::End(BytesEnd::new("row"));
    let mut body_start = 0usize;
    let mut body_end = events.len();
    if let Some(first) = events.first() {
        match first {
            Event::Start(_start) => {
                opening = Some(first.clone());
                body_start = 1;
            }
            Event::Empty(_) => {
                opening = Some(Event::Start(row_start(row)));
                body_start = 1;
            }
            _ => {}
        }
    }
    if let Some(last) = events.last()
        && matches!(last, Event::End(element) if element.local_name().as_ref() == "row")
    {
        closing = last.clone();
        body_end = events.len().saturating_sub(1);
    }
    let mut chunks: Vec<CellChunk> = Vec::new();
    let mut index = body_start;
    while index < body_end {
        match &events[index] {
            Event::Start(start) if start.local_name().as_ref() == "c" => {
                let column = xml_attribute(start, "r")
                    .and_then(|value| parse_cell_reference(&value))
                    .map(|(column, _)| column);
                let mut chunk = vec![events[index].clone()];
                index += 1;
                let mut depth = 1usize;
                while index < body_end && depth > 0 {
                    match &events[index] {
                        Event::Start(_) => depth += 1,
                        Event::End(_) => depth -= 1,
                        _ => {}
                    }
                    chunk.push(events[index].clone());
                    index += 1;
                }
                chunks.push(CellChunk {
                    column,
                    events: chunk,
                });
            }
            Event::Empty(start) if start.local_name().as_ref() == "c" => {
                let column = xml_attribute(start, "r")
                    .and_then(|value| parse_cell_reference(&value))
                    .map(|(column, _)| column);
                chunks.push(CellChunk {
                    column,
                    events: vec![events[index].clone()],
                });
                index += 1;
            }
            Event::Text(_) | Event::Comment(_) | Event::PI(_) => {
                index += 1;
            }
            other => {
                chunks.push(CellChunk {
                    column: None,
                    events: vec![other.clone()],
                });
                index += 1;
            }
        }
    }
    let mut existing: BTreeMap<u32, Vec<Event<'static>>> = BTreeMap::new();
    let mut unkeyed: Vec<Vec<Event<'static>>> = Vec::new();
    for chunk in chunks {
        match chunk.column {
            Some(column) => {
                existing.insert(column, chunk.events);
            }
            None => unkeyed.push(chunk.events),
        }
    }
    let mut out = Vec::new();
    if let Some(opening) = opening {
        out.push(opening);
    }
    let mut columns: BTreeSet<u32> = existing.keys().copied().collect();
    columns.extend(cells.keys().copied());
    for column in columns {
        if let Some(value) = cells.get(&column) {
            let style = existing
                .get(&column)
                .and_then(|events| events.first())
                .and_then(|event| match event {
                    Event::Start(start) | Event::Empty(start) => xml_attribute(start, "s"),
                    _ => None,
                });
            out.extend(parse_fragment(&cell_xml(column, row, value, style)));
        } else if let Some(events) = existing.remove(&column) {
            out.extend(events);
        }
    }
    for events in unkeyed {
        out.extend(events);
    }
    out.push(closing);
    out
}

/// Build the XML for one cell. `xml:space="preserve"` keeps leading and
/// trailing spaces; the style is only accepted when it is a plain integer.
fn cell_xml(column: u32, row: u32, value: &CellValue, style: Option<String>) -> String {
    let reference = cell_name(column, row);
    let style = style
        .filter(|style| {
            !style.is_empty() && style.chars().all(|character| character.is_ascii_digit())
        })
        .map(|style| format!(" s=\"{style}\""))
        .unwrap_or_default();
    match value {
        CellValue::Text(text) => format!(
            "<c r=\"{reference}\"{style} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            escape(text)
        ),
        CellValue::Number(number) => {
            format!("<c r=\"{reference}\"{style}><v>{number}</v></c>")
        }
        CellValue::Bool(value) => format!(
            "<c r=\"{reference}\"{style} t=\"b\"><v>{}</v></c>",
            u8::from(*value)
        ),
        CellValue::Formula(formula) => format!(
            "<c r=\"{reference}\"{style}><f>{}</f></c>",
            escape(formula.strip_prefix('=').unwrap_or(formula))
        ),
    }
}

fn parse_fragment(xml: &str) -> Vec<Event<'static>> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut events = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(event) => events.push(event.into_owned()),
        }
    }
    events
}

/// Copy every part, replacing only the worksheet parts that changed.
fn rebuild(
    bytes: &[u8],
    replacements: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, DocumentError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| DocumentError::reference("The workbook is not a valid OOXML container."))?;
    let mut written = BTreeSet::new();
    let mut buffer = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut buffer));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|_| DocumentError::reference("A workbook part could not be read."))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .name()
                .map_err(|_| DocumentError::reference("A workbook part name is not UTF-8."))?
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
                    .map_err(|_| DocumentError::reference("A workbook part could not be read."))?;
                body
            };
            writer
                .start_file(name, options)
                .map_err(|_| DocumentError::output("The edited workbook could not be written."))?;
            writer
                .write_all(&body)
                .map_err(|_| DocumentError::output("The edited workbook could not be written."))?;
        }
        writer
            .finish()
            .map_err(|_| DocumentError::output("The edited workbook could not be written."))?;
    }
    if written.len() != replacements.len() {
        return Err(DocumentError::reference(
            "A worksheet part named by the workbook is missing.",
        ));
    }
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::spec::{WriteRequest, parse_edit, parse_write};
    use crate::documents::{DocumentFormat, docx};
    use sha2::Digest;
    use std::collections::BTreeMap;
    use std::io::Read;

    fn docx_request(markdown: &str) -> WriteRequest {
        WriteRequest {
            format: DocumentFormat::Docx,
            title: "Report".into(),
            markdown: Some(markdown.into()),
            reference_attachment_id: None,
            xlsx_spec: None,
            slide_spec: None,
        }
    }

    fn xlsx_request() -> WriteRequest {
        let arguments = serde_json::json!({
            "format": "xlsx",
            "title": "Budget",
            "spec": { "sheets": [{
                "name": "Budget",
                "columns": [{ "header": "Item" }, { "header": "Amount", "format": "number" }],
                "rows": [["Rent", 1200.5], ["Food", 300]]
            }] }
        });
        parse_write(arguments.as_object().unwrap()).unwrap()
    }

    fn edit_request(operations: serde_json::Value) -> EditRequest {
        let arguments = serde_json::json!({
            "attachment_id": "a",
            "operations": operations
        });
        parse_edit(arguments.as_object().unwrap()).unwrap()
    }

    fn part_hashes(bytes: &[u8]) -> BTreeMap<String, String> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut hashes = BTreeMap::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().unwrap().to_string();
            let mut body = Vec::new();
            entry.read_to_end(&mut body).unwrap();
            hashes.insert(name, format!("{:x}", sha2::Sha256::digest(&body)));
        }
        hashes
    }

    fn entry_text(bytes: &[u8], name: &str) -> String {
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
    fn replace_text_changes_one_occurrence_and_preserves_other_parts() {
        let (original, _) = docx::write(
            &docx_request("# Report\n\nAlpha beta.\n\nGamma.\n"),
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        let request = edit_request(serde_json::json!([
            { "op": "replace_text", "old": "Alpha", "new": "Omega" }
        ]));
        let (edited, changes) = edit(
            DocumentFormat::Docx,
            &original,
            &request,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(changes.len(), 1);
        assert!(entry_text(&edited, "word/document.xml").contains("Omega beta."));
        // The original attachment bytes are never mutated.
        let before = part_hashes(&original);
        let after = part_hashes(&edited);
        for (name, hash) in &before {
            if name == "word/document.xml" {
                assert_ne!(&after[name], hash);
            } else {
                assert_eq!(&after[name], hash, "{name} changed");
            }
        }
    }

    #[test]
    fn zero_matches_and_ambiguity_are_typed() {
        let (original, _) = docx::write(
            &docx_request("# Report\n\nAlpha.\n\nAlpha.\n"),
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        let no_match = edit_request(serde_json::json!([
            { "op": "replace_text", "old": "Missing", "new": "x" }
        ]));
        assert_eq!(
            edit(
                DocumentFormat::Docx,
                &original,
                &no_match,
                &AtomicBool::new(false)
            )
            .unwrap_err()
            .code,
            "edit_no_match"
        );
        let ambiguous = edit_request(serde_json::json!([
            { "op": "replace_text", "old": "Alpha", "new": "x" }
        ]));
        assert_eq!(
            edit(
                DocumentFormat::Docx,
                &original,
                &ambiguous,
                &AtomicBool::new(false)
            )
            .unwrap_err()
            .code,
            "edit_ambiguous"
        );
        let all = edit_request(serde_json::json!([
            { "op": "replace_text", "old": "Alpha", "new": "x", "replace_all": true }
        ]));
        let (edited, changes) = edit(
            DocumentFormat::Docx,
            &original,
            &all,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(changes, vec!["Replaced 2 occurrence(s) of a text match."]);
        let output =
            crate::extraction::extract("docx", "edited.docx", &edited, &AtomicBool::new(false));
        assert_eq!(output.text.matches('x').count(), 2);
    }

    #[test]
    fn insert_paragraph_after_an_anchor_and_set_a_table_cell() {
        let (original, _) = docx::write(
            &docx_request("# Report\n\nAnchor here.\n\n| A | B |\n|---|---|\n| 1 | 2 |\n"),
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        let request = edit_request(serde_json::json!([
            { "op": "insert_paragraph_after", "anchor": "Anchor here.", "text": "Inserted line." },
            { "op": "set_table_cell", "table": 1, "row": 1, "column": 1, "text": "changed" }
        ]));
        let (edited, changes) = edit(
            DocumentFormat::Docx,
            &original,
            &request,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(changes.len(), 2);
        let text = entry_text(&edited, "word/document.xml");
        assert!(text.contains("Inserted line."));
        assert!(text.contains("changed"));
    }

    #[test]
    fn xlsx_edits_write_typed_values_and_preserve_other_parts() {
        let (original, _) = docx_dummy_xlsx();
        let request = edit_request(serde_json::json!([
            { "op": "set_cell", "sheet": "Budget", "cell": "A1", "value": "Quarter" },
            { "op": "set_cell", "sheet": "Budget", "cell": "B3", "value": 42 },
            { "op": "set_cell", "sheet": "Budget", "cell": "C1", "formula": "=SUM(B2:B3)" },
            { "op": "set_range", "sheet": "Budget", "start": "D2", "rows": [["x", 1], ["y", true]] }
        ]));
        let (edited, changes) = edit(
            DocumentFormat::Xlsx,
            &original,
            &request,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(changes.len(), 4);
        let mut workbook = calamine::Xlsx::new(Cursor::new(&edited)).unwrap();
        let range = workbook.worksheet_range("Budget").unwrap();
        assert_eq!(
            range.get_value((0, 0)),
            Some(&calamine::Data::String("Quarter".into()))
        );
        assert_eq!(range.get_value((2, 1)), Some(&calamine::Data::Float(42.0)));
        assert_eq!(
            range.get_value((1, 3)),
            Some(&calamine::Data::String("x".into()))
        );
        assert_eq!(range.get_value((2, 4)), Some(&calamine::Data::Bool(true)));
        let before = part_hashes(&original);
        let after = part_hashes(&edited);
        for (name, hash) in &before {
            if name == "xl/worksheets/sheet1.xml" {
                assert_ne!(&after[name], hash);
            } else {
                assert_eq!(&after[name], hash, "{name} changed");
            }
        }
    }

    fn docx_dummy_xlsx() -> (Vec<u8>, ()) {
        let request = xlsx_request();
        let (bytes, _) = crate::documents::xlsx::write(
            request.xlsx_spec.as_ref().unwrap(),
            &AtomicBool::new(false),
        )
        .unwrap();
        (bytes, ())
    }

    #[test]
    fn a_foreign_format_is_refused_for_edit() {
        let request = edit_request(serde_json::json!([
            { "op": "set_cell", "sheet": "S", "cell": "A1", "value": 1 }
        ]));
        let error = edit(
            DocumentFormat::Md,
            b"text",
            &request,
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(error.code, "document_edit_unsupported");
    }
}
