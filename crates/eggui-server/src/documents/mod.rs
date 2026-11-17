//! Attachments M005: local document authoring and editing.
//!
//! Everything here is pure in-process Rust: no network, no process spawn, no
//! shell, no LibreOffice and no code execution. A generated document is one
//! bounded attachment plus one generated Library asset; the card and the tool
//! result reference opaque ids only.
//!
//! OOXML inputs are untrusted containers. [`safety`] refuses macros, external
//! relationships, DTDs/entities, zip bombs and non-OOXML references before a
//! parser sees them. DOCX creation and editing use `docrs`, whose package save
//! patches only the parts an edit touched; XLSX creation uses
//! `rust_xlsxwriter`; XLSX editing and PPTX reference fill use the existing
//! `zip`/`quick-xml` stack so untouched parts stay byte-identical.

pub mod deliver;
pub mod docx;
pub mod edit;
pub mod pptx;
pub mod safety;
pub mod spec;
pub mod xlsx;

use std::sync::atomic::AtomicBool;

/// Per-document output cap. An attachment is 2 MiB or smaller.
pub const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
/// Per-run document cap, shared by `write_document` and `edit_document`.
pub const MAX_RUN_DOCUMENTS: u32 = 4;
/// Per-run total output cap across generated documents.
pub const MAX_RUN_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;
/// The Markdown source cap (characters, not bytes).
pub const MAX_MARKDOWN_CHARS: usize = 64_000;
/// One edit call accepts 1–50 operations.
pub const MAX_EDIT_OPERATIONS: usize = 50;
/// A synchronous generation pass is abandoned when it exceeds this budget.
pub const MAX_DOCUMENT_CPU_MS: u128 = 120_000;
/// Bound on one tool-argument payload.
pub const MAX_DOCUMENT_ARGUMENT_BYTES: usize = 256 * 1024;

/// The four document formats this milestone can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentFormat {
    Docx,
    Xlsx,
    Pptx,
    Md,
}

impl DocumentFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "docx" => Some(Self::Docx),
            "xlsx" => Some(Self::Xlsx),
            "pptx" => Some(Self::Pptx),
            "md" | "markdown" => Some(Self::Md),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Md => "md",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Md => "md",
        }
    }

    /// The attachment kind the store records. DOCX/XLSX/PPTX keep their
    /// extractable kind so a generated document can be read back later.
    pub fn attachment_kind(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Md => "text",
        }
    }

    pub fn from_attachment(name: &str, kind: Option<&str>) -> Option<Self> {
        match kind {
            Some("docx") => return Some(Self::Docx),
            Some("xlsx") => return Some(Self::Xlsx),
            Some("pptx") => return Some(Self::Pptx),
            Some("text") => {
                if name.to_ascii_lowercase().ends_with(".md")
                    || name.to_ascii_lowercase().ends_with(".markdown")
                {
                    return Some(Self::Md);
                }
            }
            _ => {}
        }
        match name
            .rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("docx") => Some(Self::Docx),
            Some("xlsx") => Some(Self::Xlsx),
            Some("pptx") => Some(Self::Pptx),
            Some("md") | Some("markdown") => Some(Self::Md),
            _ => None,
        }
    }
}

/// A typed, safe refusal. `code` is the stable contract; `message` is one
/// bounded sentence and never echoes input text or a host path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentError {
    pub code: &'static str,
    pub message: String,
}

impl DocumentError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        let message: String = message.into();
        let bounded: String = message.chars().take(300).collect();
        Self {
            code,
            message: bounded,
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("document_invalid_arguments", message)
    }

    pub fn spec(message: impl Into<String>) -> Self {
        Self::new("document_spec_invalid", message)
    }

    pub fn reference(message: impl Into<String>) -> Self {
        Self::new("document_reference_invalid", message)
    }

    pub fn output(message: impl Into<String>) -> Self {
        Self::new("document_invalid_output", message)
    }

    pub fn too_large() -> Self {
        Self::new(
            "document_too_large",
            "The generated document is larger than the 2 MiB per-document limit.",
        )
    }
}

/// A cancellation check between generation stages. The tool loop samples the
/// run's watch channel into this flag; a cancelled run writes nothing.
pub fn cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(std::sync::atomic::Ordering::Relaxed)
}

/// The title half of the filename. `deliver` applies the attachment store's
/// normal sanitization; this only keeps the tool honest about the extension.
pub fn file_name(title: &str, format: DocumentFormat) -> String {
    let trimmed = title.trim();
    let suffix = format!(".{}", format.extension());
    let stem = if trimmed.to_ascii_lowercase().ends_with(&suffix) {
        &trimmed[..trimmed.len() - suffix.len()]
    } else {
        trimmed
    };
    let stem: String = stem.chars().take(100).collect();
    let stem = stem.trim().trim_end_matches('.');
    let stem = if stem.is_empty() { "Document" } else { stem };
    format!("{stem}.{}", format.extension())
}

