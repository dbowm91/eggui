//! Shared retrieval-query normalisation (Integration M018).
//!
//! The loop used to build its search queries from the user's own words in three
//! separate places, and the copies drifted. This module is the single copy:
//! a conversational string becomes a keyword-shaped query, and both the
//! ordinary research worker and the deep-research gap round call it.

/// Maximum number of words a keyword query may carry.
pub const MAX_QUERY_WORDS: usize = 16;

/// Maximum characters in one keyword term.
pub const MAX_TERM_CHARS: usize = 48;

/// Function words and question words that carry no retrieval signal.
const STOP_WORDS: &[&str] = &[
    "a", "about", "above", "after", "again", "against", "all", "also", "am", "an", "and", "any",
    "are", "as", "at", "be", "because", "been", "before", "being", "below", "between", "both",
    "but", "by", "can", "could", "did", "do", "does", "doing", "down", "during", "each", "few",
    "for", "from", "further", "had", "has", "have", "having", "he", "her", "here", "hers", "him",
    "his", "how", "i", "if", "in", "into", "is", "it", "its", "just", "me", "more", "most", "my",
    "no", "nor", "not", "now", "of", "off", "on", "once", "only", "or", "other", "our", "ours",
    "out", "over", "own", "please", "same", "say", "says", "she", "should", "so", "some", "such",
    "tell", "than", "that", "the", "their", "theirs", "them", "then", "there", "these", "they",
    "this", "those", "through", "to", "too", "under", "until", "up", "us", "very", "was", "we",
    "were", "what", "whats", "when", "where", "which", "while", "who", "whom", "why", "will",
    "with", "would", "you", "your", "yours",
];

/// Openings that mark a string as a sentence addressed to a person rather
/// than a keyword query.
const LEAD_IN_PHRASES: &[&str] = &[
    "are there",
    "can you",
    "could you",
    "does ",
    "do i",
    "explain",
    "give me",
    "how can",
    "how do i",
    "how does",
    "how to",
    "i need",
    "i want",
    "is there",
    "looking for",
    "please ",
    "tell me",
    "what are",
    "what is",
    "what's",
    "when is",
    "where is",
    "who is",
    "why do",
    "why is",
];

/// True when the text reads as a sentence or a question rather than a
/// keyword query. A query that needs the rewrite is one that ends in
/// sentence punctuation, one that is longer than the word cap, or one that
/// opens with a conversational lead-in.
pub fn needs_keyword_rewrite(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.ends_with(['?', '.', ',', ';', ':', '!']) {
        return true;
    }
    if trimmed.split_whitespace().count() > MAX_QUERY_WORDS {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    LEAD_IN_PHRASES
        .iter()
        .any(|phrase| lower.starts_with(phrase))
}

/// Rewrites a conversational string into a keyword-shaped query. The result
/// holds at most `MAX_QUERY_WORDS` terms, carries no stop words, and ends
/// without sentence punctuation. The author's capitalisation is preserved,
/// because a proper noun is a retrieval signal. A string that holds no usable
/// term yields an empty query.
pub fn keyword_query(text: &str) -> String {
    keyword_terms(text).join(" ")
}

/// The terms of a keyword query, in order, deduplicated case-insensitively.
pub fn keyword_terms(text: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for raw in text.split_whitespace() {
        let Some(term) = clean_term(raw) else {
            continue;
        };
        if term.is_empty() {
            continue;
        }
        if is_stop_word(&term) {
            continue;
        }
        if terms
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&term))
        {
            continue;
        }
        terms.push(term);
        if terms.len() >= MAX_QUERY_WORDS {
            break;
        }
    }
    terms
}

/// Normalises one whitespace-separated token into a retrievable term.
/// Returns `None` for a token that carries no term (a short flag such as
/// `-D`, or a token made only of punctuation).
fn clean_term(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(|ch: char| {
        !ch.is_alphanumeric() && !matches!(ch, '.' | '-' | '_' | '+' | '#' | '/')
    });
    if trimmed.is_empty() {
        return None;
    }
    // A long option keeps its name but loses its dashes; a short option is
    // noise in a search query.
    let trimmed = if let Some(stripped) = trimmed.strip_prefix("--") {
        stripped
    } else if trimmed.starts_with('-') && trimmed.chars().count() <= 3 {
        return None;
    } else {
        trimmed
    };
    let trimmed = match trimmed.split_once("://") {
        Some((_scheme, rest)) => rest.strip_prefix("www.").unwrap_or(rest),
        None => trimmed,
    };
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_TERM_CHARS).collect())
}

fn is_stop_word(term: &str) -> bool {
    STOP_WORDS
        .iter()
        .any(|stop| term.eq_ignore_ascii_case(stop))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_becomes_a_keyword_query() {
        let query = keyword_query("What is the current stable release of Node.js?");
        assert_eq!(query, "current stable release Node.js");
        assert!(!query.contains('?'));
        assert!(!query.contains("what"));
    }

    #[test]
    fn a_command_becomes_a_keyword_query() {
        let query = keyword_query("cargo clippy --workspace --all-targets -- -D warnings");
        assert_eq!(query, "cargo clippy workspace all-targets warnings");
        assert!(!query.contains("--"));
    }

    #[test]
    fn a_url_becomes_a_keyword_query() {
        let query = keyword_query("https://www.example.com/docs/guide");
        assert_eq!(query, "example.com/docs/guide");
    }

    #[test]
    fn a_keyword_query_is_left_alone() {
        assert!(!needs_keyword_rewrite(
            "independent WebGPU compute benchmarks Chrome Firefox"
        ));
        assert!(!needs_keyword_rewrite("webgpu compute benchmark"));
    }

    #[test]
    fn conversational_openings_need_a_rewrite() {
        assert!(needs_keyword_rewrite("How do I install rust on macOS?"));
        assert!(needs_keyword_rewrite("What is the state of WebGPU?"));
        assert!(needs_keyword_rewrite(
            "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen"
        ));
    }

    #[test]
    fn the_query_is_capped_at_the_word_limit() {
        let long = (0..40)
            .map(|index| format!("term{index}"))
            .collect::<Vec<_>>()
            .join(" ");
        let query = keyword_query(&long);
        assert_eq!(query.split_whitespace().count(), MAX_QUERY_WORDS);
    }

    #[test]
    fn a_string_without_usable_terms_yields_an_empty_query() {
        assert_eq!(keyword_query("what is the"), "");
        assert_eq!(keyword_query("   "), "");
    }

    #[test]
    fn terms_are_deduplicated_case_insensitively() {
        assert_eq!(keyword_query("Rust rust RUST cargo"), "Rust cargo");
    }
}
