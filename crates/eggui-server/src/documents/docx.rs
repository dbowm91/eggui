//! DOCX creation from Markdown.
//!
//! `docrs` renders CommonMark (plus GFM tables, task lists and footnotes) into
//! WordprocessingML. A reference DOCX supplies the styles, numbering, headers,
//! footers and page setup; without one the bundled blank document's built-in
//! styles are used. The output is re-opened and inspected before it can be
//! delivered.

use std::sync::atomic::AtomicBool;

use docrs::markdown::{self, MarkdownOptions};
use docrs::{Document, Limits};

use super::safety::MAX_REFERENCE_BYTES;
use super::safety::{self, ContainerKind};
use super::spec::WriteRequest;
use super::{DocumentError, MAX_DOCUMENT_BYTES, cancelled};

/// The parser budget. It is stricter than `docrs`' serverless profile in the
/// two places that bound an OOXML input this feature accepts, and it bounds
/// the output at the attachment cap so an oversized document is refused before
/// it is stored.
pub(crate) fn limits() -> Limits {
    Limits {
        max_archive_bytes: MAX_REFERENCE_BYTES as u64,
        max_entries: 2_048,
        max_part_bytes: 32 << 20,
        max_total_part_bytes: 64 << 20,
        max_output_bytes: MAX_DOCUMENT_BYTES as u64,
        ..Limits::default()
    }
}

/// Create one DOCX. `reference` is already validated by [`safety`] by the
/// caller or is validated here; either path refuses before the parser runs.
pub fn write(
    request: &WriteRequest,
    reference: Option<&[u8]>,
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Vec<String>), DocumentError> {
    if cancelled(cancel) {
        return Err(DocumentError::new(
            "document_cancelled",
            "The run was cancelled before the document was written.",
        ));
    }
    let reference_document = match reference {
        Some(bytes) => {
            safety::inspect_reference(bytes, "reference.docx", ContainerKind::Docx)?;
            Some(
                Document::open_bytes(bytes, &limits())
                    .map_err(|error| map_open_error(error, "reference"))?,
            )
        }
        None => None,
    };
    let source = markdown_source(&request.title, request.markdown.as_deref());
    let options = MarkdownOptions {
        // A reference supplies everything; without one, missing role styles are
        // created from the bundled template.
        style_policy: docrs::markdown::StylePolicy::Create,
        strict: false,
        figure_captions: true,
        title_block: true,
        set_properties: true,
        template_lists: true,
        resource_dir: None,
        ..MarkdownOptions::default()
    };
    let (document, mut report) =
        markdown::convert(&source, reference_document, &options).map_err(map_convert_error)?;
    if cancelled(cancel) {
        return Err(DocumentError::new(
            "document_cancelled",
            "The run was cancelled while the document was written.",
        ));
    }
    report.redact();
    let warnings = bounded_warnings(&report);
    let (bytes, _) = document.patch_bytes().map_err(map_output_error)?;
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(DocumentError::too_large());
    }
    safety::inspect_output(&bytes, ContainerKind::Docx)?;
    // A writer bug that produced an unreadable package must be caught here,
    // not by the first reader. Re-opening also validates every XML part.
    Document::open_bytes(&bytes, &limits()).map_err(map_output_error)?;
    Ok((bytes, warnings))
}

/// A title-only call still produces a document with a heading. A source that
/// already starts with front matter is left alone so the caller controls the
/// title block and properties.
fn markdown_source(title: &str, markdown: Option<&str>) -> String {
    let title = title.trim();
    match markdown {
        Some(text) if text.trim_start().starts_with("---") => text.to_owned(),
        Some(text) if starts_with_heading(text) => text.to_owned(),
        Some(text) if text.trim().is_empty() => format!("# {title}\n"),
        Some(text) => format!("# {title}\n\n{text}"),
        None => format!("# {title}\n"),
    }
}

fn starts_with_heading(text: &str) -> bool {
    text.trim_start()
        .lines()
        .next()
        .is_some_and(|line| line.trim_start().starts_with("# "))
}

fn bounded_warnings(report: &docrs::markdown::MarkdownReport) -> Vec<String> {
    let mut warnings = Vec::new();
    for warning in &report.warnings {
        if warnings.len() >= 8 {
            break;
        }
        let line = format!("{}: {}", warning.code, warning.message);
        let line: String = line.chars().take(200).collect();
        if !warnings.contains(&line) {
            warnings.push(line);
        }
    }
    warnings
}

fn map_open_error(error: docrs::Error, source: &str) -> DocumentError {
    match error.kind() {
        docrs::ErrorKind::ResourceLimit => {
            DocumentError::reference("The reference document exceeds the local parsing budget.")
        }
        docrs::ErrorKind::Refusal(_) => DocumentError::reference(format!(
            "The {source} document is not a usable DOCX ({}).",
            error.redacted_message()
        )),
        _ => DocumentError::reference(format!(
            "The {source} document could not be opened ({}).",
            error.redacted_message()
        )),
    }
}

fn map_convert_error(error: docrs::Error) -> DocumentError {
    match error.kind() {
        docrs::ErrorKind::ResourceLimit => DocumentError::new(
            "document_too_large",
            "The Markdown or reference document exceeds the local conversion budget.",
        ),
        _ => DocumentError::spec(format!(
            "The Markdown could not be converted ({}).",
            error.redacted_message()
        )),
    }
}

fn map_output_error(error: docrs::Error) -> DocumentError {
    match error.kind() {
        docrs::ErrorKind::ResourceLimit => DocumentError::too_large(),
        _ => DocumentError::output(format!(
            "The DOCX writer refused the output ({}).",
            error.redacted_message()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::spec::WriteRequest;
    use crate::extraction::{ExtractionState, extract};
    use std::sync::atomic::AtomicBool;

    fn request(markdown: &str) -> WriteRequest {
        WriteRequest {
            format: crate::documents::DocumentFormat::Docx,
            title: "Quarterly report".into(),
            markdown: Some(markdown.into()),
            reference_attachment_id: None,
            xlsx_spec: None,
            slide_spec: None,
        }
    }

    #[test]
    fn markdown_becomes_a_readable_docx_with_styles() {
        let (bytes, warnings) = write(
            &request("# Overview\n\nA **bold** claim.\n\n- one\n- two\n\n> quoted\n\n```\ncode\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n---\n"),
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(bytes.len() < MAX_DOCUMENT_BYTES);
        assert!(warnings.is_empty());
        safety::inspect_output(&bytes, ContainerKind::Docx).unwrap();
        let output = extract("docx", "report.docx", &bytes, &AtomicBool::new(false));
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.text.contains("Overview"));
        assert!(output.text.contains("A bold claim."));
        assert!(output.text.contains("one"));
        assert!(output.text.contains("quoted"));
        assert!(output.text.contains("code"));
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut document = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("word/document.xml").unwrap(),
            &mut document,
        )
        .unwrap();
        assert!(document.contains("Heading1"));
        assert!(document.contains("<w:tbl>"));
    }

    #[test]
    fn a_title_only_request_still_produces_a_heading() {
        let mut request = request("");
        request.markdown = None;
        let (bytes, _) = write(&request, None, &AtomicBool::new(false)).unwrap();
        let output = extract("docx", "report.docx", &bytes, &AtomicBool::new(false));
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.text.contains("Quarterly report"));
    }

    #[test]
    fn a_docm_reference_is_refused() {
        let request = request("Body");
        let reference = b"not a container";
        let error = write(&request, Some(reference), &AtomicBool::new(false)).unwrap_err();
        assert_eq!(error.code, "document_reference_invalid");
    }
}
