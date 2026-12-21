use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use eggui_core::ResearchPaperVerification;
use eggui_store::WebEvidence;
use printpdf::{
    BuiltinFont, Color, Greyscale, Line, LinePoint, Mm, Op, PdfDocument, PdfFontHandle, PdfPage,
    PdfSaveOptions, Point, Pt, TextItem,
};

const PAGE_WIDTH_MM: f32 = 215.9;
const PAGE_HEIGHT_MM: f32 = 279.4;
const MARGIN_X_MM: f32 = 25.4;
const MARGIN_TOP_MM: f32 = 25.4;
const MARGIN_BOTTOM_MM: f32 = 22.0;
const CONTENT_WIDTH_MM: f32 = PAGE_WIDTH_MM - (MARGIN_X_MM * 2.0);
const MM_PER_PT: f32 = 0.352_777_8;
const BODY_SIZE: f32 = 10.5;
const BODY_LEADING_MM: f32 = 5.1;
const PARAGRAPH_GAP_MM: f32 = 2.2;
const MAX_REPORT_BYTES: usize = 80 * 1024;

pub struct PreparedReport {
    pub markdown: String,
    /// Citation-numbered Markdown export with a generated reference list. This
    /// is derived from the same verified text and reference order as the PDF.
    pub export_markdown: String,
    pub pdf: Vec<u8>,
    pub title: String,
    pub cited_sources: u32,
    pub source_count: u32,
    pub verification: ResearchPaperVerification,
    pub audit: Option<eggui_core::ResearchAudit>,
    pub unknown_citations: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FontStyle {
    Roman,
    Bold,
    Italic,
    BoldItalic,
    Code,
}

#[derive(Clone)]
struct Run {
    text: String,
    style: FontStyle,
}

#[derive(Clone)]
struct Word {
    runs: Vec<Run>,
    width: f32,
}

enum Block {
    Heading(u8, String),
    Paragraph(Vec<Run>),
    ListItem {
        marker: String,
        runs: Vec<Run>,
    },
    Quote(Vec<Run>),
    Code(Vec<String>),
    Table {
        header: Vec<Vec<Run>>,
        rows: Vec<Vec<Vec<Run>>>,
    },
    Rule,
}

struct Fonts {
    roman: PdfFontHandle,
    bold: PdfFontHandle,
    italic: PdfFontHandle,
    bold_italic: PdfFontHandle,
    code: PdfFontHandle,
}

struct LayerWriter<'a> {
    pages: &'a RefCell<Vec<Vec<Op>>>,
    page: usize,
}

impl LayerWriter<'_> {
    fn push(&self, op: Op) {
        self.pages.borrow_mut()[self.page].push(op);
    }

    fn set_fill_color(&self, col: Color) {
        self.push(Op::SetFillColor { col });
    }

    fn set_outline_color(&self, col: Color) {
        self.push(Op::SetOutlineColor { col });
    }

    fn set_outline_thickness(&self, thickness: f32) {
        self.push(Op::SetOutlineThickness { pt: Pt(thickness) });
    }

    fn use_text(&self, text: impl Into<String>, size: f32, x: Mm, y: Mm, font: &PdfFontHandle) {
        self.push(Op::StartTextSection);
        self.push(Op::SetTextCursor {
            pos: Point::new(x, y),
        });
        self.push(Op::SetFont {
            font: font.clone(),
            size: Pt(size),
        });
        self.push(Op::ShowText {
            items: vec![TextItem::Text(text.into())],
        });
        self.push(Op::EndTextSection);
    }

    fn add_line(&self, line: Line) {
        self.push(Op::DrawLine { line });
    }
}

fn line(points: Vec<(Point, bool)>) -> Line {
    Line {
        points: points
            .into_iter()
            .map(|(p, bezier)| LinePoint { p, bezier })
            .collect(),
        is_closed: false,
    }
}

struct Renderer {
    pages: RefCell<Vec<Vec<Op>>>,
    title: String,
    fonts: Fonts,
    page: usize,
    page_number: u32,
    y: f32,
    short_title: String,
}

pub fn attachment_name(title: &str, generated_at_ms: i64) -> String {
    format!(
        "{}-{}.pdf",
        attachment_slug(title),
        format_date(generated_at_ms)
    )
}

pub fn markdown_attachment_name(title: &str, generated_at_ms: i64) -> String {
    format!(
        "{}-{}.md",
        attachment_slug(title),
        format_date(generated_at_ms)
    )
}

fn attachment_slug(title: &str) -> String {
    let mut slug = title
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug = slug.trim_matches('-').chars().take(72).collect::<String>();
    if slug.is_empty() {
        "research-report".to_owned()
    } else {
        slug
    }
}

/// The bounded notice that states the report's own condition.
/// `None` when the report is verified and its citation audit passed.
pub fn verification_notice(
    verification: ResearchPaperVerification,
    audit: Option<&eggui_core::ResearchAudit>,
) -> Option<String> {
    let audit_failed = audit.is_some_and(|audit| !audit.passed);
    let verification = if verification == ResearchPaperVerification::Verified && audit_failed {
        ResearchPaperVerification::Draft
    } else {
        verification
    };
    if verification == ResearchPaperVerification::Verified {
        return None;
    }

    // The notice must be true in every case it is emitted. A draft report may
    // be draft because the verifier never completed, because the audit failed,
    // or because the report had no resolvable citation while evidence existed;
    // the notice states the status and what is not confirmed rather than
    // guessing which of those happened.
    let audit_sentence = match audit {
        Some(audit) if !audit.passed => format!(
            " The citation audit found {} unresolved issues.",
            audit.issue_count()
        ),
        Some(_) => " The citation audit passed.".to_owned(),
        None => " The citation audit did not run.".to_owned(),
    };
    let notice = format!(
        "Report status: draft. This report is not verified; the claims in this report are not confirmed.{audit_sentence}"
    );
    Some(notice.chars().take(400).collect())
}

/// Prefixes a report body with the notice when there is one.
pub fn with_verification_notice(
    body: &str,
    verification: ResearchPaperVerification,
    audit: Option<&eggui_core::ResearchAudit>,
) -> String {
    match verification_notice(verification, audit) {
        Some(notice) => format!("{notice}\n\n{body}"),
        None => body.to_owned(),
    }
}

