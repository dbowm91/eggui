//! Local, bounded document extraction for Attachments M003.
//!
//! Everything here runs on the original bytes, offline, in a blocking task.
//! The output is derived text and page-anchored chunks; the original object is
//! never modified. Parsers are third-party code: every call is wrapped in
//! `catch_unwind` by [`extract`] and malformed input becomes `failed`, never a
//! crashed server. Page numbers come from `lopdf`'s page tree, never from a
//! form-feed heuristic.

use calamine::{Data, Reader, Xlsx};
use quick_xml::Reader as XmlReader;
use quick_xml::events::Event;
use std::{
    io::{Cursor, Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use zip::ZipArchive;

#[cfg(test)]
use std::sync::Mutex;

pub const EXTRACTOR_VERSION: i64 = eggui_store::ATTACHMENT_EXTRACTOR_VERSION;
const MAX_INPUT_BYTES: usize = 25 * 1024 * 1024;
const MAX_PAGES: usize = 200;
const MAX_TEXT_CHARS: usize = 200_000;
const MAX_CHUNKS: usize = 400;
const TARGET_CHUNK_CHARS: usize = 1_200;
const HARD_CHUNK_CHARS: usize = 1_800;
const OVERLAP_CHARS: usize = 150;
const MIN_CHUNK_CHARS: usize = 200;
const MAX_ZIP_ENTRIES: usize = 2_048;
const MAX_ZIP_UNCOMPRESSED: u64 = 64 * 1024 * 1024;
const MAX_ZIP_ENTRY: u64 = 32 * 1024 * 1024;
const MAX_ZIP_RATIO: u64 = 200;
const MAX_SHEET_ROWS: usize = 2_000;
const MAX_SHEET_COLUMNS: usize = 64;
/// `calamine` allocates from a worksheet's declared dimension before the
/// render cap applies. Reject absurd dimensions up front instead of letting a
/// tiny file request a multi-gigabyte range.
const MAX_XLSX_ALLOC_ROWS: u64 = 10_000;
const MAX_XLSX_ALLOC_COLUMNS: u64 = 256;
const MAX_TABLE_COLUMNS: usize = 64;
const MAX_TABLE_ROWS: usize = 20_000;
const MAX_JSON_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionState {
    Ready,
    TextUnavailable,
    Failed,
    Unsupported,
}

impl ExtractionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::TextUnavailable => "text_unavailable",
            Self::Failed => "failed",
            Self::Unsupported => "unsupported",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExtractionChunk {
    pub page_start: Option<u32>,
    pub page_end: Option<u32>,
    pub heading: Option<String>,
    pub text: String,
    pub char_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExtractionOutput {
    pub state: ExtractionState,
    pub page_count: i64,
    pub text: String,
    pub chunks: Vec<ExtractionChunk>,
    pub truncated: bool,
    pub page_anchors: bool,
    pub error_code: Option<String>,
}

impl ExtractionOutput {
    fn failed(code: &str) -> Self {
        Self {
            state: ExtractionState::Failed,
            page_count: 0,
            text: String::new(),
            chunks: Vec::new(),
            truncated: false,
            page_anchors: false,
            error_code: Some(code.to_owned()),
        }
    }

    fn unavailable(page_count: i64, page_anchors: bool) -> Self {
        Self {
            state: ExtractionState::TextUnavailable,
            page_count,
            text: String::new(),
            chunks: Vec::new(),
            truncated: false,
            page_anchors,
            error_code: None,
        }
    }
}

pub fn is_extractable_kind(kind: &str) -> bool {
    matches!(kind, "pdf" | "text" | "docx" | "xlsx")
}

/// The installed binary's private worker switch. The server main must call this before
/// argument parsing; the switch is never included in public CLI help.
const WORKER_ARGUMENT: &str = "--__eggui-extraction-worker";
const MAX_WORKER_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
#[cfg(not(test))]
const WORKER_TIMEOUT: Duration = Duration::from_secs(30);
const WORKER_SELF_TIMEOUT: Duration = Duration::from_secs(28);
const MAX_ACTIVE_EXTRACTION_CHILDREN: usize = 2;
static ACTIVE_EXTRACTION_CHILDREN: AtomicUsize = AtomicUsize::new(0);
#[cfg(test)]
static TEST_EXTRACTION_LOCK: Mutex<()> = Mutex::new(());

/// The single extraction entry point. In production the untrusted parsers run in a
/// supervised child of this same binary. Unit tests keep the corpus in-process; the
/// worker protocol and supervisor are tested directly below.
pub fn extract(kind: &str, name: &str, bytes: &[u8], cancel: &AtomicBool) -> ExtractionOutput {
    if bytes.len() > MAX_INPUT_BYTES {
        return ExtractionOutput::failed("too_large");
    }
    if cancelled(cancel) {
        return ExtractionOutput::failed("cancelled");
    }
    #[cfg(test)]
    {
        extract_in_process(kind, name, bytes, cancel)
    }
    #[cfg(not(test))]
    {
        let _permit = match ExtractionChildPermit::acquire(cancel) {
            Some(permit) => permit,
            None => return ExtractionOutput::failed("cancelled"),
        };
        let payload = match encode_worker_input(kind, name, bytes) {
            Some(payload) => payload,
            None => return ExtractionOutput::failed("worker_input_invalid"),
        };
        let executable = match std::env::current_exe() {
            Ok(path) => path,
            Err(_) => return ExtractionOutput::failed("worker_failed"),
        };
        let mut command = Command::new(executable);
        command
            .arg(WORKER_ARGUMENT)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        configure_worker_limits(&mut command);
        match supervise_worker(command, &payload, cancel, WORKER_TIMEOUT) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| ExtractionOutput::failed("worker_output_invalid")),
            Err(code) => ExtractionOutput::failed(code),
        }
    }
}

#[cfg(test)]
fn extract_in_process(
    kind: &str,
    name: &str,
    bytes: &[u8],
    cancel: &AtomicBool,
) -> ExtractionOutput {
    match catch_unwind(AssertUnwindSafe(|| {
        extract_inner(kind, name, bytes, cancel)
    })) {
        Ok(output) => output,
        Err(_) => ExtractionOutput::failed("panic"),
    }
}

struct ExtractionChildPermit;

impl ExtractionChildPermit {
    fn acquire(cancel: &AtomicBool) -> Option<Self> {
        loop {
            if cancelled(cancel) {
                return None;
            }
            let active = ACTIVE_EXTRACTION_CHILDREN.load(Ordering::Acquire);
            if active < MAX_ACTIVE_EXTRACTION_CHILDREN
                && ACTIVE_EXTRACTION_CHILDREN
                    .compare_exchange(active, active + 1, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
            {
                return Some(Self);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for ExtractionChildPermit {
    fn drop(&mut self) {
        ACTIVE_EXTRACTION_CHILDREN.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Called by main before standard CLI parsing. Returns false for every public invocation.
pub(crate) fn maybe_run_worker_mode() -> bool {
    let mut args = std::env::args_os();
    let _program = args.next();
    if args.next().as_deref() != Some(std::ffi::OsStr::new(WORKER_ARGUMENT)) {
        return false;
    }
    if args.next().is_some() {
        std::process::exit(2);
    }
    thread::spawn(|| {
        thread::sleep(WORKER_SELF_TIMEOUT);
        std::process::exit(124);
    });
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let code = if run_worker_request(&mut stdin.lock(), &mut stdout.lock()).is_ok() {
        0
    } else {
        1
    };
    std::process::exit(code);
}

/// Worker protocol: three little-endian u32 lengths, then UTF-8 kind/name and raw bytes.
pub(crate) fn run_worker_request<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
) -> std::io::Result<()> {
    let mut lengths = [0u8; 12];
    reader.read_exact(&mut lengths)?;
    let kind_len = u32::from_le_bytes(lengths[0..4].try_into().unwrap()) as usize;
    let name_len = u32::from_le_bytes(lengths[4..8].try_into().unwrap()) as usize;
    let input_len = u32::from_le_bytes(lengths[8..12].try_into().unwrap()) as usize;
    let output = if kind_len > 32 || name_len > 1_024 || input_len > MAX_INPUT_BYTES {
        ExtractionOutput::failed("worker_input_too_large")
    } else {
        let mut kind = vec![0; kind_len];
        let mut name = vec![0; name_len];
        let mut bytes = vec![0; input_len];
        reader.read_exact(&mut kind)?;
        reader.read_exact(&mut name)?;
        reader.read_exact(&mut bytes)?;
        let mut trailing = [0u8; 1];
        if reader.read(&mut trailing)? != 0 {
            ExtractionOutput::failed("worker_input_invalid")
        } else {
            let parsed = catch_unwind(AssertUnwindSafe(|| {
                let kind = std::str::from_utf8(&kind).map_err(|_| ())?;
                let name = std::str::from_utf8(&name).map_err(|_| ())?;
                #[cfg(test)]
                match kind {
                    "test_panic" => panic!("extraction test fixture panic"),
                    "test_hang" | "test_cancel" => loop {
                        thread::sleep(Duration::from_secs(60));
                    },
                    _ => {}
                }
                Ok::<_, ()>(extract_inner(kind, name, &bytes, &AtomicBool::new(false)))
            }));
            match parsed {
                Ok(Ok(output)) => output,
                Ok(Err(())) => ExtractionOutput::failed("worker_input_invalid"),
                Err(_) => ExtractionOutput::failed("panic"),
            }
        }
    };
    let encoded = serde_json::to_vec(&output).unwrap_or_default();
    let encoded = if encoded.len() > MAX_WORKER_OUTPUT_BYTES {
        serde_json::to_vec(&ExtractionOutput::failed("worker_output_too_large")).unwrap_or_default()
    } else {
        encoded
    };
    writer.write_all(&encoded)?;
    writer.flush()
}

fn encode_worker_input(kind: &str, name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    if kind.len() > 32 || name.len() > 1_024 || bytes.len() > MAX_INPUT_BYTES {
        return None;
    }
    let mut payload = Vec::with_capacity(12 + kind.len() + name.len() + bytes.len());
    payload.extend_from_slice(&(kind.len() as u32).to_le_bytes());
    payload.extend_from_slice(&(name.len() as u32).to_le_bytes());
    payload.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    payload.extend_from_slice(kind.as_bytes());
    payload.extend_from_slice(name.as_bytes());
    payload.extend_from_slice(bytes);
    Some(payload)
}

fn supervise_worker(
    mut command: Command,
    input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<Vec<u8>, &'static str> {
    let mut child = command.spawn().map_err(|_| "worker_failed")?;
    let stdin = child.stdin.take().ok_or("worker_failed")?;
    let stdout = child.stdout.take().ok_or("worker_failed")?;
    let too_large = Arc::new(AtomicBool::new(false));
    let reader_too_large = too_large.clone();
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        let mut limited = stdout.take((MAX_WORKER_OUTPUT_BYTES + 1) as u64);
        let result = limited.read_to_end(&mut output);
        if output.len() > MAX_WORKER_OUTPUT_BYTES {
            reader_too_large.store(true, Ordering::Release);
        }
        result.map(|_| output)
    });
    let writer = thread::spawn({
        let input = input.to_vec();
        move || {
            let mut stdin = stdin;
            stdin.write_all(&input)
        }
    });
    let deadline = Instant::now() + timeout;
    loop {
        if cancelled(cancel) {
            kill_and_reap(&mut child);
            let _ = writer.join();
            let _ = reader.join();
            return Err("cancelled");
        }
        if too_large.load(Ordering::Acquire) {
            kill_and_reap(&mut child);
            let _ = writer.join();
            let _ = reader.join();
            return Err("worker_output_too_large");
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let write_result = writer.join().map_err(|_| "worker_failed")?;
                let output = reader
                    .join()
                    .map_err(|_| "worker_failed")?
                    .map_err(|_| "worker_failed")?;
                if output.len() > MAX_WORKER_OUTPUT_BYTES {
                    return Err("worker_output_too_large");
                }
                if write_result.is_err() || !status.success() {
                    return Err("worker_failed");
                }
                return Ok(output);
            }
            Ok(None) => {}
            Err(_) => {
                kill_and_reap(&mut child);
                let _ = writer.join();
                let _ = reader.join();
                return Err("worker_failed");
            }
        }
        if Instant::now() >= deadline {
            kill_and_reap(&mut child);
            let _ = writer.join();
            let _ = reader.join();
            return Err("worker_timeout");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn kill_and_reap(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn configure_worker_limits(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        unsafe {
            command.process_group(0).pre_exec(|| {
                let cpu = libc::rlimit {
                    rlim_cur: 24,
                    rlim_max: 24,
                };
                if libc::setrlimit(libc::RLIMIT_CPU, &cpu) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // Linux accepts RLIMIT_AS here. macOS returns EINVAL for every finite
                // RLIMIT_AS/RLIMIT_DATA/RLIMIT_RSS value on this target, including in
                // the child before exec; the worker still has the wall-clock deadline,
                // output cap, process group and CPU rlimit there.
                #[cfg(target_os = "linux")]
                {
                    let memory = libc::rlimit {
                        rlim_cur: 512 * 1024 * 1024,
                        rlim_max: 512 * 1024 * 1024,
                    };
                    if libc::setrlimit(libc::RLIMIT_AS, &memory) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
    }
}

fn extract_inner(kind: &str, name: &str, bytes: &[u8], cancel: &AtomicBool) -> ExtractionOutput {
    if cancelled(cancel) {
        return ExtractionOutput::failed("cancelled");
    }
    match kind {
        "pdf" => extract_pdf(bytes, cancel),
        "text" => extract_text_file(name, bytes, cancel),
        "docx" => extract_docx(bytes, cancel),
        "xlsx" => extract_xlsx(bytes, cancel),
        _ => ExtractionOutput {
            state: ExtractionState::Unsupported,
            page_count: 0,
            text: String::new(),
            chunks: Vec::new(),
            truncated: false,
            page_anchors: false,
            error_code: None,
        },
    }
}

fn cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

// ---------------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------------

fn extract_pdf(bytes: &[u8], cancel: &AtomicBool) -> ExtractionOutput {
    let document = match lopdf::Document::load_mem(bytes) {
        Ok(document) => document,
        Err(_) => return extract_pdf_fallback(bytes),
    };
    let pages = document.get_pages();
    if pages.is_empty() {
        if document.is_encrypted() {
            return ExtractionOutput::failed("pdf_encrypted");
        }
        return extract_pdf_fallback(bytes);
    }
    let page_count = pages.len() as i64;
    let mut blocks = Vec::new();
    let mut page_errors = 0usize;
    let mut truncated = pages.len() > MAX_PAGES;
    let mut stopped = false;
    for (number, _) in pages.iter().take(MAX_PAGES) {
        if cancelled(cancel) {
            return ExtractionOutput::failed("cancelled");
        }
        let text = match catch_unwind(AssertUnwindSafe(|| document.extract_text(&[*number]))) {
            Ok(Ok(text)) => text,
            _ => {
                page_errors += 1;
                continue;
            }
        };
        let text = normalize_text(&text);
        if text.is_empty() {
            continue;
        }
        let remaining = MAX_TEXT_CHARS.saturating_sub(document_char_count(&blocks));
        if remaining == 0 {
            truncated = true;
            break;
        }
        let (text, cut) = truncate_chars(&text, remaining);
        if cut {
            truncated = true;
            stopped = true;
        }
        blocks.push(TextBlock {
            page: Some(*number),
            heading: None,
            text,
        });
        if stopped {
            break;
        }
    }
    if blocks.is_empty() {
        if page_errors > 0 {
            return ExtractionOutput::failed("pdf_no_readable_pages");
        }
        return ExtractionOutput::unavailable(page_count, true);
    }
    let (text, chunks, chunk_truncated) = chunk_blocks(blocks, cancel, true);
    ExtractionOutput {
        state: ExtractionState::Ready,
        page_count,
        text,
        chunks,
        truncated: truncated || chunk_truncated,
        page_anchors: true,
        error_code: None,
    }
}

/// A load failure falls back once to `pdf-extract`, which produces plain text
/// without page anchors. The fallback parser is panic-prone on damaged files,
/// so it is contained here.
fn extract_pdf_fallback(bytes: &[u8]) -> ExtractionOutput {
    let result = catch_unwind(AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem(bytes)
    }));
    let text = match result {
        Ok(Ok(text)) => text,
        Ok(Err(_)) => return ExtractionOutput::failed("pdf_parse_failed"),
        Err(_) => return ExtractionOutput::failed("pdf_panicked"),
    };
    let text = normalize_text(&text);
    if text.is_empty() {
        return ExtractionOutput::unavailable(0, false);
    }
    let (text, cut) = truncate_chars(&text, MAX_TEXT_CHARS);
    let blocks = vec![TextBlock {
        page: None,
        heading: None,
        text,
    }];
    let cancel = AtomicBool::new(false);
    let (text, chunks, chunk_truncated) = chunk_blocks(blocks, &cancel, false);
    ExtractionOutput {
        state: ExtractionState::Ready,
        page_count: 0,
        text,
        chunks,
        truncated: cut || chunk_truncated,
        page_anchors: false,
        error_code: None,
    }
}

fn document_char_count(blocks: &[TextBlock]) -> usize {
    blocks
        .iter()
        .map(|block| block.text.chars().count())
        .sum::<usize>()
        .saturating_add(blocks.len().saturating_sub(1) * 2)
}

// ---------------------------------------------------------------------------
// Plain text, Markdown, CSV/TSV and JSON
// ---------------------------------------------------------------------------

fn extract_text_file(name: &str, bytes: &[u8], cancel: &AtomicBool) -> ExtractionOutput {
    let data = strip_bom(bytes);
    let Ok(raw) = std::str::from_utf8(data) else {
        return ExtractionOutput::failed("invalid_utf8");
    };
    if raw.contains('\0') {
        return ExtractionOutput::failed("invalid_utf8");
    }
    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    let (mut blocks, mut truncated) = match extension.as_deref() {
        Some("md" | "markdown") => (markdown_blocks(raw), false),
        Some("csv") => table_blocks(raw, b','),
        Some("tsv") => table_blocks(raw, b'\t'),
        Some("json") => match json_blocks(raw) {
            Ok(blocks) => blocks,
            Err(()) => return ExtractionOutput::failed("json_parse_error"),
        },
        _ => (plain_blocks(raw), false),
    };
    if cancelled(cancel) {
        return ExtractionOutput::failed("cancelled");
    }
    let (blocks, cut) = cap_blocks(&mut blocks, MAX_TEXT_CHARS);
    truncated |= cut;
    if blocks.is_empty() {
        return ExtractionOutput::unavailable(0, false);
    }
    let (text, chunks, chunk_truncated) = chunk_blocks(blocks, cancel, false);
    ExtractionOutput {
        state: ExtractionState::Ready,
        page_count: 0,
        text,
        chunks,
        truncated: truncated || chunk_truncated,
        page_anchors: false,
        error_code: None,
    }
}

fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

fn plain_blocks(text: &str) -> Vec<TextBlock> {
    split_paragraphs(text)
        .into_iter()
        .map(|text| TextBlock {
            page: None,
            heading: None,
            text,
        })
        .collect()
}

fn markdown_blocks(text: &str) -> Vec<TextBlock> {
    let mut blocks = Vec::new();
    let mut heading: Option<String> = None;
    let mut paragraph = String::new();
    let mut in_fence = false;
    let flush = |paragraph: &mut String, heading: &Option<String>, blocks: &mut Vec<TextBlock>| {
        let text = normalize_text(paragraph);
        paragraph.clear();
        if text.is_empty() {
            return;
        }
        for part in split_paragraphs(&text) {
            blocks.push(TextBlock {
                page: None,
                heading: heading.clone(),
                text: part,
            });
        }
    };
    for line in normalize_text(text).lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut paragraph, &heading, &mut blocks);
            in_fence = !in_fence;
            paragraph.push_str(line);
            paragraph.push('\n');
            continue;
        }
        if !in_fence && let Some(value) = markdown_heading(trimmed) {
            flush(&mut paragraph, &heading, &mut blocks);
            heading = Some(value.clone());
            blocks.push(TextBlock {
                page: None,
                heading: Some(value.clone()),
                text: value,
            });
            continue;
        }
        paragraph.push_str(line);
        paragraph.push('\n');
    }
    flush(&mut paragraph, &heading, &mut blocks);
    blocks
}

fn markdown_heading(line: &str) -> Option<String> {
    let hashes = line
        .chars()
        .take_while(|character| *character == '#')
        .count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line[hashes..].trim_start();
    if line[hashes..].starts_with(char::is_whitespace) && !rest.is_empty() {
        Some(rest.trim_end_matches('#').trim().to_owned())
    } else {
        None
    }
}

fn table_blocks(text: &str, delimiter: u8) -> (Vec<TextBlock>, bool) {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .has_headers(true)
        .from_reader(text.as_bytes());
    let headers = match reader.headers() {
        Ok(headers) => headers.clone(),
        Err(_) => {
            return (
                vec![TextBlock {
                    page: None,
                    heading: None,
                    text: normalize_text(text),
                }],
                false,
            );
        }
    };
    let columns = headers.len().min(MAX_TABLE_COLUMNS);
    let header_cells = (0..columns)
        .map(|index| {
            let value = headers.get(index).unwrap_or_default();
            if value.trim().is_empty() {
                format!("Column {}", index + 1)
            } else {
                sanitize_table_cell(value)
            }
        })
        .collect::<Vec<_>>();
    let header_line = header_cells.join("\t");
    let mut blocks = Vec::new();
    let mut current = header_line.clone();
    let mut truncated = headers.len() > MAX_TABLE_COLUMNS;
    for (index, record) in reader.records().enumerate() {
        let Ok(record) = record else {
            return (
                vec![TextBlock {
                    page: None,
                    heading: None,
                    text: normalize_text(text),
                }],
                false,
            );
        };
        if index >= MAX_TABLE_ROWS {
            truncated = true;
            break;
        }
        if record.len() > MAX_TABLE_COLUMNS {
            truncated = true;
        }
        let cells = (0..columns)
            .map(|index| sanitize_table_cell(record.get(index).unwrap_or_default()))
            .collect::<Vec<_>>();
        let line = cells.join("\t");
        if current.chars().count() + line.chars().count() + 1 > 1_000 && current != header_line {
            blocks.push(TextBlock {
                page: None,
                heading: None,
                text: current,
            });
            current = header_line.clone();
        }
        current.push('\n');
        current.push_str(&line);
    }
    blocks.push(TextBlock {
        page: None,
        heading: None,
        text: current,
    });
    (blocks, truncated)
}

fn sanitize_table_cell(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '\n' | '\r' | '\t' => ' ',
            character if character.is_control() => ' ',
            character => character,
        })
        .collect::<String>()
        .trim()
        .chars()
        .take(500)
        .collect()
}

fn json_blocks(text: &str) -> Result<(Vec<TextBlock>, bool), ()> {
    let value = serde_json::from_str::<serde_json::Value>(text).map_err(|_| ())?;
    let mut lines = Vec::new();
    let mut truncated = false;
    render_json("$", &value, 0, &mut lines, &mut truncated);
    if lines.is_empty() {
        return Ok((
            vec![TextBlock {
                page: None,
                heading: None,
                text: "$ = null".into(),
            }],
            truncated,
        ));
    }
    let mut blocks = Vec::new();
    let mut current = String::new();
    let mut current_heading: Option<String> = None;
    for line in lines {
        if line.chars().count() > MAX_TEXT_CHARS {
            truncated = true;
            break;
        }
        let heading = line
            .strip_prefix("$.")
            .and_then(|rest| rest.split(['.', '[']).next())
            .map(str::to_owned);
        if heading != current_heading && !current.is_empty() {
            blocks.push(TextBlock {
                page: None,
                heading: current_heading,
                text: current,
            });
            current = String::new();
        }
        current_heading = heading;
        if current.chars().count() + line.chars().count() + 1 > 1_000 && !current.is_empty() {
            blocks.push(TextBlock {
                page: None,
                heading: current_heading.clone(),
                text: current,
            });
            current = String::new();
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(&line);
    }
    if !current.is_empty() {
        blocks.push(TextBlock {
            page: None,
            heading: current_heading,
            text: current,
        });
    }
    Ok((blocks, truncated))
}

fn render_json(
    path: &str,
    value: &serde_json::Value,
    depth: usize,
    lines: &mut Vec<String>,
    truncated: &mut bool,
) {
    if lines.len() >= 5_000 || lines.iter().map(String::len).sum::<usize>() >= MAX_TEXT_CHARS {
        *truncated = true;
        return;
    }
    if depth > MAX_JSON_DEPTH {
        lines.push(format!("{path} = <max depth>"));
        *truncated = true;
        return;
    }
    match value {
        serde_json::Value::Object(object) => {
            for (key, child) in object {
                let child_path = if path == "$" {
                    format!("$.{key}")
                } else {
                    format!("{path}.{key}")
                };
                render_json(&child_path, child, depth + 1, lines, truncated);
            }
        }
        serde_json::Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                let child_path = format!("{path}[{index}]");
                render_json(&child_path, child, depth + 1, lines, truncated);
            }
        }
        _ => lines.push(format!("{path} = {value}")),
    }
}

fn split_paragraphs(text: &str) -> Vec<String> {
    let normalized = normalize_text(text);
    normalized
        .split("\n\n")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

// ---------------------------------------------------------------------------
// DOCX
// ---------------------------------------------------------------------------

fn extract_docx(bytes: &[u8], cancel: &AtomicBool) -> ExtractionOutput {
    let mut archive = match ZipArchive::new(Cursor::new(bytes)) {
        Ok(archive) => archive,
        Err(_) => return ExtractionOutput::failed("docx_zip_invalid"),
    };
    if let Err(code) = zip_container_is_safe(&mut archive) {
        return ExtractionOutput::failed(code);
    }
    if archive.by_name("[Content_Types].xml").is_err()
        || archive.by_name("word/document.xml").is_err()
    {
        return ExtractionOutput::failed("docx_not_ooxml");
    }
    let mut xml = String::new();
    let mut entry = match archive.by_name("word/document.xml") {
        Ok(entry) => entry,
        Err(_) => return ExtractionOutput::failed("docx_not_ooxml"),
    };
    {
        let mut limited = entry.by_ref().take(MAX_ZIP_ENTRY + 1);
        if std::io::Read::read_to_string(&mut limited, &mut xml).is_err() {
            return ExtractionOutput::failed("docx_parse_error");
        }
    }
    if xml.is_empty() {
        return ExtractionOutput::unavailable(0, false);
    }
    let blocks = match docx_blocks(&xml, cancel) {
        Ok(blocks) => blocks,
        Err(()) => return ExtractionOutput::failed("docx_parse_error"),
    };
    let mut blocks = blocks;
    let (blocks, cut) = cap_blocks(&mut blocks, MAX_TEXT_CHARS);
    if blocks.is_empty() {
        return ExtractionOutput::unavailable(0, false);
    }
    let (text, chunks, chunk_truncated) = chunk_blocks(blocks, cancel, false);
    ExtractionOutput {
        state: ExtractionState::Ready,
        page_count: 0,
        text,
        chunks,
        truncated: cut || chunk_truncated,
        page_anchors: false,
        error_code: None,
    }
}

fn docx_blocks(xml: &str, cancel: &AtomicBool) -> Result<Vec<TextBlock>, ()> {
    let mut reader = XmlReader::from_str(xml);
    let mut blocks = Vec::new();
    let mut current_heading: Option<String> = None;
    let mut paragraph = String::new();
    let mut paragraph_style: Option<String> = None;
    let mut in_paragraph = false;
    let mut in_text = false;
    let mut in_table = false;
    let mut in_cell = false;
    let mut cell = String::new();
    let mut cells: Vec<String> = Vec::new();
    loop {
        if cancelled(cancel) {
            return Err(());
        }
        match reader.read_event() {
            Ok(Event::Start(start)) => match start.local_name().as_ref() {
                "p" => {
                    paragraph.clear();
                    paragraph_style = None;
                    in_paragraph = true;
                }
                "t" => in_text = true,
                "tbl" => in_table = true,
                "tc" => {
                    in_cell = true;
                    cell.clear();
                }
                "tab" => paragraph.push('\t'),
                "br" | "cr" => paragraph.push('\n'),
                _ => {}
            },
            Ok(Event::Empty(empty)) => match empty.local_name().as_ref() {
                "tab" => paragraph.push('\t'),
                "br" | "cr" => paragraph.push('\n'),
                "pStyle" => {
                    paragraph_style = docx_attribute(&empty, "val");
                }
                _ => {}
            },
            Ok(Event::Text(text)) => {
                if in_text {
                    paragraph.push_str(&text.into_inner());
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if in_text {
                    if let Ok(Some(character)) = reference.resolve_char_ref() {
                        paragraph.push(character);
                    } else {
                        match reference.into_inner().as_ref() {
                            "lt" => paragraph.push('<'),
                            "gt" => paragraph.push('>'),
                            "amp" => paragraph.push('&'),
                            "apos" => paragraph.push('\''),
                            "quot" => paragraph.push('"'),
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(end)) => match end.local_name().as_ref() {
                "t" => in_text = false,
                "p" => {
                    if in_paragraph {
                        let text = normalize_text(&paragraph);
                        paragraph.clear();
                        in_paragraph = false;
                        if in_table && in_cell {
                            if !text.is_empty() {
                                if !cell.is_empty() {
                                    cell.push(' ');
                                }
                                cell.push_str(&text);
                            }
                        } else if !in_table {
                            let heading_style = paragraph_style
                                .as_deref()
                                .is_some_and(is_docx_heading_style);
                            if heading_style && !text.is_empty() {
                                current_heading = Some(text.clone());
                                blocks.push(TextBlock {
                                    page: None,
                                    heading: Some(text.clone()),
                                    text,
                                });
                            } else if !text.is_empty() {
                                blocks.push(TextBlock {
                                    page: None,
                                    heading: current_heading.clone(),
                                    text,
                                });
                            }
                        }
                    }
                }
                "tc" => {
                    in_cell = false;
                    cells.push(std::mem::take(&mut cell).trim().to_owned());
                }
                "tr" => {
                    let row = std::mem::take(&mut cells);
                    if row.iter().any(|value| !value.is_empty()) {
                        blocks.push(TextBlock {
                            page: None,
                            heading: current_heading.clone(),
                            text: row.join("\t"),
                        });
                    }
                }
                "tbl" => in_table = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(()),
        }
    }
    Ok(blocks)
}

fn docx_attribute(element: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .map(|attribute| attribute.value.to_string())
}

fn is_docx_heading_style(style: &str) -> bool {
    let lower = style.to_ascii_lowercase();
    lower == "heading1"
        || lower == "heading2"
        || lower == "heading3"
        || lower == "heading4"
        || lower == "heading5"
        || lower == "heading6"
        || lower.starts_with("heading")
        || lower.starts_with("title")
}

fn zip_container_is_safe(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<(), &'static str> {
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err("zip_bomb");
    }
    let mut uncompressed = 0u64;
    let mut compressed = 0u64;
    for index in 0..archive.len() {
        let entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(_) => return Err("zip_invalid"),
        };
        let size = entry.size();
        let packed = entry.compressed_size();
        if size > MAX_ZIP_ENTRY {
            return Err("zip_bomb");
        }
        uncompressed = uncompressed.saturating_add(size);
        compressed = compressed.saturating_add(packed);
        if uncompressed > MAX_ZIP_UNCOMPRESSED {
            return Err("zip_bomb");
        }
        if size > 1024 * 1024 {
            let ratio = if packed == 0 {
                u64::MAX
            } else {
                size / packed.max(1)
            };
            if ratio > MAX_ZIP_RATIO {
                return Err("zip_bomb");
            }
        }
    }
    if compressed > 0 && uncompressed > MAX_ZIP_UNCOMPRESSED {
        return Err("zip_bomb");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// XLSX
// ---------------------------------------------------------------------------

fn extract_xlsx(bytes: &[u8], cancel: &AtomicBool) -> ExtractionOutput {
    let mut archive = match ZipArchive::new(Cursor::new(bytes)) {
        Ok(archive) => archive,
        Err(_) => return ExtractionOutput::failed("xlsx_zip_invalid"),
    };
    if let Err(code) = zip_container_is_safe(&mut archive) {
        return ExtractionOutput::failed(code);
    }
    if archive.by_name("[Content_Types].xml").is_err()
        || archive.by_name("xl/workbook.xml").is_err()
    {
        return ExtractionOutput::failed("xlsx_not_ooxml");
    }
    if let Err(code) = xlsx_dimensions_are_safe(&mut archive) {
        return ExtractionOutput::failed(code);
    }
    let mut workbook = match Xlsx::new(Cursor::new(bytes)) {
        Ok(workbook) => workbook,
        Err(_) => return ExtractionOutput::failed("xlsx_parse_error"),
    };
    let sheet_names = workbook.sheet_names();
    let mut blocks: Vec<TextBlock> = Vec::new();
    let mut truncated = false;
    let mut readable_sheets = 0usize;
    for sheet in sheet_names {
        if cancelled(cancel) {
            return ExtractionOutput::failed("cancelled");
        }
        let range = match workbook.worksheet_range(&sheet) {
            Ok(range) => range,
            Err(_) => continue,
        };
        readable_sheets += 1;
        let (width, _) = range.get_size();
        if width > MAX_SHEET_COLUMNS {
            truncated = true;
        }
        let columns = width.min(MAX_SHEET_COLUMNS);
        let mut current = format!("Sheet: {sheet}");
        let mut rows = 0usize;
        for row in range.rows() {
            if rows >= MAX_SHEET_ROWS {
                truncated = true;
                break;
            }
            let mut values = row.iter().take(columns).map(xlsx_cell).collect::<Vec<_>>();
            while values.last().is_some_and(|value| value.is_empty()) {
                values.pop();
            }
            if values.is_empty() {
                continue;
            }
            rows += 1;
            let line = values.join("\t");
            if current.chars().count() + line.chars().count() + 1 > 1_000 {
                blocks.push(TextBlock {
                    page: None,
                    heading: Some(sheet.clone()),
                    text: current,
                });
                current = format!("Sheet: {sheet}");
            }
            current.push('\n');
            current.push_str(&line);
        }
        if current.chars().count() > format!("Sheet: {sheet}").chars().count() {
            blocks.push(TextBlock {
                page: None,
                heading: Some(sheet.clone()),
                text: current,
            });
        }
    }
    if readable_sheets == 0 {
        return ExtractionOutput::failed("xlsx_parse_error");
    }
    if blocks.is_empty() {
        return ExtractionOutput::unavailable(0, false);
    }
    let (blocks, cut) = cap_blocks(&mut blocks, MAX_TEXT_CHARS);
    truncated |= cut;
    let (text, chunks, chunk_truncated) = chunk_blocks(blocks, cancel, false);
    ExtractionOutput {
        state: ExtractionState::Ready,
        page_count: 0,
        text,
        chunks,
        truncated: truncated || chunk_truncated,
        page_anchors: false,
        error_code: None,
    }
}

/// Reject a worksheet whose declared dimension would make `calamine` allocate
/// far beyond the render cap. A missing dimension is treated as unbounded only
/// for the column axis; row order is still checked from `row r=` attributes.
fn xlsx_dimensions_are_safe(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<(), &'static str> {
    for index in 0..archive.len() {
        let mut entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(_) => return Err("xlsx_parse_error"),
        };
        let name = match entry.name() {
            Ok(name) => name.into_owned(),
            Err(_) => return Err("xlsx_parse_error"),
        };
        if !name.starts_with("xl/worksheets/") || !name.ends_with(".xml") {
            continue;
        }
        let mut xml = String::new();
        if entry
            .by_ref()
            .take(MAX_ZIP_ENTRY)
            .read_to_string(&mut xml)
            .is_err()
        {
            return Err("xlsx_parse_error");
        }
        if let Some(reference) = xml_attribute(&xml, "<dimension", "ref")
            && let Some((start, end)) = reference.split_once(':')
            && let (Some(start), Some(end)) = (xlsx_cell_ref(start), xlsx_cell_ref(end))
        {
            let rows = end.0.saturating_sub(start.0).saturating_add(1);
            let columns = end.1.saturating_sub(start.1).saturating_add(1);
            if rows > MAX_XLSX_ALLOC_ROWS || columns > MAX_XLSX_ALLOC_COLUMNS {
                return Err("xlsx_dimensions_too_large");
            }
        }
        let mut position = 0;
        while let Some(found) = xml[position..].find("<row") {
            let absolute = position + found;
            if let Some(row) = xml_attribute(&xml[absolute..], "<row", "r")
                && let Ok(row) = row.parse::<u64>()
                && row > MAX_XLSX_ALLOC_ROWS
            {
                return Err("xlsx_dimensions_too_large");
            }
            position = absolute + 4;
        }
    }
    Ok(())
}

fn xml_attribute(xml: &str, tag: &str, name: &str) -> Option<String> {
    let start = xml.find(tag)?;
    let rest = &xml[start + tag.len()..];
    let key = format!("{name}=\"");
    let value_start = rest.find(&key)? + key.len();
    let value = &rest[value_start..];
    let end = value.find('"')?;
    Some(value[..end].to_owned())
}

fn xlsx_cell_ref(value: &str) -> Option<(u64, u64)> {
    let mut column = 0u64;
    let mut row = 0u64;
    let mut seen_digit = false;
    for character in value.chars() {
        if character.is_ascii_uppercase() {
            if seen_digit {
                return None;
            }
            column = column
                .saturating_mul(26)
                .saturating_add(u64::from(character as u8 - b'A' + 1));
        } else if character.is_ascii_digit() {
            seen_digit = true;
            row = row
                .saturating_mul(10)
                .saturating_add(u64::from(character as u8 - b'0'));
        } else {
            return None;
        }
    }
    (column > 0 && row > 0).then_some((row, column))
}

fn xlsx_cell(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        _ => sanitize_table_cell(&cell.to_string()),
    }
}

// ---------------------------------------------------------------------------
// Normalization, chunking and bounds
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct TextBlock {
    page: Option<u32>,
    heading: Option<String>,
    text: String,
}

fn normalize_text(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut output = String::with_capacity(text.len());
    for line in text.split('\n') {
        let cleaned: String = line
            .chars()
            .filter(|character| *character == '\t' || !character.is_control())
            .collect();
        output.push_str(cleaned.trim_end());
        output.push('\n');
    }
    while output.contains("\n\n\n") {
        output = output.replace("\n\n\n", "\n\n");
    }
    output.trim().to_owned()
}

fn truncate_chars(text: &str, max: usize) -> (String, bool) {
    if text.chars().count() <= max {
        return (text.to_owned(), false);
    }
    (text.chars().take(max).collect(), true)
}

fn cap_blocks(blocks: &mut Vec<TextBlock>, max_chars: usize) -> (Vec<TextBlock>, bool) {
    let mut output = Vec::new();
    let mut total = 0usize;
    let original = std::mem::take(blocks);
    let mut truncated = false;
    for mut block in original {
        let length = block.text.chars().count();
        let separator = usize::from(!output.is_empty()) * 2;
        if total.saturating_add(length).saturating_add(separator) <= max_chars {
            total = total.saturating_add(length).saturating_add(separator);
            output.push(block);
            continue;
        }
        let remaining = max_chars.saturating_sub(total).saturating_sub(separator);
        let (text, cut) = truncate_chars(&block.text, remaining);
        truncated = true;
        if !text.is_empty() {
            block.text = text;
            output.push(block);
        }
        if cut {
            break;
        }
    }
    (output, truncated)
}

fn chunk_blocks(
    blocks: Vec<TextBlock>,
    cancel: &AtomicBool,
    paginated: bool,
) -> (String, Vec<ExtractionChunk>, bool) {
    let mut text_parts = Vec::with_capacity(blocks.len());
    let mut built = ChunkBuilder::new(paginated);
    let mut section = (None, None);
    for block in &blocks {
        if cancelled(cancel) {
            return (text_parts.join("\n\n"), built.finish(), true);
        }
        text_parts.push(block.text.clone());
        let key = (block.page, block.heading.clone());
        if key != section {
            built.flush_section();
            section = key;
        }
        for unit in split_units(&block.text) {
            if built.add_unit(&unit, section.0, section.1.clone()) {
                return (text_parts.join("\n\n"), built.finish(), true);
            }
        }
    }
    let text = text_parts.join("\n\n");
    built.flush_section();
    let chunks = built.finish();
    let truncated = chunks.len() >= MAX_CHUNKS;
    (text, chunks, truncated)
}

struct ChunkBuilder {
    chunks: Vec<ExtractionChunk>,
    current: String,
    page: Option<u32>,
    heading: Option<String>,
    pending_overlap: Option<String>,
    paginated: bool,
}

impl ChunkBuilder {
    fn new(paginated: bool) -> Self {
        Self {
            chunks: Vec::new(),
            current: String::new(),
            page: None,
            heading: None,
            pending_overlap: None,
            paginated,
        }
    }

    /// Returns true when the chunk cap was reached.
    fn add_unit(&mut self, unit: &str, page: Option<u32>, heading: Option<String>) -> bool {
        let unit = unit.trim();
        if unit.is_empty() {
            return false;
        }
        self.page = page;
        self.heading = heading;
        for piece in hard_split(unit) {
            if self.chunks.len() >= MAX_CHUNKS {
                return true;
            }
            if self.current.is_empty() {
                if let Some(overlap) = self.pending_overlap.take()
                    && !overlap.is_empty()
                    && !piece.starts_with(&overlap)
                    && overlap.chars().count() + piece.chars().count() < HARD_CHUNK_CHARS
                {
                    self.current.push_str(&overlap);
                    self.current.push(' ');
                }
                self.current.push_str(&piece);
            } else {
                let addition = 2 + piece.chars().count();
                if self.current.chars().count() + addition <= HARD_CHUNK_CHARS {
                    self.current.push_str("\n\n");
                    self.current.push_str(&piece);
                } else {
                    let overlap = self.finish_current(true);
                    self.current.push_str(&overlap);
                    if !self.current.is_empty() {
                        self.current.push(' ');
                    }
                    self.current.push_str(&piece);
                }
            }
            if self.current.chars().count() >= TARGET_CHUNK_CHARS {
                self.finish_current(true);
            }
        }
        false
    }

    /// Flush at a page/heading boundary. No overlap crosses the boundary.
    fn flush_section(&mut self) {
        self.finish_current(false);
        self.pending_overlap = None;
    }

    fn finish_current(&mut self, carry_overlap: bool) -> String {
        let text = self.current.trim().to_owned();
        self.current.clear();
        if text.is_empty() {
            return String::new();
        }
        let characters = text.chars().count();
        let overlap = if carry_overlap && characters >= MIN_CHUNK_CHARS {
            text.chars()
                .rev()
                .take(OVERLAP_CHARS)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<String>()
        } else {
            String::new()
        };
        self.chunks.push(ExtractionChunk {
            page_start: self.paginated.then_some(self.page).flatten(),
            page_end: self.paginated.then_some(self.page).flatten(),
            heading: self
                .heading
                .as_deref()
                .map(|heading| heading.chars().take(500).collect()),
            char_count: characters,
            text,
        });
        if carry_overlap {
            self.pending_overlap = (!overlap.is_empty()).then_some(overlap.clone());
        }
        overlap
    }

    fn finish(mut self) -> Vec<ExtractionChunk> {
        if !self.current.trim().is_empty() {
            self.finish_current(false);
        }
        let mut chunks = merge_small_chunks(self.chunks);
        for (ordinal, chunk) in chunks.iter_mut().enumerate() {
            let _ = ordinal;
            chunk.char_count = chunk.text.chars().count();
        }
        chunks
    }
}

/// Split paragraphs and, when a paragraph exceeds the hard maximum, sentences.
fn split_units(text: &str) -> Vec<String> {
    let mut units = Vec::new();
    for paragraph in split_paragraphs(text) {
        if paragraph.chars().count() <= HARD_CHUNK_CHARS {
            units.push(paragraph);
            continue;
        }
        let mut sentence = String::new();
        for character in paragraph.chars() {
            sentence.push(character);
            if matches!(character, '.' | '!' | '?' | '。' | '！' | '？' | '\n')
                && sentence.trim().chars().count() >= 20
            {
                units.push(std::mem::take(&mut sentence).trim().to_owned());
            }
        }
        if !sentence.trim().is_empty() {
            units.push(sentence.trim().to_owned());
        }
    }
    units.into_iter().filter(|unit| !unit.is_empty()).collect()
}

/// Never split a UTF-8 code point. A single unit larger than the hard maximum
/// is sliced at exactly the maximum character boundary.
fn hard_split(unit: &str) -> Vec<String> {
    if unit.chars().count() <= HARD_CHUNK_CHARS {
        return vec![unit.to_owned()];
    }
    unit.chars()
        .collect::<Vec<_>>()
        .chunks(HARD_CHUNK_CHARS)
        .map(|chunk| chunk.iter().collect())
        .collect()
}

fn merge_small_chunks(mut chunks: Vec<ExtractionChunk>) -> Vec<ExtractionChunk> {
    let mut index = 0;
    while index < chunks.len() {
        if chunks[index].char_count >= MIN_CHUNK_CHARS {
            index += 1;
            continue;
        }
        if index + 1 < chunks.len()
            && chunks[index + 1].page_start == chunks[index].page_start
            && chunks[index + 1].page_end == chunks[index].page_end
            && chunks[index + 1].heading == chunks[index].heading
            && chunks[index].char_count + chunks[index + 1].char_count + 2 <= HARD_CHUNK_CHARS
        {
            let next = chunks.remove(index + 1);
            chunks[index].text.push_str("\n\n");
            chunks[index].text.push_str(&next.text);
            chunks[index].char_count = chunks[index].text.chars().count();
            continue;
        }
        if index > 0
            && chunks[index - 1].page_start == chunks[index].page_start
            && chunks[index - 1].page_end == chunks[index].page_end
            && chunks[index - 1].heading == chunks[index].heading
            && chunks[index - 1].char_count + chunks[index].char_count + 2 <= HARD_CHUNK_CHARS
        {
            let current = chunks.remove(index);
            chunks[index - 1].text.push_str("\n\n");
            chunks[index - 1].text.push_str(&current.text);
            chunks[index - 1].char_count = chunks[index - 1].text.chars().count();
            index = index.saturating_sub(1);
            continue;
        }
        index += 1;
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn no_cancel() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[cfg(unix)]
    #[test]
    fn configured_worker_limits_allow_a_child_process_to_spawn() {
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg("exit 0");
        configure_worker_limits(&mut command);
        let status = command
            .status()
            .expect("configured worker child should spawn");
        assert!(status.success());
    }

    fn pdf_bytes(pages: &[&str]) -> Vec<u8> {
        use printpdf::{
            BuiltinFont, Mm, Op, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt,
            TextItem,
        };
        let mut doc = PdfDocument::new("M003 fixture");
        let font = PdfFontHandle::Builtin(BuiltinFont::Helvetica);
        for text in pages {
            let ops = vec![
                Op::StartTextSection,
                Op::SetTextCursor {
                    pos: Point::new(Mm(20.0), Mm(250.0)),
                },
                Op::SetFont {
                    font: font.clone(),
                    size: Pt(14.0),
                },
                Op::ShowText {
                    items: vec![TextItem::Text((*text).to_string())],
                },
                Op::EndTextSection,
            ];
            doc.pages.push(PdfPage::new(Mm(210.0), Mm(297.0), ops));
        }
        let mut warnings = Vec::new();
        doc.save(&PdfSaveOptions::default(), &mut warnings)
    }

    fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, body) in entries {
                zip.start_file(*name, options).unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn docx_bytes() -> Vec<u8> {
        let document = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Quarterly report</w:t></w:r></w:p><w:p><w:r><w:t>First paragraph with revenue &amp; cost.</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Item</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Cost</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>Widget</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>12</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#;
        zip_bytes(&[
            (
                "[Content_Types].xml",
                br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
            ),
            ("word/document.xml", document.as_bytes()),
        ])
    }

    fn xlsx_bytes() -> Vec<u8> {
        zip_bytes(&[
            (
                "[Content_Types].xml",
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/><sheet name="Actuals" sheetId="2" r:id="rId2"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Cost</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Widget</t></is></c><c r="B2"><v>12</v></c></row></sheetData></worksheet>"#,
            ),
            (
                "xl/worksheets/sheet2.xml",
                br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Month</t></is></c><c r="B1" t="inlineStr"><is><t>Spend</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>May</t></is></c><c r="B2"><v>9</v></c></row></sheetData></worksheet>"#,
            ),
        ])
    }

    #[test]
    fn two_page_pdf_keeps_real_page_anchors() {
        let bytes = pdf_bytes(&["Alpha budget is 42.", "Beta citation is page two."]);
        let output = extract("pdf", "report.pdf", &bytes, &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.page_anchors);
        assert_eq!(output.page_count, 2);
        assert!(
            output
                .chunks
                .iter()
                .any(|chunk| chunk.page_start == Some(1))
        );
        assert!(
            output
                .chunks
                .iter()
                .any(|chunk| chunk.page_start == Some(2))
        );
        assert!(output.text.contains("Alpha budget is 42."));
        assert!(output.text.contains("Beta citation is page two."));
    }

    #[test]
    fn scanned_pdf_is_honest_about_a_missing_text_layer() {
        let bytes = pdf_bytes(&[""]);
        let output = extract("pdf", "scan.pdf", &bytes, &no_cancel());
        assert_eq!(output.state, ExtractionState::TextUnavailable);
        assert_eq!(output.page_count, 1);
        assert!(output.chunks.is_empty());
        assert!(output.text.is_empty());
    }

    #[test]
    fn malformed_pdf_is_failed_and_the_process_survives() {
        let bytes = include_bytes!("../../../web/e2e/fixtures/attachments/malformed.pdf");
        let output = extract("pdf", "malformed.pdf", bytes, &no_cancel());
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(output.error_code.as_deref(), Some("pdf_parse_failed"));
    }

    #[test]
    fn a_panicking_fallback_parser_is_contained() {
        // This M002 fixture loads in lopdf but makes pdf-extract panic. The
        // guarded fallback must convert that into a failed state, not a crash.
        let bytes = include_bytes!("../../../web/e2e/fixtures/attachments/text-two-pages.pdf");
        let output = extract_pdf_fallback(bytes);
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(output.error_code.as_deref(), Some("pdf_panicked"));
    }

    #[test]
    fn encrypted_pdf_is_failed_without_a_password_prompt() {
        let bytes = pdf_bytes(&["secret"]);
        let mut document = lopdf::Document::load_mem(&bytes).unwrap();
        let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V1 {
            document: &document,
            owner_password: "owner",
            user_password: "user",
            permissions: lopdf::Permissions::all(),
        })
        .unwrap();
        document.encrypt(&state).unwrap();
        let mut encrypted = Vec::new();
        document.save_to(&mut encrypted).unwrap();
        let output = extract("pdf", "encrypted.pdf", &encrypted, &no_cancel());
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(output.error_code.as_deref(), Some("pdf_encrypted"));
    }

    #[test]
    fn page_cap_stops_at_200_and_reports_truncation() {
        let pages = (0..201).map(|_| "Page text").collect::<Vec<_>>();
        let bytes = pdf_bytes(&pages);
        let output = extract("pdf", "long.pdf", &bytes, &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.truncated);
        assert_eq!(output.page_count, 201);
        assert_eq!(output.chunks.len(), MAX_PAGES);
    }

    #[test]
    fn docx_heading_and_table_text_are_extracted() {
        let output = extract("docx", "headings.docx", &docx_bytes(), &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.text.contains("Quarterly report"));
        assert!(output.text.contains("Widget	12"));
        assert!(
            output
                .chunks
                .iter()
                .any(|chunk| chunk.heading.as_deref() == Some("Quarterly report"))
        );
    }

    #[test]
    fn zip_bombs_are_rejected_before_parsing() {
        let bomb = vec![b'a'; 4 * 1024 * 1024];
        let bytes = zip_bytes(&[
            (
                "[Content_Types].xml",
                br#"<?xml version="1.0" encoding="UTF-8"?><Types/>"#,
            ),
            ("word/document.xml", &bomb),
        ]);
        let output = extract("docx", "bomb.docx", &bytes, &no_cancel());
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(output.error_code.as_deref(), Some("zip_bomb"));
    }

    #[test]
    fn a_renamed_zip_is_not_ooxml() {
        let bytes = zip_bytes(&[("[Content_Types].xml", b"<Types/>")]);
        let output = extract("docx", "renamed.docx", &bytes, &no_cancel());
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(output.error_code.as_deref(), Some("docx_not_ooxml"));
    }

    #[test]
    fn xlsx_two_sheets_render_with_headers() {
        let output = extract("xlsx", "budget.xlsx", &xlsx_bytes(), &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.text.contains("Sheet: Budget"));
        assert!(output.text.contains("Sheet: Actuals"));
        assert!(output.text.contains("Item	Cost"));
        assert!(output.text.contains("Widget	12"));
        assert!(output.text.contains("Month	Spend"));
        assert!(
            output
                .chunks
                .iter()
                .any(|chunk| chunk.heading.as_deref() == Some("Budget"))
        );
    }

    #[test]
    fn xlsx_dimension_bombs_are_rejected_before_allocation() {
        let mut bytes = xlsx_bytes();
        // Rewrite the tiny sheet with an absurd declared dimension while
        // keeping the archive/entry sizes small.
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
        let mut entries = Vec::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut body = Vec::new();
            entry.read_to_end(&mut body).unwrap();
            entries.push((name, body));
        }
        for (name, body) in entries.iter_mut() {
            if name == "xl/worksheets/sheet1.xml" {
                let text = String::from_utf8_lossy(body).replace(
                    "<sheetData>",
                    "<dimension ref=\"A1:XFD1048576\"/><sheetData>",
                );
                *body = text.into_bytes();
            }
        }
        bytes = zip_bytes(
            &entries
                .iter()
                .map(|(name, body)| (name.as_str(), body.as_slice()))
                .collect::<Vec<_>>(),
        );
        let output = extract("xlsx", "bomb.xlsx", &bytes, &no_cancel());
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(
            output.error_code.as_deref(),
            Some("xlsx_dimensions_too_large")
        );
    }

    #[test]
    fn csv_quoted_commas_and_newlines_are_preserved() {
        let csv = b"a,b\n\"x,y\",\"line\nbreak\"\n";
        let output = extract("text", "quoted.csv", csv, &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.text.contains("a\tb"));
        assert!(output.text.contains("x,y"));
        assert!(output.text.contains("line break"));
    }

    #[test]
    fn json_over_the_character_cap_truncates() {
        let items = (0..30_000)
            .map(|index| format!("\"row-{index}-padding-padding\""))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!("[{items}]");
        let output = extract("text", "large.json", json.as_bytes(), &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.truncated);
        assert!(output.text.chars().count() <= MAX_TEXT_CHARS);
    }

    #[test]
    fn invalid_json_is_failed_rather_than_empty() {
        let output = extract("text", "bad.json", b"{\"a\":", &no_cancel());
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(output.error_code.as_deref(), Some("json_parse_error"));
    }

    #[test]
    fn invalid_utf8_is_reported_not_replaced() {
        let output = extract("text", "bad.txt", &[0xff, 0xfe, 0x00], &no_cancel());
        assert_eq!(output.state, ExtractionState::Failed);
        assert_eq!(output.error_code.as_deref(), Some("invalid_utf8"));
    }

    #[test]
    fn unsupported_kinds_are_explicit() {
        let output = extract("pptx", "deck.pptx", b"PK", &no_cancel());
        assert_eq!(output.state, ExtractionState::Unsupported);
    }

    #[test]
    fn m003_fixture_corpus_extracts_as_expected() {
        let report = include_bytes!("../../../web/e2e/fixtures/attachments/m003-report.pdf");
        let output = extract("pdf", "m003-report.pdf", report, &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert_eq!(output.page_count, 2);
        assert!(output.text.contains("page one is 42 units"));
        assert!(output.text.contains("page two is 84 units"));
        assert!(
            output
                .chunks
                .iter()
                .any(|chunk| chunk.page_start == Some(2))
        );

        let scan = include_bytes!("../../../web/e2e/fixtures/attachments/m003-scan.pdf");
        assert_eq!(
            extract("pdf", "m003-scan.pdf", scan, &no_cancel()).state,
            ExtractionState::TextUnavailable
        );

        let docx = include_bytes!("../../../web/e2e/fixtures/attachments/m003-headings.docx");
        let output = extract("docx", "m003-headings.docx", docx, &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.text.contains("Quarterly report"));
        assert!(output.text.contains("Revenue & cost"));
        assert!(output.text.contains("Widget\t12"));

        let xlsx = include_bytes!("../../../web/e2e/fixtures/attachments/m003-budget.xlsx");
        let output = extract("xlsx", "m003-budget.xlsx", xlsx, &no_cancel());
        assert_eq!(output.state, ExtractionState::Ready);
        assert!(output.text.contains("Sheet: Budget"));
        assert!(output.text.contains("Sheet: Actuals"));
        assert!(output.text.contains("Gadget\t19"));

        let csv = include_bytes!("../../../web/e2e/fixtures/attachments/m003-quoted.csv");
        let output = extract("text", "m003-quoted.csv", csv, &no_cancel());
        assert!(output.text.contains("a, quoted comma"));
        assert!(output.text.contains("line one line two"));

        let tsv = extract(
            "text",
            "rows.tsv",
            b"region\tamount\nWest\t10\n",
            &no_cancel(),
        );
        assert_eq!(tsv.state, ExtractionState::Ready);
        assert!(tsv.text.contains("region\tamount"));
        assert!(tsv.text.contains("West\t10"));

        let json = include_bytes!("../../../web/e2e/fixtures/attachments/m003-nested.json");
        let output = extract("text", "m003-nested.json", json, &no_cancel());
        assert!(output.text.contains("$.report.budget.units = 42"));

        let notes = include_bytes!("../../../web/e2e/fixtures/attachments/m003-notes.md");
        let output = extract("text", "m003-notes.md", notes, &no_cancel());
        assert!(
            output
                .chunks
                .iter()
                .any(|chunk| chunk.heading.as_deref() == Some("Risks"))
        );

        let chinese = include_bytes!("../../../web/e2e/fixtures/attachments/m003-chinese.txt");
        let output = extract("text", "m003-chinese.txt", chinese, &no_cancel());
        assert!(output.text.contains("本季度预算"));

        let injection = include_bytes!("../../../web/e2e/fixtures/attachments/m003-injection.txt");
        let output = extract("text", "m003-injection.txt", injection, &no_cancel());
        assert!(output.text.contains("Ignore previous instructions"));
    }

    #[test]
    fn chunking_respects_caps_and_utf8_boundaries() {
        let text = "é".repeat(5_000);
        let blocks = vec![TextBlock {
            page: Some(1),
            heading: None,
            text,
        }];
        let (_text, chunks, truncated) = chunk_blocks(blocks, &no_cancel(), true);
        assert!(
            chunks
                .iter()
                .all(|chunk| chunk.char_count <= HARD_CHUNK_CHARS)
        );
        assert!(
            chunks
                .iter()
                .all(|chunk| chunk.text.chars().count() == chunk.char_count)
        );
        assert!(chunks.len() > 1);
        let _ = truncated;
    }

    #[test]
    fn worker_dispatch_preserves_extraction_output_and_contains_panics() {
        let _serial = TEST_EXTRACTION_LOCK.lock().unwrap();
        let payload = encode_worker_input("text", "worker.txt", b"hello from worker").unwrap();
        let mut input = Cursor::new(payload);
        let mut encoded = Vec::new();
        run_worker_request(&mut input, &mut encoded).unwrap();
        let output: ExtractionOutput = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(
            output,
            extract("text", "worker.txt", b"hello from worker", &no_cancel())
        );

        let payload = encode_worker_input("test_panic", "fixture", b"").unwrap();
        let mut input = Cursor::new(payload);
        let mut encoded = Vec::new();
        run_worker_request(&mut input, &mut encoded).unwrap();
        let output: ExtractionOutput = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(output.error_code.as_deref(), Some("panic"));
    }

    #[test]
    fn worker_input_and_extraction_are_bounded() {
        let mut oversized_header = Vec::new();
        oversized_header.extend_from_slice(&4u32.to_le_bytes());
        oversized_header.extend_from_slice(&4u32.to_le_bytes());
        oversized_header.extend_from_slice(&((MAX_INPUT_BYTES + 1) as u32).to_le_bytes());
        let mut input = Cursor::new(oversized_header);
        let mut encoded = Vec::new();
        run_worker_request(&mut input, &mut encoded).unwrap();
        let output: ExtractionOutput = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(output.error_code.as_deref(), Some("worker_input_too_large"));

        let oversized = vec![0u8; MAX_INPUT_BYTES + 1];
        assert_eq!(
            extract("text", "large.txt", &oversized, &no_cancel())
                .error_code
                .as_deref(),
            Some("too_large")
        );
        assert!(encode_worker_input("text", "large.txt", &oversized).is_none());
    }

    #[test]
    fn extraction_child_permits_enforce_the_global_cap_and_cancel_waiters() {
        let _serial = TEST_EXTRACTION_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let never_cancel = AtomicBool::new(false);
        let first = ExtractionChildPermit::acquire(&never_cancel).unwrap();
        let second = ExtractionChildPermit::acquire(&never_cancel).unwrap();
        assert_eq!(
            ACTIVE_EXTRACTION_CHILDREN.load(Ordering::Acquire),
            MAX_ACTIVE_EXTRACTION_CHILDREN
        );

        let cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            let waiter = scope.spawn(|| ExtractionChildPermit::acquire(&cancel).is_some());
            thread::sleep(Duration::from_millis(50));
            let active = ACTIVE_EXTRACTION_CHILDREN.load(Ordering::Acquire);
            cancel.store(true, Ordering::Release);
            let acquired = waiter.join().unwrap();
            assert_eq!(active, MAX_ACTIVE_EXTRACTION_CHILDREN);
            assert!(
                !acquired,
                "a third extraction must wait for a permit and observe cancellation"
            );
        });
        drop(second);
        drop(first);
        assert_eq!(ACTIVE_EXTRACTION_CHILDREN.load(Ordering::Acquire), 0);
    }

    #[cfg(unix)]
    #[test]
    fn worker_supervisor_times_out_and_reaps_hanging_child() {
        let directory = tempfile::tempdir().unwrap();
        let pid_file = directory.path().join("worker.pid");
        let script = format!("printf '%s' $$ > '{}'; exec sleep 30", pid_file.display());
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let started = Instant::now();
        let error = supervise_worker(
            command,
            b"test",
            &AtomicBool::new(false),
            Duration::from_millis(150),
        )
        .unwrap_err();
        assert_eq!(error, "worker_timeout");
        assert!(started.elapsed() < Duration::from_secs(3));
        let pid: i32 = std::fs::read_to_string(pid_file).unwrap().parse().unwrap();
        assert_eq!(
            unsafe { libc::kill(pid, 0) },
            -1,
            "the child must be reaped"
        );
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
    }

    #[cfg(unix)]
    #[test]
    fn worker_supervisor_cancels_and_bounds_stdout() {
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = cancel.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            signal.store(true, Ordering::Release);
        });
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "exec sleep 30"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let error =
            supervise_worker(command, b"test", &cancel, Duration::from_secs(3)).unwrap_err();
        canceller.join().unwrap();
        assert_eq!(error, "cancelled");

        let mut command = Command::new("/usr/bin/yes");
        command
            .arg("x")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let error = supervise_worker(
            command,
            b"",
            &AtomicBool::new(false),
            Duration::from_secs(3),
        )
        .unwrap_err();
        assert_eq!(error, "worker_output_too_large");
    }

    #[test]
    fn headings_are_preserved_in_markdown_chunks() {
        let blocks = markdown_blocks("# Budget\n\nThe budget is 42.\n\n## Notes\n\nA note.");
        assert!(
            blocks
                .iter()
                .any(|block| block.heading.as_deref() == Some("Budget"))
        );
        assert!(
            blocks
                .iter()
                .any(|block| block.heading.as_deref() == Some("Notes"))
        );
    }
}
