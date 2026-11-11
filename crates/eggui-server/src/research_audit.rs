//! Deterministic citation audit for deep-research reports (ADR-0013, M008).
//!
//! The audit is a heuristic, not a truth guarantee. It checks four things that
//! a rewrite-only verification pass cannot prove: citation IDs are known, every
//! factual paragraph in the findings/discussion sections carries a citation,
//! every number or date in a cited sentence appears in a cited evidence card,
//! and any rendered numeric reference list is in first-use order without
//! duplicates. Only a clean audit may accompany `verified`.

use std::collections::{HashMap, HashSet};

use eggui_core::ResearchAudit;

const MAX_ISSUES: usize = 12;
const MAX_ISSUE_CHARS: usize = 160;
const MIN_FACTUAL_PARAGRAPH_CHARS: usize = 40;
const MIN_CLAIM_WORDS: usize = 5;

/// Audits `markdown` against `evidence` pairs of `(source_id, card text)`.
/// The card text is the exact bounded excerpt the writer received.
pub fn audit_report(markdown: &str, evidence: &[(String, String)]) -> ResearchAudit {
    let sources: HashMap<&str, String> = evidence
        .iter()
        .map(|(id, text)| (id.as_str(), text.to_lowercase()))
        .collect();
    let mut audit = ResearchAudit::default();
    let mut issues = Vec::new();
    let mut issue_set = HashSet::new();
    let mut reference_order_ok = true;
    let mut first_use = HashSet::new();
    let mut expected_reference = 1usize;
    let mut duplicate_references = 0usize;

    // Heading stack (level, lowercased text). A paragraph's section is the
    // joined ancestor path, so an ancestor `Findings`/`Discussion`/`Results`/
    // `Analysis`/`Implication` heading keeps applying under nested subsections.
    let mut heading_stack: Vec<(usize, String)> = Vec::new();
    let mut section_path = String::new();
    let mut in_code = false;
    let mut in_references = false;
    let mut paragraph = String::new();
    let mut paragraph_section = String::new();
    let mut reference_ids = HashSet::new();

    let flush = |paragraph: &mut String,
                 paragraph_section: &str,
                 audit: &mut ResearchAudit,
                 issues: &mut Vec<String>,
                 issue_set: &mut HashSet<String>| {
        let text = paragraph.trim();
        if text.is_empty() {
            return;
        }
        let sentence_list = sentences(text);
        let has_citation = sentence_list.iter().any(|sentence| {
            citations(sentence)
                .iter()
                .any(|id| sources.contains_key(id))
        });
        if is_factual_section(paragraph_section)
            && !has_citation
            && plain_chars(text) >= MIN_FACTUAL_PARAGRAPH_CHARS
        {
            audit.uncited_paragraphs = audit.uncited_paragraphs.saturating_add(1);
            push_issue(
                issues,
                issue_set,
                format!("uncited paragraph in {paragraph_section}"),
            );
        }
        for sentence in sentence_list {
            let ids = citations(&sentence);
            if ids.is_empty() {
                continue;
            }
            let words = sentence.split_whitespace().count();
            if words < MIN_CLAIM_WORDS {
                continue;
            }
            audit.claims_checked = audit.claims_checked.saturating_add(1);
            let mut flagged = false;
            for id in &ids {
                if !sources.contains_key(id) {
                    audit.unknown_citations = audit.unknown_citations.saturating_add(1);
                    push_issue(issues, issue_set, format!("unknown citation: {id}"));
                    flagged = true;
                }
            }
            // Citation tokens stay in the sentence for coverage and unknown-ID
            // checks, but an ID is never numeric evidence: `src_<hex>` would
            // otherwise contribute its hex digits as unsupported numbers.
            for token in numeric_tokens(&remove_citations(&sentence)) {
                let supported = ids.iter().filter_map(|id| sources.get(id)).any(|text| {
                    text.contains(&token.normalized)
                        || compact_digits(text).contains(&token.compact)
                });
                if !supported {
                    audit.numeric_mismatches = audit.numeric_mismatches.saturating_add(1);
                    push_issue(
                        issues,
                        issue_set,
                        format!("numeric mismatch: {}", token.raw),
                    );
                    flagged = true;
                }
            }
            if flagged {
                audit.claims_flagged = audit.claims_flagged.saturating_add(1);
            }
        }
        paragraph.clear();
    };

    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        if trimmed.starts_with('#') {
            flush(
                &mut paragraph,
                &paragraph_section,
                &mut audit,
                &mut issues,
                &mut issue_set,
            );
            let heading = trimmed.trim_start_matches('#').trim().to_lowercase();
            let level = trimmed.chars().take_while(|ch| *ch == '#').count();
            while heading_stack
                .last()
                .is_some_and(|(stack_level, _)| *stack_level >= level)
            {
                heading_stack.pop();
            }
            if !heading.is_empty() {
                heading_stack.push((level, heading.clone()));
            }
            section_path = heading_stack
                .iter()
                .map(|(_, text)| text.as_str())
                .collect::<Vec<_>>()
                .join(" > ");
            in_references = heading.contains("reference")
                || heading.contains("bibliography")
                || heading.contains("works cited");
            paragraph_section = section_path.clone();
            continue;
        }
        if in_references {
            for id in citations(line) {
                if !reference_ids.insert(id.to_owned()) {
                    duplicate_references = duplicate_references.saturating_add(1);
                    push_issue(
                        &mut issues,
                        &mut issue_set,
                        format!("duplicate reference: {id}"),
                    );
                }
            }
        }
        // Numeric reference markers in a rendered report must appear in
        // first-use order starting at 1.
        for marker in numeric_markers(line) {
            if first_use.insert(marker) && marker != expected_reference {
                reference_order_ok = false;
            }
            if marker == expected_reference {
                expected_reference += 1;
            }
        }
        if trimmed.is_empty() {
            flush(
                &mut paragraph,
                &paragraph_section,
                &mut audit,
                &mut issues,
                &mut issue_set,
            );
            continue;
        }
        if paragraph.is_empty() {
            paragraph_section = section_path.clone();
        }
        paragraph.push_str(line);
        paragraph.push('\n');
    }
    flush(
        &mut paragraph,
        &paragraph_section,
        &mut audit,
        &mut issues,
        &mut issue_set,
    );

    if !reference_order_ok {
        push_issue(
            &mut issues,
            &mut issue_set,
            "reference numbering is not in first-use order".to_owned(),
        );
        audit.claims_flagged = audit.claims_flagged.saturating_add(1);
    }
    if duplicate_references > 0 {
        audit.claims_flagged = audit
            .claims_flagged
            .saturating_add(duplicate_references as u32);
    }
    audit.issues = issues;
    audit.passed = audit.unknown_citations == 0
        && audit.uncited_paragraphs == 0
        && audit.numeric_mismatches == 0
        && reference_order_ok
        && duplicate_references == 0;
    audit
}