pub fn prepare_report(
    raw: &str,
    query: &str,
    evidence: &[WebEvidence],
    generated_at_ms: i64,
    verification: ResearchPaperVerification,
    audit: Option<eggui_core::ResearchAudit>,
) -> Result<PreparedReport, String> {
    let raw = strip_report_fence(raw.trim());
    if raw.trim().is_empty() {
        return Err("The research report was empty.".into());
    }
    if raw.len() > MAX_REPORT_BYTES {
        return Err("The research report exceeded the PDF size limit.".into());
    }
    let by_id: HashMap<&str, &WebEvidence> = evidence
        .iter()
        .map(|source| (source.id.as_str(), source))
        .collect();
    let (clean_markdown, pdf_markdown, cited, unknown_citations) = rewrite_citations(raw, &by_id);
    let clean_markdown = strip_references_section(&clean_markdown);
    let pdf_markdown = strip_references_section(&pdf_markdown);
    let (title, remaining) = take_title(&pdf_markdown, query);
    let (abstract_text, keywords, body) = take_front_matter(&remaining);
    let has_known_citations = !cited.is_empty();
    let references = if has_known_citations {
        cited
    } else {
        unique_evidence(evidence)
    };
    let verification = if verification == ResearchPaperVerification::Verified
        && ((!has_known_citations && !evidence.is_empty())
            || audit.as_ref().is_some_and(|audit| !audit.passed))
    {
        // `verified` requires the verifier to return and the deterministic
        // citation audit to pass (M008). A failed audit is a visible draft.
        ResearchPaperVerification::Draft
    } else {
        verification
    };
    let notice = verification_notice(verification, audit.as_ref());
    let mut blocks = parse_blocks(&body);
    if let Some(notice) = notice.as_deref() {
        blocks.insert(0, Block::Paragraph(inline_runs(notice)));
    }
    let date = format_date(generated_at_ms);
    let export_markdown =
        build_export_markdown(&title, &remaining, &references, &date, notice.as_deref());
    let markdown = with_verification_notice(&clean_markdown, verification, audit.as_ref());
    let pdf = render_pdf(
        &title,
        &abstract_text,
        keywords.as_deref(),
        &blocks,
        &references,
        &date,
    )?;
    Ok(PreparedReport {
        markdown,
        export_markdown,
        pdf,
        title,
        cited_sources: references.len() as u32,
        source_count: evidence.len() as u32,
        verification,
        audit,
        unknown_citations,
    })
}

pub(crate) fn strip_report_fence(value: &str) -> &str {
    let mut text = value;
    if let Some(rest) = text.strip_prefix("```markdown") {
        text = rest.trim_start_matches('\n');
    } else if let Some(rest) = text.strip_prefix("```md") {
        text = rest.trim_start_matches('\n');
    } else if let Some(rest) = text.strip_prefix("```") {
        text = rest.trim_start_matches('\n');
    }
    if let Some(rest) = text.strip_suffix("```") {
        text = rest.trim_end();
    }
    text
}

fn rewrite_citations(
    input: &str,
    evidence: &HashMap<&str, &WebEvidence>,
) -> (String, String, Vec<WebEvidence>, usize) {
    let mut clean = String::with_capacity(input.len());
    let mut pdf = String::with_capacity(input.len());
    let mut numbers = HashMap::<String, usize>::new();
    let mut cited = Vec::<WebEvidence>::new();
    let mut unknown = 0usize;
    let mut index = 0usize;
    while index < input.len() {
        if input[index..].starts_with("[source:")
            && let Some(end) = input[index..].find(']')
        {
            let token = &input[index + 8..index + end];
            if is_evidence_id(token) {
                if let Some(source) = evidence.get(token) {
                    let number = if let Some(number) = numbers.get(token) {
                        *number
                    } else {
                        let number = cited.len() + 1;
                        numbers.insert(token.to_owned(), number);
                        cited.push((*source).clone());
                        number
                    };
                    clean.push_str("[source:");
                    clean.push_str(token);
                    clean.push(']');
                    pdf.push_str(&format!("[{number}]"));
                } else {
                    unknown += 1;
                }
                index += end + 1;
                continue;
            }
        }
        let ch = input[index..].chars().next().unwrap_or_default();
        clean.push(ch);
        pdf.push(ch);
        index += ch.len_utf8();
    }
    (clean, pdf, cited, unknown)
}

fn is_evidence_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn build_export_markdown(
    title: &str,
    body: &str,
    references: &[WebEvidence],
    date: &str,
    notice: Option<&str>,
) -> String {
    let mut output = String::new();
    output.push_str("# ");
    output.push_str(title);
    output.push('\n');
    if let Some(notice) = notice {
        output.push('\n');
        output.push_str(notice);
        output.push('\n');
    }
    let body = body.trim();
    if !body.is_empty() {
        output.push('\n');
        output.push_str(body);
        output.push('\n');
    }
    if !references.is_empty() {
        output.push_str("\n## References\n");
        for (index, source) in references.iter().enumerate() {
            output.push('\n');
            output.push_str(&reference_line(index + 1, source, date));
            output.push('\n');
        }
    }
    output
}

fn strip_references_section(input: &str) -> String {
    let mut output = String::new();
    let mut skipping = false;
    for line in input.lines() {
        let plain = plain_inline(line).to_ascii_lowercase();
        let heading = line.trim_start().starts_with('#');
        if heading
            && matches!(
                plain.trim_matches(|ch: char| ch == '#' || ch.is_whitespace()),
                "references" | "bibliography" | "works cited" | "reference list"
            )
        {
            skipping = true;
        }
        if !skipping {
            output.push_str(line);
            output.push('\n');
        }
    }
    output.trim_end().to_owned()
}

fn take_title(input: &str, query: &str) -> (String, String) {
    let mut lines = input.lines().collect::<Vec<_>>();
    if let Some(position) = lines.iter().position(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("# ") && !trimmed.starts_with("## ")
    }) {
        let title = plain_inline(lines.remove(position).trim_start_matches('#').trim());
        let title = if title.is_empty() {
            fallback_title(query)
        } else {
            title
        };
        return (title, lines.join("\n"));
    }
    (fallback_title(query), input.to_owned())
}

fn fallback_title(query: &str) -> String {
    let title = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        "Deep Research Report".into()
    } else {
        title.chars().take(140).collect()
    }
}

fn take_front_matter(input: &str) -> (String, Option<String>, String) {
    let mut lines = input.lines().collect::<Vec<_>>();
    let mut keywords = None;
    let mut index = 0;
    while index < lines.len() {
        let plain = plain_inline(lines[index].trim());
        if plain.to_ascii_lowercase().starts_with("keywords:") {
            let offset = plain
                .to_ascii_lowercase()
                .find("keywords:")
                .unwrap_or_default()
                + "keywords:".len();
            keywords = Some(plain[offset..].trim().to_owned());
            lines.remove(index);
            continue;
        }
        index += 1;
    }
    let mut abstract_lines = Vec::new();
    let mut abstract_start = None;
    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim_start();
        if trimmed.starts_with('#') && is_abstract_heading(trimmed) {
            abstract_start = Some(index);
            break;
        }
        index += 1;
    }
    if let Some(start) = abstract_start {
        lines.remove(start);
        while start < lines.len() {
            let trimmed = lines[start].trim_start();
            if trimmed.starts_with('#') {
                break;
            }
            abstract_lines.push(lines.remove(start));
        }
    }
    let abstract_text = abstract_lines
        .iter()
        .map(|line| plain_inline(line))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (abstract_text, keywords, lines.join("\n"))
}

fn is_abstract_heading(line: &str) -> bool {
    let plain = plain_inline(line.trim_start_matches('#').trim()).to_ascii_lowercase();
    matches!(plain.as_str(), "abstract" | "executive summary")
}

fn unique_evidence(evidence: &[WebEvidence]) -> Vec<WebEvidence> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for source in evidence {
        if seen.insert(source.id.clone()) {
            unique.push(source.clone());
        }
    }
    unique.sort_by(|left, right| {
        source_domain(&left.url)
            .cmp(&source_domain(&right.url))
            .then_with(|| left.title.cmp(&right.title))
    });
    unique
}