/// Write a UTF-8 Markdown file. A source without front matter gains a small
/// YAML block with `title`; a source that already has one keeps its own keys,
/// and a missing `title` is added. Line endings are normalized to `\n` and the
/// file ends with exactly one newline.
pub fn write_markdown(
    title: &str,
    markdown: &str,
) -> Result<(Vec<u8>, Vec<String>), DocumentError> {
    let normalized = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let mut warnings = Vec::new();
    let mut output = if let Some(rest) = normalized.strip_prefix("---\n") {
        let (front, body) = match rest.split_once("\n---\n") {
            Some((front, body)) => (front, body),
            None => {
                return Err(DocumentError::new(
                    "document_spec_invalid",
                    "The Markdown front matter is not closed with ---.",
                ));
            }
        };
        let has_title = front
            .lines()
            .any(|line| line.trim_start().starts_with("title:"));
        let mut front = front.trim_end().to_owned();
        if !has_title {
            front.push_str("\ntitle: ");
            front.push_str(&yaml_string(title));
        }
        format!("---\n{front}\n---\n\n{}", body.trim_start_matches('\n'))
    } else {
        format!("---\ntitle: {}\n---\n\n{}", yaml_string(title), normalized)
    };
    if !output.ends_with('\n') {
        output.push('\n');
    }
    while output.ends_with("\n\n") {
        output.pop();
    }
    if output.chars().count() > MAX_MARKDOWN_CHARS + 1_000 {
        warnings.push("The Markdown is close to the 64,000-character generation limit.".into());
    }
    Ok((output.into_bytes(), warnings))
}