fn push_issue(issues: &mut Vec<String>, issue_set: &mut HashSet<String>, issue: String) {
    if issues.len() >= MAX_ISSUES {
        return;
    }
    let bounded = issue.chars().take(MAX_ISSUE_CHARS).collect::<String>();
    if issue_set.insert(bounded.clone()) {
        issues.push(bounded);
    }
}

/// `section` is the joined heading path (`ancestor > ... > current`), so a
/// nested `### 4.1 Concurrency` under `## 4. Findings and Analysis` still
/// matches on its ancestor.
fn is_factual_section(section: &str) -> bool {
    section.contains("finding")
        || section.contains("discussion")
        || section.contains("results")
        || section.contains("analysis")
        || section.contains("implication")
}

fn plain_chars(text: &str) -> usize {
    text.chars().filter(|ch| ch.is_alphanumeric()).count()
}

/// Sentence boundaries without a regex dependency. A `[source:ID]` token that
/// follows the terminal period belongs to the sentence it supports, so a pure
/// citation fragment is re-attached instead of becoming a citation-only claim.
fn sentences(paragraph: &str) -> Vec<String> {
    let mut raw = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = paragraph.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        current.push(ch);
        let boundary = matches!(ch, '.' | '!' | '?')
            && chars
                .get(index + 1)
                .is_none_or(|next| next.is_whitespace() || *next == '|');
        if boundary {
            raw.push(current.trim().to_owned());
            current.clear();
        }
        index += 1;
    }
    if !current.trim().is_empty() {
        raw.push(current.trim().to_owned());
    }
    let mut merged: Vec<String> = Vec::new();
    for segment in raw {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        if remove_citations(segment).trim().is_empty() && !merged.is_empty() {
            if let Some(last) = merged.last_mut() {
                last.push(' ');
                last.push_str(segment);
            }
            continue;
        }
        let (leading, rest) = split_leading_citations(segment);
        if !leading.is_empty()
            && !merged.is_empty()
            && let Some(last) = merged.last_mut()
        {
            last.push(' ');
            last.push_str(&leading);
        }
        if rest.trim().is_empty() {
            continue;
        }
        merged.push(rest.trim().to_owned());
    }
    merged
}