fn parse_blocks(input: &str) -> Vec<Block> {
    let lines = input.lines().collect::<Vec<_>>();
    let mut blocks = Vec::new();
    let mut paragraph = Vec::<String>::new();
    let mut index = 0usize;
    let mut in_code = false;
    let mut code = Vec::<String>::new();
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            flush_paragraph(&mut paragraph, &mut blocks);
            if in_code {
                blocks.push(Block::Code(std::mem::take(&mut code)));
            }
            in_code = !in_code;
            index += 1;
            continue;
        }
        if in_code {
            code.push(line.to_owned());
            index += 1;
            continue;
        }
        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph, &mut blocks);
            index += 1;
            continue;
        }
        if is_table_start(&lines, index) {
            flush_paragraph(&mut paragraph, &mut blocks);
            let (table, next) = parse_table(&lines, index);
            blocks.push(table);
            index = next;
            continue;
        }
        if let Some((level, content)) = heading(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading(level, plain_inline(content)));
            index += 1;
            continue;
        }
        if is_rule(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(Block::Rule);
            index += 1;
            continue;
        }
        if let Some((marker, content)) = list_item(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(Block::ListItem {
                marker,
                runs: inline_runs(content),
            });
            index += 1;
            continue;
        }
        if let Some(content) = trimmed.strip_prefix('>') {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(Block::Quote(inline_runs(content.trim())));
            index += 1;
            continue;
        }
        paragraph.push(trimmed.to_owned());
        index += 1;
    }
    flush_paragraph(&mut paragraph, &mut blocks);
    if in_code {
        blocks.push(Block::Code(code));
    }
    blocks
}

fn flush_paragraph(paragraph: &mut Vec<String>, blocks: &mut Vec<Block>) {
    if paragraph.is_empty() {
        return;
    }
    let text = paragraph.join(" ");
    paragraph.clear();
    let runs = inline_runs(&text);
    if !runs.is_empty() {
        blocks.push(Block::Paragraph(runs));
    }
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|ch| *ch == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line[hashes..].trim_start();
    (!rest.is_empty()).then_some((hashes as u8, rest))
}

fn is_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3
        && (trimmed.chars().all(|ch| ch == '-')
            || trimmed.chars().all(|ch| ch == '*')
            || trimmed.chars().all(|ch| ch == '_'))
}

fn list_item(line: &str) -> Option<(String, &str)> {
    for marker in ["- ", "* ", "+ "] {
        if let Some(content) = line.strip_prefix(marker) {
            return Some(("-".into(), content.trim()));
        }
    }
    let digits = line.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits > 0 && line[digits..].starts_with(". ") {
        return Some((format!("{}.", &line[..digits]), line[digits + 2..].trim()));
    }
    None
}

fn is_table_start(lines: &[&str], index: usize) -> bool {
    if index + 1 >= lines.len() || !lines[index].contains('|') {
        return false;
    }
    let separator = lines[index + 1].trim();
    separator.contains('|')
        && separator
            .split('|')
            .filter(|cell| !cell.trim().is_empty())
            .all(|cell| {
                let cell = cell.trim().trim_matches(':');
                !cell.is_empty() && cell.chars().all(|ch| ch == '-')
            })
}

fn parse_table(lines: &[&str], index: usize) -> (Block, usize) {
    let header = split_row(lines[index]);
    let mut rows = Vec::new();
    let mut next = index + 2;
    while next < lines.len() {
        let trimmed = lines[next].trim();
        if trimmed.is_empty() || !trimmed.contains('|') {
            break;
        }
        rows.push(split_row(lines[next]));
        next += 1;
    }
    (Block::Table { header, rows }, next)
}

fn split_row(line: &str) -> Vec<Vec<Run>> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| inline_runs(cell.trim()))
        .collect()
}

fn inline_runs(value: &str) -> Vec<Run> {
    let mut runs = Vec::<Run>::new();
    let chars = value.chars().collect::<Vec<_>>();
    let mut index = 0usize;
    let mut bold = false;
    let mut italic = false;
    let mut code = false;
    let mut buffer = String::new();
    let flush = |runs: &mut Vec<Run>, buffer: &mut String, style: FontStyle| {
        if buffer.is_empty() {
            return;
        }
        let text = std::mem::take(buffer);
        if let Some(last) = runs.last_mut().filter(|run| run.style == style) {
            last.text.push_str(&text);
        } else {
            runs.push(Run { text, style });
        }
    };
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' && index + 1 < chars.len() {
            buffer.push(chars[index + 1]);
            index += 2;
            continue;
        }
        if ch == '`' {
            let style = if code {
                if bold {
                    if italic {
                        FontStyle::BoldItalic
                    } else {
                        FontStyle::Bold
                    }
                } else if italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Roman
                }
            } else {
                FontStyle::Code
            };
            flush(&mut runs, &mut buffer, style);
            code = !code;
            index += 1;
            continue;
        }
        if !code && index + 1 < chars.len() && chars[index] == '*' && chars[index + 1] == '*' {
            let style = if bold {
                if italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Roman
                }
            } else if italic {
                FontStyle::BoldItalic
            } else {
                FontStyle::Bold
            };
            flush(&mut runs, &mut buffer, style);
            bold = !bold;
            index += 2;
            continue;
        }
        if !code && index + 1 < chars.len() && chars[index] == '_' && chars[index + 1] == '_' {
            let style = if bold {
                if italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Roman
                }
            } else if italic {
                FontStyle::BoldItalic
            } else {
                FontStyle::Bold
            };
            flush(&mut runs, &mut buffer, style);
            bold = !bold;
            index += 2;
            continue;
        }
        if !code && ch == '*' {
            let style = if italic {
                if bold {
                    FontStyle::Bold
                } else {
                    FontStyle::Roman
                }
            } else if bold {
                FontStyle::BoldItalic
            } else {
                FontStyle::Italic
            };
            flush(&mut runs, &mut buffer, style);
            italic = !italic;
            index += 1;
            continue;
        }
        if !code && ch == '_' {
            let previous = index.checked_sub(1).and_then(|i| chars.get(i)).copied();
            let next = chars.get(index + 1).copied();
            if previous.is_none_or(|c| !c.is_alphanumeric())
                && next.is_none_or(|c| !c.is_alphanumeric())
            {
                let style = if italic {
                    if bold {
                        FontStyle::Bold
                    } else {
                        FontStyle::Roman
                    }
                } else if bold {
                    FontStyle::BoldItalic
                } else {
                    FontStyle::Italic
                };
                flush(&mut runs, &mut buffer, style);
                italic = !italic;
                index += 1;
                continue;
            }
        }
        if !code && ch == '[' {
            if index + 1 < chars.len() && chars[index + 1] == '[' {
                buffer.push('[');
                index += 1;
                continue;
            }
            if let Some((text, next)) = parse_link(&chars, index) {
                buffer.push_str(&text);
                index = next;
                continue;
            }
        }
        if !code
            && ch == '!'
            && chars.get(index + 1) == Some(&'[')
            && let Some((_, next)) = parse_link(&chars, index + 1)
        {
            index = next;
            continue;
        }
        if !code
            && ch == '<'
            && let Some(next) = chars[index..].iter().position(|ch| *ch == '>')
        {
            index += next + 1;
            continue;
        }
        if !code && ch == '$' {
            index += 1;
            continue;
        }
        let style = if code {
            FontStyle::Code
        } else if bold && italic {
            FontStyle::BoldItalic
        } else if bold {
            FontStyle::Bold
        } else if italic {
            FontStyle::Italic
        } else {
            FontStyle::Roman
        };
        buffer.push(ch);
        index += 1;
        if index == chars.len() {
            flush(&mut runs, &mut buffer, style);
        }
    }
    let style = if code {
        FontStyle::Code
    } else if bold && italic {
        FontStyle::BoldItalic
    } else if bold {
        FontStyle::Bold
    } else if italic {
        FontStyle::Italic
    } else {
        FontStyle::Roman
    };
    flush(&mut runs, &mut buffer, style);
    runs
}