/// A YAML double-quoted scalar. JSON string escaping is valid YAML, and the
/// archive never interprets the value.
fn yaml_string(value: &str) -> String {
    serde_json::to_string(value.trim()).unwrap_or_else(|_| "\"Document\"".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::spec::{WriteRequest, parse_edit, parse_write};
    use std::collections::BTreeMap;
    use std::io::{Cursor, Read, Write};

    fn docx_request() -> WriteRequest {
        WriteRequest {
            format: DocumentFormat::Docx,
            title: "Quarterly report".into(),
            markdown: Some(
                "# Quarterly report\n\nA **bold** claim and an *italic* note.\n\n- Revenue up\n- Costs flat\n\n> A quoted line.\n\n```\nlet total = 42;\n```\n\n| Item | Amount |\n|---|---|\n| Rent | 1200 |\n| Food | 300 |\n\n---\n".into(),
            ),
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
                "columns": [
                    { "header": "Item", "width": 24 },
                    { "header": "Amount", "format": "currency" },
                    { "header": "Share", "format": "percent" }
                ],
                "rows": [["Rent", 1200.5, 0.4], ["Food", 300, 0.1]],
                "formulas": { "B4": "=SUM(B2:B3)" },
                "merged": ["A6:C6"],
                "autofilter": true
            }] }
        });
        parse_write(arguments.as_object().unwrap()).unwrap()
    }

    fn minimal_deck() -> Vec<u8> {
        let slide = r#"<?xml version="1.0" encoding="UTF-8"?><p:sld xmlns:p="p" xmlns:a="a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:rPr b="1"/><a:t>{{title}}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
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
                ("ppt/slides/slide1.xml", slide.as_bytes()),
            ];
            for (name, body) in entries {
                writer.start_file(name, options).unwrap();
                writer.write_all(body).unwrap();
            }
            writer.finish().unwrap();
        }
        buffer
    }

    fn pptx_request() -> WriteRequest {
        let arguments = serde_json::json!({
            "format": "pptx",
            "title": "Quarterly deck",
            "reference_attachment_id": "ref",
            "spec": { "slides": [{ "index": 1, "replace": { "{{title}}": "Q3 review" } }] }
        });
        parse_write(arguments.as_object().unwrap()).unwrap()
    }

    fn hashes(bytes: &[u8]) -> BTreeMap<String, String> {
        use sha2::Digest;
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = BTreeMap::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().unwrap().to_string();
            let mut body = Vec::new();
            entry.read_to_end(&mut body).unwrap();
            out.insert(name, format!("{:x}", sha2::Sha256::digest(&body)));
        }
        out
    }

    #[test]
    fn markdown_adds_and_normalizes_front_matter() {
        let (bytes, _) = write_markdown("Quarterly note", "## Summary\r\n\r\nAll green.").unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(
            text.starts_with("---\ntitle: \"Quarterly note\"\n---\n\n## Summary\n\nAll green.\n")
        );
        assert!(!text.contains('\r'));

        let (bytes, _) = write_markdown("Ignored", "---\nauthor: Owner\n---\n\nBody").unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("---\nauthor: Owner\ntitle: \"Ignored\"\n---\n\nBody\n"));
    }

    #[test]
    fn an_unclosed_front_matter_is_refused() {
        let error = write_markdown("Note", "---\ntitle: Note\nBody").unwrap_err();
        assert_eq!(error.code, "document_spec_invalid");
    }

    #[test]
    fn a_document_larger_than_two_mebibytes_is_refused_after_writing() {
        let mut rows = Vec::new();
        for row in 0..40u64 {
            let mut values = Vec::new();
            for column in 0..64u64 {
                // Deterministic but poorly compressible text so the writer's
                // real output crosses the 2 MiB cap instead of compressing to
                // a few kilobytes of repeated pattern.
                let mut state = (row * 1_000 + column).wrapping_add(1);
                let text: String = (0..4_000)
                    .map(|_| {
                        state = state
                            .wrapping_mul(6_364_136_223_846_793_005)
                            .wrapping_add(1);
                        char::from(b'a' + ((state >> 33) % 26) as u8)
                    })
                    .collect();
                values.push(serde_json::Value::String(text));
            }
            rows.push(serde_json::Value::Array(values));
        }
        let columns: Vec<serde_json::Value> = (0..64)
            .map(|index| serde_json::json!({ "header": format!("Column {index}") }))
            .collect();
        let arguments = serde_json::json!({
            "format": "xlsx",
            "title": "Large",
            "spec": { "sheets": [{ "name": "Large", "columns": columns, "rows": rows }] }
        });
        let request = parse_write(arguments.as_object().unwrap()).unwrap();
        let error = xlsx::write(
            request.xlsx_spec.as_ref().unwrap(),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(matches!(
            error.code,
            "document_too_large" | "document_invalid_output" | "document_spec_invalid"
        ));
    }

    /// Writes the closure's sample artifacts and preservation hashes when
    /// `EGGUI_M005_SAMPLES` names a directory. Ignored by default so the gate
    /// never writes into the repository.
    #[test]
    #[ignore = "writes closure samples when EGGUI_M005_SAMPLES is set"]
    fn write_closure_samples() {
        let directory = std::env::var("EGGUI_M005_SAMPLES").expect("EGGUI_M005_SAMPLES");
        let directory = std::path::Path::new(&directory);
        std::fs::create_dir_all(directory).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);

        let (docx, _) = docx::write(&docx_request(), None, &cancel).unwrap();
        std::fs::write(directory.join("sample.docx"), &docx).unwrap();
        let edit = parse_edit(
            serde_json::json!({
                "attachment_id": "sample",
                "operations": [
                    { "op": "replace_text", "old": "Revenue up", "new": "Revenue up 12%" },
                    { "op": "insert_paragraph_after", "anchor": "Costs flat", "text": "Headcount unchanged." }
                ]
            })
            .as_object()
            .unwrap(),
        )
        .unwrap();
        let (edited, _) = edit::edit(DocumentFormat::Docx, &docx, &edit, &cancel).unwrap();
        std::fs::write(directory.join("sample-edited.docx"), &edited).unwrap();
        let mut report = String::from("DOCX part hashes (sha256)\n");
        let before = hashes(&docx);
        let after = hashes(&edited);
        for (name, hash) in &before {
            report.push_str(&format!(
                "{name}\t{before}\t{}\n",
                if after.get(name) == Some(hash) {
                    "unchanged"
                } else {
                    "changed"
                },
                before = hash
            ));
        }

        let xlsx_request = xlsx_request();
        let (xlsx, _) = xlsx::write(xlsx_request.xlsx_spec.as_ref().unwrap(), &cancel).unwrap();
        std::fs::write(directory.join("sample.xlsx"), &xlsx).unwrap();
        let xlsx_edit = parse_edit(
            serde_json::json!({
                "attachment_id": "sample",
                "operations": [
                    { "op": "set_cell", "sheet": "Budget", "cell": "A2", "value": "Rent (revised)" },
                    { "op": "set_cell", "sheet": "Budget", "cell": "C2", "formula": "=B2/SUM(B2:B3)" },
                    { "op": "set_range", "sheet": "Budget", "start": "A8", "rows": [["Note", "Updated"]] }
                ]
            })
            .as_object()
            .unwrap(),
        )
        .unwrap();
        let (xlsx_edited, _) =
            edit::edit(DocumentFormat::Xlsx, &xlsx, &xlsx_edit, &cancel).unwrap();
        std::fs::write(directory.join("sample-edited.xlsx"), &xlsx_edited).unwrap();
        report.push_str("\nXLSX part hashes (sha256)\n");
        let before = hashes(&xlsx);
        let after = hashes(&xlsx_edited);
        for (name, hash) in &before {
            report.push_str(&format!(
                "{name}\t{before}\t{}\n",
                if after.get(name) == Some(hash) {
                    "unchanged"
                } else {
                    "changed"
                },
                before = hash
            ));
        }

        let deck = minimal_deck();
        std::fs::write(directory.join("sample-reference.pptx"), &deck).unwrap();
        let request = pptx_request();
        let (pptx, _) = pptx::fill(&request, &deck, &cancel).unwrap();
        std::fs::write(directory.join("sample.pptx"), &pptx).unwrap();

        let (md, _) = write_markdown("Quarterly note", "## Summary\n\nAll green.\n").unwrap();
        std::fs::write(directory.join("sample.md"), &md).unwrap();

        std::fs::write(directory.join("preservation-hashes.txt"), report).unwrap();
    }
}