/// Removes every `[source:ID]` token, used only for sentence segmentation.
fn remove_citations(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("[source:") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 8..];
        match after.find(']') {
            Some(end) if is_evidence_id(&after[..end]) => {
                rest = &after[end + 1..];
            }
            _ => {
                out.push_str(&rest[start..start + 8]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Splits one or more leading citation tokens from the rest of a segment.
fn split_leading_citations(segment: &str) -> (String, String) {
    let mut leading = String::new();
    let mut rest = segment.trim_start();
    while rest.starts_with("[source:") {
        let after = &rest[8..];
        let Some(end) = after.find(']') else {
            break;
        };
        if !is_evidence_id(&after[..end]) {
            break;
        }
        if !leading.is_empty() {
            leading.push(' ');
        }
        leading.push_str(&rest[..8 + end + 1]);
        rest = rest[8 + end + 1..].trim_start();
    }
    (leading, rest.to_owned())
}

/// Exact `[source:ID]` citations in one pass.
fn citations(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[source:") {
        let after = &rest[start + 8..];
        let Some(end) = after.find(']') else {
            break;
        };
        let id = &after[..end];
        if is_evidence_id(id) {
            out.push(id);
        }
        rest = &after[end + 1..];
    }
    out
}

fn is_evidence_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// One numeric or date token worth auditing. Single digits without a decimal,
/// percent sign, or thousands separator are ignored to avoid list ordinals.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NumberToken {
    raw: String,
    normalized: String,
    compact: String,
}

fn numeric_tokens(text: &str) -> Vec<NumberToken> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !chars[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        let mut seen_dot = false;
        let mut seen_comma = false;
        while index < chars.len() {
            let ch = chars[index];
            if ch.is_ascii_digit() {
                index += 1;
            } else if ch == ',' && !seen_comma && !seen_dot {
                seen_comma = true;
                index += 1;
            } else if ch == '.' && !seen_dot {
                seen_dot = true;
                index += 1;
            } else {
                break;
            }
        }
        let mut raw = chars[start..index].iter().collect::<String>();
        while raw.ends_with('.') || raw.ends_with(',') {
            raw.pop();
            index -= 1;
        }
        let percent = chars.get(index) == Some(&'%');
        if percent {
            raw.push('%');
        }
        let digits = raw.chars().filter(char::is_ascii_digit).count();
        let significant = digits >= 2 || seen_dot || seen_comma || percent;
        if !significant {
            index += usize::from(percent);
            continue;
        }
        let normalized = raw.to_lowercase();
        let compact = compact_digits(&normalized);
        out.push(NumberToken {
            raw,
            normalized,
            compact,
        });
        index += usize::from(percent);
    }
    out
}

/// Removes thousands separators and whitespace so `1,200` matches `1200`.
fn compact_digits(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != ',' && *ch != '\u{00a0}')
        .collect()
}