fn parse_link(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut end = start + 1;
    let mut depth = 1usize;
    while end < chars.len() {
        match chars[end] {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        end += 1;
    }
    if end >= chars.len() || chars.get(end + 1) != Some(&'(') {
        return None;
    }
    let mut close = end + 2;
    while close < chars.len() && chars[close] != ')' {
        close += 1;
    }
    if close >= chars.len() {
        return None;
    }
    let text = chars[start + 1..end].iter().collect::<String>();
    Some((text, close + 1))
}

fn plain_inline(value: &str) -> String {
    inline_runs(value)
        .into_iter()
        .map(|run| run.text)
        .collect::<Vec<_>>()
        .join("")
        .trim()
        .to_owned()
}

fn source_domain(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .map(|host| host.trim_start_matches("www.").to_owned())
        .unwrap_or_else(|| "source".into())
}

/// One rendered reference line. The PDF and the Markdown export share this so
/// their titles, domains, URLs, access dates, and order cannot diverge.
fn reference_line(index: usize, source: &WebEvidence, date: &str) -> String {
    let title = sanitize(source.title.trim())
        .trim_end_matches('.')
        .to_owned();
    let domain = sanitize(&source_domain(&source.url));
    let url = sanitize(&source.url);
    format!("[{index}] \"{title}\". {domain}. {url}. Accessed {date}.")
}

pub(crate) fn format_date(timestamp_ms: i64) -> String {
    let days = timestamp_ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m, d)
}

fn gray(percent: f32) -> Color {
    Color::Greyscale(Greyscale::new(percent, None))
}

fn sanitize(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for ch in value.chars() {
        let mapped = match ch {
            '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' => '\'',
            '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' => '"',
            '\u{2013}' | '\u{2014}' | '\u{2212}' => '-',
            '\u{2026}' => {
                output.push_str("...");
                continue;
            }
            '\u{2022}' => '-',
            '\u{00a0}' => ' ',
            '\u{00b0}' => {
                output.push_str(" deg");
                continue;
            }
            '\u{00b1}' => {
                output.push_str("+/-");
                continue;
            }
            '\u{00d7}' => 'x',
            '\u{2264}' => {
                output.push_str("<=");
                continue;
            }
            '\u{2265}' => {
                output.push_str(">=");
                continue;
            }
            '\u{2248}' => '~',
            '\u{2192}' => {
                output.push_str("->");
                continue;
            }
            '\u{2190}' => {
                output.push_str("<-");
                continue;
            }
            '\u{00a9}' => {
                output.push_str("(c)");
                continue;
            }
            '\u{00ae}' => {
                output.push_str("(R)");
                continue;
            }
            '\u{2122}' => {
                output.push_str("(TM)");
                continue;
            }
            '\t' => ' ',
            ch if ch.is_control() => continue,
            ch if (ch as u32) <= 0xff => ch,
            _ => continue,
        };
        output.push(mapped);
    }
    output
}

fn render_pdf(
    title: &str,
    abstract_text: &str,
    keywords: Option<&str>,
    blocks: &[Block],
    references: &[WebEvidence],
    date: &str,
) -> Result<Vec<u8>, String> {
    let title = sanitize(title);
    let short_title = title.chars().take(72).collect::<String>();
    let fonts = Fonts {
        roman: PdfFontHandle::Builtin(BuiltinFont::TimesRoman),
        bold: PdfFontHandle::Builtin(BuiltinFont::TimesBold),
        italic: PdfFontHandle::Builtin(BuiltinFont::TimesItalic),
        bold_italic: PdfFontHandle::Builtin(BuiltinFont::TimesBoldItalic),
        code: PdfFontHandle::Builtin(BuiltinFont::Courier),
    };
    let mut renderer = Renderer {
        pages: RefCell::new(vec![Vec::new()]),
        title: title.clone(),
        fonts,
        page: 0,
        page_number: 0,
        y: PAGE_HEIGHT_MM - 54.0,
        short_title,
    };
    renderer.cover(&title, abstract_text, keywords, references.len(), date);
    renderer.new_page();
    for block in blocks {
        renderer.block(block);
    }
    renderer.references(references, date);
    renderer.finish()
}

impl Renderer {
    fn layer(&self) -> LayerWriter<'_> {
        LayerWriter {
            pages: &self.pages,
            page: self.page,
        }
    }

    fn new_page(&mut self) {
        let mut pages = self.pages.borrow_mut();
        pages.push(Vec::new());
        self.page = pages.len() - 1;
        drop(pages);
        self.page_number = self.page_number.saturating_add(1);
        self.y = PAGE_HEIGHT_MM - MARGIN_TOP_MM;
        self.header();
        self.footer();
    }

    fn header(&self) {
        let layer = self.layer();
        layer.set_fill_color(gray(0.38));
        layer.use_text(
            sanitize(&self.short_title),
            8.0,
            Mm(MARGIN_X_MM),
            Mm(PAGE_HEIGHT_MM - 16.0),
            &self.fonts.italic,
        );
        let label = "EGG RESEARCH REPORT";
        let width = measure_text(label, 7.5, FontStyle::Bold);
        layer.use_text(
            label,
            7.5,
            Mm(PAGE_WIDTH_MM - MARGIN_X_MM - width),
            Mm(PAGE_HEIGHT_MM - 16.0),
            &self.fonts.bold,
        );
        layer.set_outline_color(gray(0.72));
        layer.set_outline_thickness(0.3);
        layer.add_line(line(vec![
            (
                Point::new(Mm(MARGIN_X_MM), Mm(PAGE_HEIGHT_MM - 18.5)),
                false,
            ),
            (
                Point::new(Mm(PAGE_WIDTH_MM - MARGIN_X_MM), Mm(PAGE_HEIGHT_MM - 18.5)),
                false,
            ),
        ]));
    }

    fn footer(&self) {
        let layer = self.layer();
        layer.set_fill_color(gray(0.42));
        let page = format!("Page {}", self.page_number);
        let width = measure_text(&page, 8.0, FontStyle::Roman);
        layer.use_text(
            page,
            8.0,
            Mm((PAGE_WIDTH_MM - width) / 2.0),
            Mm(12.0),
            &self.fonts.roman,
        );
        layer.use_text(
            "EggUI Deep Research",
            7.5,
            Mm(MARGIN_X_MM),
            Mm(12.0),
            &self.fonts.italic,
        );
    }

    fn cover(
        &mut self,
        title: &str,
        abstract_text: &str,
        keywords: Option<&str>,
        reference_count: usize,
        date: &str,
    ) {
        self.layer().set_fill_color(gray(0.36));
        let label = "EGG RESEARCH REPORT";
        let width = measure_text(label, 9.0, FontStyle::Bold);
        self.layer().use_text(
            label,
            9.0,
            Mm((PAGE_WIDTH_MM - width) / 2.0),
            Mm(self.y),
            &self.fonts.bold,
        );
        self.y -= 12.0;
        self.y -= self.centered_paragraph(title, 22.0, 10.0, FontStyle::Bold) + 5.0;
        self.rule();
        self.y -= 6.0;
        let author = "EggUI Deep Research";
        let width = measure_text(author, 11.0, FontStyle::Roman);
        self.layer().set_fill_color(gray(0.1));
        self.layer().use_text(
            author,
            11.0,
            Mm((PAGE_WIDTH_MM - width) / 2.0),
            Mm(self.y),
            &self.fonts.roman,
        );
        self.y -= 6.0;
        let date_text = format!("Generated {date}");
        let width = measure_text(&date_text, 9.5, FontStyle::Italic);
        self.layer().set_fill_color(gray(0.38));
        self.layer().use_text(
            date_text,
            9.5,
            Mm((PAGE_WIDTH_MM - width) / 2.0),
            Mm(self.y),
            &self.fonts.italic,
        );
        self.y -= 9.0;
        if !abstract_text.trim().is_empty() {
            self.heading_text("Abstract", 2);
            self.paragraph(&inline_runs(abstract_text), 9.5, 0.0, 0.0, true);
        }
        if let Some(keywords) = keywords.filter(|value| !value.trim().is_empty()) {
            self.y -= 2.5;
            let mut runs = vec![Run {
                text: "Keywords: ".into(),
                style: FontStyle::Bold,
            }];
            runs.extend(inline_runs(keywords));
            self.paragraph(&runs, 9.0, 0.0, 0.0, false);
        }
        self.y -= 8.0;
        let sources = format!("{} sources reviewed", reference_count);
        let width = measure_text(&sources, 8.5, FontStyle::Italic);
        self.layer().set_fill_color(gray(0.42));
        self.layer().use_text(
            sources,
            8.5,
            Mm((PAGE_WIDTH_MM - width) / 2.0),
            Mm(MARGIN_BOTTOM_MM + 7.0),
            &self.fonts.italic,
        );
    }

    fn rule(&mut self) {
        self.ensure_space(4.0);
        let layer = self.layer();
        layer.set_outline_color(gray(0.55));
        layer.set_outline_thickness(0.45);
        layer.add_line(line(vec![
            (Point::new(Mm(MARGIN_X_MM), Mm(self.y)), false),
            (
                Point::new(Mm(PAGE_WIDTH_MM - MARGIN_X_MM), Mm(self.y)),
                false,
            ),
        ]));
        self.y -= 3.0;
    }

    fn block(&mut self, block: &Block) {
        match block {
            Block::Heading(level, text) => {
                self.y -= if *level <= 2 { 5.0 } else { 3.0 };
                self.heading_text(text, *level);
                self.y -= 1.5;
            }
            Block::Paragraph(runs) => {
                self.paragraph(runs, BODY_SIZE, 0.0, 0.0, true);
                self.y -= PARAGRAPH_GAP_MM;
            }
            Block::ListItem { marker, runs } => {
                let mut prefixed = vec![Run {
                    text: format!("{marker} "),
                    style: FontStyle::Roman,
                }];
                prefixed.extend(runs.iter().cloned());
                self.paragraph(&prefixed, BODY_SIZE, 0.0, 5.0, false);
                self.y -= 1.0;
            }
            Block::Quote(runs) => {
                let mut prefixed = vec![Run {
                    text: "\"".into(),
                    style: FontStyle::Italic,
                }];
                prefixed.extend(runs.iter().cloned());
                prefixed.push(Run {
                    text: "\"".into(),
                    style: FontStyle::Italic,
                });
                self.paragraph(&prefixed, 9.5, 7.0, 0.0, false);
                self.y -= PARAGRAPH_GAP_MM;
            }
            Block::Code(lines) => {
                let line_height = 4.2;
                self.ensure_space(line_height * lines.len() as f32 + 4.0);
                for line in lines {
                    self.ensure_space(line_height);
                    let layer = self.layer();
                    layer.set_fill_color(gray(0.12));
                    layer.use_text(
                        sanitize(line).chars().take(120).collect::<String>(),
                        8.0,
                        Mm(MARGIN_X_MM + 3.0),
                        Mm(self.y),
                        &self.fonts.code,
                    );
                    self.y -= line_height;
                }
                self.y -= 2.5;
            }
            Block::Table { header, rows } => {
                self.table(header, rows);
                self.y -= 4.0;
            }
            Block::Rule => {
                self.rule();
                self.y -= 2.0;
            }
        }
    }

    fn heading_text(&mut self, text: &str, level: u8) {
        let size = match level {
            1 => 15.0,
            2 => 13.0,
            3 => 11.5,
            _ => 10.5,
        };
        let runs = vec![Run {
            text: text.to_owned(),
            style: FontStyle::Bold,
        }];
        self.ensure_space(7.0);
        let lines = wrap_runs(&runs, size, CONTENT_WIDTH_MM);
        for line in lines {
            self.ensure_space(6.0);
            let text = line
                .iter()
                .map(|word| {
                    word.runs
                        .iter()
                        .map(|run| run.text.as_str())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join(" ");
            self.layer().set_fill_color(gray(0.08));
            self.layer().use_text(
                sanitize(&text),
                size,
                Mm(MARGIN_X_MM),
                Mm(self.y),
                &self.fonts.bold,
            );
            self.y -= 6.0;
        }
        self.y -= 1.0;
    }

    fn paragraph(
        &mut self,
        runs: &[Run],
        size: f32,
        indent: f32,
        continuation_indent: f32,
        justify: bool,
    ) {
        let width = CONTENT_WIDTH_MM - indent;
        let lines = wrap_runs(runs, size, width);
        let line_count = lines.len();
        for (index, line) in lines.iter().enumerate() {
            self.ensure_space(BODY_LEADING_MM);
            let line_indent = if index == 0 {
                indent
            } else {
                continuation_indent
            };
            let last = index + 1 == line_count;
            self.draw_word_line(
                line,
                size,
                MARGIN_X_MM + line_indent,
                CONTENT_WIDTH_MM - line_indent,
                justify && !last,
            );
            self.y -= BODY_LEADING_MM;
        }
    }

    fn draw_word_line(
        &self,
        words: &[Word],
        size: f32,
        start_x: f32,
        width_mm: f32,
        justify: bool,
    ) {
        if words.is_empty() {
            return;
        }
        let space = if words.iter().all(|word| {
            word.runs
                .iter()
                .all(|run| matches!(run.style, FontStyle::Bold | FontStyle::BoldItalic))
        }) {
            space_width(size) * 1.2
        } else {
            space_width(size)
        };
        let line_width = words.iter().map(|word| word.width).sum::<f32>()
            + space * (words.len().saturating_sub(1) as f32);
        let extra = if justify && line_width < width_mm && words.len() > 1 {
            (width_mm - line_width) / (words.len() - 1) as f32
        } else {
            0.0
        };
        let mut x = start_x;
        let layer = self.layer();
        layer.set_fill_color(gray(0.08));
        for (index, word) in words.iter().enumerate() {
            for run in &word.runs {
                let (font, run_size) = self.font_for(run.style, size);
                layer.use_text(sanitize(&run.text), run_size, Mm(x), Mm(self.y), font);
                x += measure_text(&run.text, run_size, run.style);
            }
            if index + 1 < words.len() {
                x += space + extra;
            }
        }
    }

    fn font_for(&self, style: FontStyle, size: f32) -> (&PdfFontHandle, f32) {
        match style {
            FontStyle::Roman => (&self.fonts.roman, size),
            FontStyle::Bold => (&self.fonts.bold, size),
            FontStyle::Italic => (&self.fonts.italic, size),
            FontStyle::BoldItalic => (&self.fonts.bold_italic, size),
            FontStyle::Code => (&self.fonts.code, size * 0.9),
        }
    }

    fn centered_paragraph(&mut self, text: &str, size: f32, leading: f32, style: FontStyle) -> f32 {
        let runs = vec![Run {
            text: text.to_owned(),
            style,
        }];
        let lines = wrap_runs(&runs, size, CONTENT_WIDTH_MM - 20.0);
        let mut height = 0.0;
        for line in lines {
            let text = line
                .iter()
                .map(|word| {
                    word.runs
                        .iter()
                        .map(|run| run.text.as_str())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join(" ");
            let width = measure_text(&text, size, style);
            let (font, font_size) = self.font_for(style, size);
            self.layer().set_fill_color(gray(0.08));
            self.layer().use_text(
                sanitize(&text),
                font_size,
                Mm((PAGE_WIDTH_MM - width) / 2.0),
                Mm(self.y),
                font,
            );
            self.y -= leading;
            height += leading;
        }
        height
    }

    fn table(&mut self, header: &[Vec<Run>], rows: &[Vec<Vec<Run>>]) {
        if header.is_empty() {
            return;
        }
        let columns = header.len();
        let column_width = CONTENT_WIDTH_MM / columns as f32;
        let all_rows = std::iter::once(header)
            .chain(rows.iter().map(|row| row.as_slice()))
            .collect::<Vec<_>>();
        for (row_index, row) in all_rows.iter().enumerate() {
            let cells = (0..columns)
                .map(|column| {
                    row.get(column).cloned().unwrap_or_else(|| {
                        vec![Run {
                            text: String::new(),
                            style: FontStyle::Roman,
                        }]
                    })
                })
                .collect::<Vec<_>>();
            let wrapped = cells
                .iter()
                .map(|cell| wrap_runs(cell, 8.5, column_width - 3.0))
                .collect::<Vec<_>>();
            let line_count = wrapped.iter().map(Vec::len).max().unwrap_or(1);
            let row_height = line_count as f32 * 4.2 + 2.4;
            if self.y - row_height < MARGIN_BOTTOM_MM {
                self.new_page();
                if row_index > 0 {
                    self.table_header(header, column_width, columns);
                }
            }
            let top = self.y;
            let layer = self.layer();
            layer.set_outline_color(gray(0.62));
            layer.set_outline_thickness(0.2);
            for column in 0..=columns {
                let x = MARGIN_X_MM + column as f32 * column_width;
                layer.add_line(line(vec![
                    (Point::new(Mm(x), Mm(top)), false),
                    (Point::new(Mm(x), Mm(top - row_height)), false),
                ]));
            }
            layer.add_line(line(vec![
                (Point::new(Mm(MARGIN_X_MM), Mm(top)), false),
                (Point::new(Mm(PAGE_WIDTH_MM - MARGIN_X_MM), Mm(top)), false),
            ]));
            layer.add_line(line(vec![
                (Point::new(Mm(MARGIN_X_MM), Mm(top - row_height)), false),
                (
                    Point::new(Mm(PAGE_WIDTH_MM - MARGIN_X_MM), Mm(top - row_height)),
                    false,
                ),
            ]));
            let mut y = top - 4.0;
            for line_index in 0..line_count {
                for (column, cell) in wrapped.iter().enumerate().take(columns) {
                    if let Some(line) = cell.get(line_index) {
                        let mut x = MARGIN_X_MM + column as f32 * column_width + 1.5;
                        for word in line {
                            for run in &word.runs {
                                let style = if row_index == 0 {
                                    FontStyle::Bold
                                } else {
                                    run.style
                                };
                                let (font, size) = self.font_for(style, 8.5);
                                layer.use_text(sanitize(&run.text), size, Mm(x), Mm(y), font);
                                x += measure_text(&run.text, size, style);
                            }
                            x += space_width(8.5);
                        }
                    }
                }
                y -= 4.2;
            }
            self.y -= row_height;
        }
    }

    fn table_header(&mut self, header: &[Vec<Run>], column_width: f32, columns: usize) {
        let row_height = 6.6;
        let top = self.y;
        let layer = self.layer();
        layer.set_outline_color(gray(0.62));
        layer.set_outline_thickness(0.2);
        for column in 0..=columns {
            let x = MARGIN_X_MM + column as f32 * column_width;
            layer.add_line(line(vec![
                (Point::new(Mm(x), Mm(top)), false),
                (Point::new(Mm(x), Mm(top - row_height)), false),
            ]));
        }
        layer.add_line(line(vec![
            (Point::new(Mm(MARGIN_X_MM), Mm(top)), false),
            (Point::new(Mm(PAGE_WIDTH_MM - MARGIN_X_MM), Mm(top)), false),
        ]));
        for (column, cell) in header.iter().enumerate() {
            let mut x = MARGIN_X_MM + column as f32 * column_width + 1.5;
            for word in wrap_runs(cell, 8.5, column_width - 3.0)
                .first()
                .into_iter()
                .flatten()
            {
                for run in &word.runs {
                    let (font, size) = self.font_for(FontStyle::Bold, 8.5);
                    layer.use_text(sanitize(&run.text), size, Mm(x), Mm(top - 4.0), font);
                    x += measure_text(&run.text, size, FontStyle::Bold);
                }
                x += space_width(8.5);
            }
        }
        self.y -= row_height;
    }

    fn references(&mut self, references: &[WebEvidence], date: &str) {
        if references.is_empty() {
            return;
        }
        self.y -= 2.0;
        self.heading_text("References", 2);
        for (index, source) in references.iter().enumerate() {
            let text = reference_line(index + 1, source, date);
            let runs = vec![Run {
                text,
                style: FontStyle::Roman,
            }];
            self.paragraph(&runs, 8.6, 0.0, 7.0, false);
            self.y -= 1.0;
        }
    }

    fn ensure_space(&mut self, height: f32) {
        if self.y - height < MARGIN_BOTTOM_MM {
            self.new_page();
        }
    }

    fn finish(self) -> Result<Vec<u8>, String> {
        let mut doc = PdfDocument::new(&self.title);
        doc.metadata.info.author = "EggUI Deep Research".to_string();
        doc.metadata.info.creator = "EggUI".to_string();
        doc.metadata.info.producer = "EggUI".to_string();
        doc.pages = self
            .pages
            .into_inner()
            .into_iter()
            .map(|ops| PdfPage::new(Mm(PAGE_WIDTH_MM), Mm(PAGE_HEIGHT_MM), ops))
            .collect();
        let mut warnings = Vec::new();
        let bytes = doc.save(&PdfSaveOptions::default(), &mut warnings);
        if !warnings.is_empty() {
            tracing::warn!(
                warning_count = warnings.len(),
                "Research PDF was written with layout warnings."
            );
        }
        Ok(bytes)
    }
}

fn wrap_runs(runs: &[Run], size: f32, width_mm: f32) -> Vec<Vec<Word>> {
    let words = words(runs, size);
    if words.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::<Vec<Word>>::new();
    let mut current = Vec::<Word>::new();
    let mut current_width = 0.0;
    let space = space_width(size);
    for word in words {
        if current.is_empty() {
            if word.width > width_mm {
                let mut parts = split_long_word(&word, size, width_mm);
                if let Some(last) = parts.pop() {
                    lines.extend(parts.into_iter().map(|part| vec![part]));
                    current_width = last.width;
                    current.push(last);
                }
            } else {
                current_width = word.width;
                current.push(word);
            }
            continue;
        }
        if current_width + space + word.width <= width_mm {
            current_width += space + word.width;
            current.push(word);
        } else {
            lines.push(std::mem::take(&mut current));
            if word.width > width_mm {
                let mut parts = split_long_word(&word, size, width_mm);
                if let Some(last) = parts.pop() {
                    lines.extend(parts.into_iter().map(|part| vec![part]));
                    current_width = last.width;
                    current.push(last);
                } else {
                    current_width = 0.0;
                }
            } else {
                current_width = word.width;
                current.push(word);
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn words(runs: &[Run], size: f32) -> Vec<Word> {
    let mut words = Vec::<Word>::new();
    let mut current = Vec::<Run>::new();
    let flush = |current: &mut Vec<Run>, words: &mut Vec<Word>| {
        if current.is_empty() {
            return;
        }
        let width = current
            .iter()
            .map(|run| measure_text(&run.text, size, run.style))
            .sum();
        words.push(Word {
            runs: std::mem::take(current),
            width,
        });
    };
    for run in runs {
        let mut text = String::new();
        for ch in run.text.chars() {
            if ch.is_whitespace() {
                if !text.is_empty() {
                    current.push(Run {
                        text: std::mem::take(&mut text),
                        style: run.style,
                    });
                }
                flush(&mut current, &mut words);
            } else {
                text.push(ch);
            }
        }
        if !text.is_empty() {
            current.push(Run {
                text,
                style: run.style,
            });
        }
    }
    flush(&mut current, &mut words);
    words
}

fn split_long_word(word: &Word, size: f32, width_mm: f32) -> Vec<Word> {
    let mut parts = Vec::<Word>::new();
    let mut runs = Vec::<Run>::new();
    let mut current_width = 0.0;
    for run in &word.runs {
        for ch in run.text.chars() {
            let char_width = measure_text(&ch.to_string(), size, run.style);
            if current_width + char_width > width_mm && !runs.is_empty() {
                parts.push(Word {
                    runs: std::mem::take(&mut runs),
                    width: current_width,
                });
                current_width = 0.0;
            }
            if let Some(last) = runs.last_mut().filter(|last| last.style == run.style) {
                last.text.push(ch);
            } else {
                runs.push(Run {
                    text: ch.to_string(),
                    style: run.style,
                });
            }
            current_width += char_width;
        }
    }
    if !runs.is_empty() {
        parts.push(Word {
            runs,
            width: current_width,
        });
    }
    parts
}

fn space_width(size: f32) -> f32 {
    measure_text(" ", size, FontStyle::Roman)
}

fn measure_text(value: &str, size: f32, style: FontStyle) -> f32 {
    value.chars().map(|ch| char_width(ch, style)).sum::<f32>() * size * MM_PER_PT / 1000.0
}

fn char_width(ch: char, style: FontStyle) -> f32 {
    if style == FontStyle::Code {
        return 600.0;
    }
    let width = match ch {
        ' ' => 250.0,
        '!' | '\'' | '(' | ')' | ',' | '.' | ':' | ';' | '[' | ']' | '`' => 278.0,
        '"' | '/' | '\\' => 278.0,
        '-' => 333.0,
        '0'..='9' => 500.0,
        '?' => 444.0,
        '@' => 921.0,
        'A' | 'D' | 'H' | 'I' | 'K' | 'N' | 'O' | 'U' | 'V' | 'X' | 'Y' => 722.0,
        'B' | 'C' | 'E' | 'F' | 'L' | 'P' | 'R' | 'S' | 'T' | 'Z' => 611.0,
        'G' => 722.0,
        'J' => 389.0,
        'M' => 889.0,
        'Q' => 722.0,
        'W' => 944.0,
        'a' | 'c' | 'e' | 'o' | 'b' | 'd' | 'g' | 'h' | 'k' | 'n' | 'p' | 'q' | 'u' | 'v' | 'x'
        | 'y' => 500.0,
        'f' | 'l' | 'r' | 't' => 333.0,
        'i' | 'j' => 278.0,
        'm' => 778.0,
        's' => 389.0,
        'w' => 722.0,
        'z' => 444.0,
        _ => 500.0,
    };
    if matches!(style, FontStyle::Bold | FontStyle::BoldItalic) {
        width * 1.02
    } else {
        width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(id: &str, title: &str, url: &str) -> WebEvidence {
        WebEvidence {
            id: id.into(),
            conversation_id: "conversation".into(),
            title: title.into(),
            url: url.into(),
            snippet: String::new(),
            trust: "external_untrusted".into(),
            content_snapshot: None,
            snapshot_sha256: None,
            created_at_ms: 0,
            fetched_at_ms: None,
        }
    }

    fn failed_audit() -> eggui_core::ResearchAudit {
        eggui_core::ResearchAudit {
            claims_checked: 4,
            claims_flagged: 3,
            unknown_citations: 2,
            uncited_paragraphs: 1,
            numeric_mismatches: 2,
            passed: false,
            issues: vec!["fixture issue".into()],
        }
    }

    fn passed_audit() -> eggui_core::ResearchAudit {
        eggui_core::ResearchAudit {
            claims_checked: 4,
            claims_flagged: 0,
            unknown_citations: 0,
            uncited_paragraphs: 0,
            numeric_mismatches: 0,
            passed: true,
            issues: Vec::new(),
        }
    }

    #[test]
    fn failed_audit_notice_names_the_issue_count_and_is_idempotent() {
        let audit = failed_audit();
        let before_downgrade =
            verification_notice(ResearchPaperVerification::Verified, Some(&audit)).unwrap();
        assert!(before_downgrade.contains("Report status: draft."));
        assert!(before_downgrade.contains("5 unresolved issues"));
        assert!(before_downgrade.contains("not verified"));
        assert!(before_downgrade.contains("not confirmed"));
        assert!(before_downgrade.chars().count() <= 400);
        assert_eq!(
            Some(before_downgrade),
            verification_notice(ResearchPaperVerification::Draft, Some(&audit))
        );
    }

    #[test]
    fn verified_report_with_a_passing_audit_has_no_notice() {
        let audit = passed_audit();
        assert_eq!(
            verification_notice(ResearchPaperVerification::Verified, Some(&audit)),
            None
        );
        assert_eq!(
            verification_notice(ResearchPaperVerification::Verified, None),
            None
        );
    }

    #[test]
    fn with_verification_notice_leaves_verified_body_unchanged() {
        let body = "Pristine report body.";
        assert_eq!(
            with_verification_notice(body, ResearchPaperVerification::Verified, None),
            body
        );
    }

    #[test]
    fn prepare_report_adds_notice_to_markdown_export_and_pdf_body() {
        let audit = failed_audit();
        let report = prepare_report(
            "# A Report\n\n## Abstract\n\nAn abstract.\n\n## Findings\n\nA claim.",
            "fallback",
            &[],
            0,
            ResearchPaperVerification::Verified,
            Some(audit),
        )
        .unwrap();
        assert_eq!(report.verification, ResearchPaperVerification::Draft);
        let notice = verification_notice(report.verification, report.audit.as_ref()).unwrap();
        assert!(report.markdown.starts_with(&notice));
        assert!(
            report
                .export_markdown
                .starts_with(&format!("# A Report\n\n{notice}\n\n"))
        );
        let document = lopdf::Document::load_mem(&report.pdf).unwrap();
        let body_page = document.extract_text(&[2]).unwrap();
        // The PDF wraps the notice across lines, so the extracted text is
        // compared with its whitespace collapsed.
        let squash =
            |value: &str| -> String { value.split_whitespace().collect::<Vec<_>>().join(" ") };
        assert!(
            squash(&body_page).contains(&squash(&notice)),
            "the notice is missing from the PDF body: {body_page}"
        );
    }

    #[test]
    fn heading_inline_text_preserves_word_spaces() {
        assert_eq!(
            plain_inline("2. Background and Related Work"),
            "2. Background and Related Work"
        );
        let words = words(
            &[Run {
                text: "2. Background and Related Work".into(),
                style: FontStyle::Bold,
            }],
            13.0,
        );
        assert_eq!(
            words
                .iter()
                .map(|word| {
                    word.runs
                        .iter()
                        .map(|run| run.text.as_str())
                        .collect::<String>()
                })
                .collect::<Vec<_>>(),
            ["2.", "Background", "and", "Related", "Work"]
        );
    }

    #[test]
    fn long_abstract_and_keywords_stay_on_the_cover_page() {
        let sources = vec![evidence("src_a", "Alpha", "https://alpha.example/a")];
        let abstract_text =
            "This report examines the available evidence and its limitations. ".repeat(40);
        let report = prepare_report(
            &format!(
                "# A Detailed Report\n\n## Abstract\n\n{abstract_text}\n\n**Keywords:** evidence, verification, academic report\n\n## 1. Introduction\n\nBody [source:src_a].\n"
            ),
            "fallback",
            &sources,
            0,
            ResearchPaperVerification::Verified,
            None,
        )
        .unwrap();
        let document = lopdf::Document::load_mem(&report.pdf).unwrap();
        let cover = document.extract_text(&[1]).unwrap();
        assert!(cover.contains("Keywords:"));
        assert!(cover.contains("A Detailed Report"));
    }

    #[test]
    fn citations_are_numbered_and_references_are_generated() {
        let sources = vec![
            evidence("src_a", "Alpha source", "https://alpha.example/a"),
            evidence("src_b", "Beta source", "https://beta.example/b"),
        ];
        let report = prepare_report(
            "# A Report\n\n## Abstract\n\nThis is an abstract.\n\n## Findings\n\nAlpha says one thing [source:src_a]. Beta says another [source:src_b].\n\n## References\n\n[1] Ignored.",
            "fallback",
            &sources,
            0,
            ResearchPaperVerification::Verified,
            None,
        )
        .unwrap();
        assert_eq!(report.title, "A Report");
        assert_eq!(report.cited_sources, 2);
        assert!(report.markdown.contains("[source:src_a]"));
        assert!(!report.markdown.contains("Ignored"));
        assert!(report.pdf.starts_with(b"%PDF-"));
        assert!(report.pdf.len() > 1_000);
    }

    #[test]
    fn unknown_citations_are_removed() {
        let sources = vec![evidence("src_a", "Alpha", "https://alpha.example/a")];
        let report = prepare_report(
            "# Report\n\nKnown [source:src_a]. Unknown [source:invented].",
            "fallback",
            &sources,
            0,
            ResearchPaperVerification::Draft,
            None,
        )
        .unwrap();
        assert_eq!(report.unknown_citations, 1);
        assert!(!report.markdown.contains("invented"));
        assert_eq!(report.cited_sources, 1);
    }

    #[test]
    fn export_markdown_uses_pdf_citation_numbers_and_reference_order() {
        let sources = vec![
            evidence("src_a", "Alpha source", "https://alpha.example/a"),
            evidence("src_b", "Beta source", "https://beta.example/b"),
        ];
        let report = prepare_report(
            "# A Report\n\n## Abstract\n\nAn abstract.\n\n**Keywords:** evidence, export\n\n## Findings\n\nBeta first [source:src_b]. Alpha second [source:src_a].\n",
            "fallback",
            &sources,
            0,
            ResearchPaperVerification::Verified,
            None,
        )
        .unwrap();
        assert!(report.export_markdown.starts_with("# A Report\n"));
        assert!(report.export_markdown.contains("## Abstract"));
        assert!(
            report
                .export_markdown
                .contains("**Keywords:** evidence, export")
        );
        assert!(report.export_markdown.contains("Beta first [1]."));
        assert!(report.export_markdown.contains("Alpha second [2]."));
        assert!(report.export_markdown.contains("\n## References\n"));
        assert!(!report.export_markdown.contains("[source:"));
        let first = report
            .export_markdown
            .find("[1] \"Beta source\". beta.example. https://beta.example/b. Accessed 1970-01-01.")
            .expect("the first-used source is reference one");
        let second = report
            .export_markdown
            .find("[2] \"Alpha source\". alpha.example. https://alpha.example/a. Accessed 1970-01-01.")
            .expect("the second-used source is reference two");
        assert!(first < second);
        assert_eq!(report.cited_sources, 2);
    }

    #[test]
    fn export_markdown_removes_unknown_citations_and_keeps_the_reference_order() {
        let sources = vec![evidence("src_a", "Alpha", "https://alpha.example/a")];
        let report = prepare_report(
            "# Report\n\nKnown [source:src_a]. Unknown [source:invented].",
            "fallback",
            &sources,
            0,
            ResearchPaperVerification::Draft,
            None,
        )
        .unwrap();
        assert!(report.export_markdown.contains("Known [1]."));
        assert!(!report.export_markdown.contains("invented"));
        assert!(!report.export_markdown.contains("[source:"));
        assert!(
            report
                .export_markdown
                .contains("[1] \"Alpha\". alpha.example.")
        );
    }

    #[test]
    fn export_markdown_without_citations_uses_the_reviewed_source_bibliography() {
        let sources = vec![
            evidence("src_b", "Beta", "https://beta.example/b"),
            evidence("src_a", "Alpha", "https://alpha.example/a"),
        ];
        let report = prepare_report(
            "# Report\n\nNo citations here.",
            "fallback",
            &sources,
            0,
            ResearchPaperVerification::Verified,
            None,
        )
        .unwrap();
        assert!(report.export_markdown.contains("\n## References\n"));
        let alpha = report
            .export_markdown
            .find("[1] \"Alpha\". alpha.example.")
            .expect("reviewed sources are sorted by domain");
        let beta = report
            .export_markdown
            .find("[2] \"Beta\". beta.example.")
            .expect("reviewed sources are sorted by domain");
        assert!(alpha < beta);
    }

    #[test]
    fn export_markdown_without_evidence_omits_the_reference_section() {
        let report = prepare_report(
            "# Report\n\nA claim without evidence.",
            "fallback",
            &[],
            0,
            ResearchPaperVerification::Draft,
            None,
        )
        .unwrap();
        assert!(!report.export_markdown.contains("## References"));
        assert!(!report.export_markdown.contains("[source:"));
    }

    #[test]
    fn attachment_names_share_the_slug_and_use_the_format_extension() {
        assert_eq!(attachment_name("A Report!", 0), "a-report-1970-01-01.pdf");
        assert_eq!(
            markdown_attachment_name("A Report!", 0),
            "a-report-1970-01-01.md"
        );
        assert_eq!(
            markdown_attachment_name("", 0),
            "research-report-1970-01-01.md"
        );
        assert_eq!(
            attachment_name(&"x".repeat(120), 0).chars().count(),
            format!("{}-1970-01-01.pdf", "x".repeat(72)).chars().count()
        );
    }

    #[test]
    fn reference_line_matches_the_pdf_reference_shape() {
        let line = reference_line(
            3,
            &evidence("src_a", "Alpha source.", "https://www.alpha.example/a"),
            "2026-11-10",
        );
        assert_eq!(
            line,
            "[3] \"Alpha source\". alpha.example. https://www.alpha.example/a. Accessed 2026-11-10."
        );
    }
}