/// `[3]` style rendered reference markers, excluding `[source:...]`.
fn numeric_markers(line: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(']') else {
            break;
        };
        let inner = &after[..end];
        if !inner.is_empty()
            && inner.len() <= 4
            && inner.chars().all(|ch| ch.is_ascii_digit())
            && let Ok(number) = inner.parse::<usize>()
        {
            out.push(number);
        }
        rest = &after[end + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(id: &str, text: &str) -> (String, String) {
        (id.to_owned(), text.to_owned())
    }

    fn report(body: &str) -> String {
        format!(
            "# Audit Fixture\n\n## Abstract\n\nA short abstract with one citation [source:src_a].\n\n## 4. Findings and Analysis\n\n{body}\n\n## 5. Discussion\n\nA bounded discussion with a citation [source:src_b].\n\n## 7. Conclusion\n\nDone.\n"
        )
    }

    #[test]
    fn clean_report_passes() {
        let audit = audit_report(
            &report(
                "The documented throughput was 1,200 requests per second [source:src_a]. The independent run agreed [source:src_b].",
            ),
            &[
                evidence("src_a", "throughput 1,200 requests per second"),
                evidence("src_b", "independent run agreed"),
            ],
        );
        assert!(audit.passed, "{audit:?}");
        assert_eq!(audit.unknown_citations, 0);
        assert_eq!(audit.uncited_paragraphs, 0);
        assert_eq!(audit.numeric_mismatches, 0);
        assert!(audit.claims_checked >= 2);
    }

    #[test]
    fn unknown_citation_fails_the_audit() {
        let audit = audit_report(
            &report("A claim cites a missing source [source:src_missing]."),
            &[
                evidence("src_a", "throughput 1,200 requests per second"),
                evidence("src_b", "a bounded discussion"),
            ],
        );
        assert!(!audit.passed);
        assert_eq!(audit.unknown_citations, 1);
        assert!(
            audit
                .issues
                .iter()
                .any(|issue| issue.contains("src_missing"))
        );
    }

    #[test]
    fn uncited_factual_paragraph_fails_the_audit() {
        let audit = audit_report(
            &report(
                "This paragraph states a substantial factual observation without any citation at all.",
            ),
            &[
                evidence("src_a", "throughput 1,200 requests per second"),
                evidence("src_b", "a bounded discussion"),
            ],
        );
        assert!(!audit.passed, "{audit:?}");
        assert_eq!(audit.uncited_paragraphs, 1, "{audit:?}");
    }

    #[test]
    fn wrong_number_and_date_fail_the_audit() {
        let audit = audit_report(
            &report("The measured throughput was 9,999 requests in 2019 [source:src_a]."),
            &[
                evidence("src_a", "throughput 1,200 requests per second in 2024"),
                evidence("src_b", "a bounded discussion"),
            ],
        );
        assert!(!audit.passed);
        assert_eq!(audit.numeric_mismatches, 2);
    }

    #[test]
    fn duplicate_reference_and_reference_order_are_flagged() {
        let markdown = "# Report\n\n## 4. Findings\n\nA claim [source:src_a].\n\n## References\n\n[source:src_a]\n[source:src_a]\n\n[2] then [1]\n";
        let audit = audit_report(markdown, &[evidence("src_a", "a claim")]);
        assert!(!audit.passed);
        assert!(
            audit
                .issues
                .iter()
                .any(|issue| issue.contains("duplicate reference"))
        );
        assert!(
            audit
                .issues
                .iter()
                .any(|issue| issue.contains("first-use order"))
        );
    }

    #[test]
    fn trailing_citation_supports_the_preceding_sentence() {
        let audit = audit_report(
            &report("The measured throughput was 9,999 requests per second. [source:src_a]"),
            &[
                evidence("src_a", "throughput 1,200 requests per second"),
                evidence("src_b", "a bounded discussion"),
            ],
        );
        assert_eq!(audit.numeric_mismatches, 1, "{audit:?}");
        assert!(audit.claims_checked >= 1, "{audit:?}");
        assert!(!audit.passed, "{audit:?}");
    }

    #[test]
    fn numbers_in_uncited_sentences_are_not_numeric_mismatches() {
        let audit = audit_report(
            &report("The sample covered 12 independent deployments with no citation."),
            &[
                evidence("src_a", "throughput 1,200 requests per second"),
                evidence("src_b", "a bounded discussion"),
            ],
        );
        assert_eq!(audit.numeric_mismatches, 0);
        assert_eq!(audit.uncited_paragraphs, 1);
    }

    #[test]
    fn hex_citation_ids_are_not_numeric_evidence() {
        // The only digits in the whole document are inside `[source:src_<hex>]`
        // tokens; the ID must never be parsed as a numeric claim.
        let audit = audit_report(
            &report(
                "The official guide describes the documented behavior without measurements [source:src_9778070202700542].",
            ),
            &[
                evidence("src_a", "a short abstract with one citation"),
                evidence("src_b", "a bounded discussion with a citation"),
                evidence(
                    "src_9778070202700542",
                    "the official guide describes the documented behavior without measurements",
                ),
            ],
        );
        assert_eq!(audit.numeric_mismatches, 0, "{audit:?}");
        assert!(audit.passed, "{audit:?}");
        assert!(audit.claims_checked >= 1, "{audit:?}");
    }

    #[test]
    fn genuine_unsupported_number_next_to_a_hex_id_is_still_flagged() {
        let audit = audit_report(
            &report(
                "The measured throughput was 9,999 requests per second [source:src_b605caf35cbbf8a8].",
            ),
            &[
                evidence("src_a", "a short abstract with one citation"),
                evidence("src_b", "a bounded discussion with a citation"),
                evidence(
                    "src_b605caf35cbbf8a8",
                    "throughput 1,200 requests per second",
                ),
            ],
        );
        assert_eq!(audit.numeric_mismatches, 1, "{audit:?}");
        assert!(
            audit.issues.iter().any(|issue| issue.contains("9,999")),
            "{audit:?}"
        );
        // No hex fragment from the citation ID may appear as an issue.
        assert!(
            !audit.issues.iter().any(|issue| issue.contains("605")),
            "{audit:?}"
        );
    }

    #[test]
    fn uncited_paragraph_under_a_nested_factual_subsection_is_counted() {
        let markdown = "# Audit Fixture\n\n## 4. Findings and Analysis\n\n### 4.1 Concurrency\n\nThis subsection states a substantial factual observation without any citation at all.\n\n### 4.2 Durability\n\nThe durability result was documented in the reference [source:src_a].\n";
        let audit = audit_report(
            markdown,
            &[evidence(
                "src_a",
                "the durability result was documented in the reference",
            )],
        );
        assert_eq!(audit.uncited_paragraphs, 1, "{audit:?}");
        assert!(
            audit
                .issues
                .iter()
                .any(|issue| issue.contains("4.1 concurrency")),
            "{audit:?}"
        );
        assert!(!audit.passed, "{audit:?}");
    }

    #[test]
    fn heading_level_jumps_reset_the_section_path() {
        let markdown = "# Audit Fixture\n\n## 4. Findings and Analysis\n\n### 4.1 Concurrency\n\nA deeper uncited statement long enough to count as a factual paragraph here.\n\n#### 4.1.1 Scheduler details\n\nAnother uncited statement long enough to count as a factual paragraph too.\n\n### 4.2 Durability\n\nA third uncited statement long enough to count as a factual paragraph indeed.\n\n## 5. Method\n\nA paragraph outside the factual tree that is long enough but should not be counted at all.\n\n## 6. Results\n\n#### 6.0.1 Jumped level\n\nA jumped-level uncited statement long enough to count as a factual paragraph.\n";
        let audit = audit_report(markdown, &[]);
        assert_eq!(audit.uncited_paragraphs, 4, "{audit:?}");
    }

    #[test]
    fn fenced_code_headings_do_not_change_the_section_path() {
        let markdown = "# Audit Fixture\n\n## 4. Findings\n\n```\n## Not a heading\nAn uncited line inside the fence.\n```\n\nThis paragraph is still under Findings and has no citation at all.\n";
        let audit = audit_report(markdown, &[]);
        assert_eq!(audit.uncited_paragraphs, 1, "{audit:?}");
    }
}
