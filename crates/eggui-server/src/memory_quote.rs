//! One quote-evidence rule, shared by extraction and by memory proposals.
//!
//! A model quote is evidence only when it is a whitespace-normalized verbatim
//! substring of the run's eligible transcript and resolves to a real message.
//! Extraction (Memory M006) and the proposal tool (Bots M013) must not drift
//! apart, so both call this module.
//!
//! Memory M009: a wake brief is server-authored text. It is excluded here,
//! before the role match, so no quote can resolve to it.

use eggui_store::ConversationDetail;

use crate::bots::brief::is_wake_brief;

/// The transcript prompt is bounded so one pathological branch cannot make an
/// extraction or a proposal scan unbounded.
pub(crate) const MAX_INPUT_BYTES: usize = 64 * 1024;
pub(crate) const MAX_INPUT_MESSAGES: usize = 24;
pub(crate) const MAX_TRANSCRIPT_MESSAGE_CHARS: usize = 6_000;
/// A verbatim quote must be at least this many bytes and this many
/// whitespace-separated tokens after whitespace normalization. Shorter strings
/// are too likely to be incidental matches.
pub(crate) const MIN_QUOTE_BYTES: usize = 12;
pub(crate) const MIN_QUOTE_TOKENS: usize = 4;
pub(crate) const MAX_QUOTE_BYTES: usize = 512;
/// Transcript tail used as the contradiction-window retrieval query.
pub(crate) const CONTRADICTION_QUERY_CHARS: usize = 2_000;

/// Which side of the conversation a transcript segment came from. Only these
/// two roles can ground a memory: the owner states facts, the assistant does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SegmentRole {
    Owner,
    Assistant,
}

impl SegmentRole {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Owner => "User",
            Self::Assistant => "Assistant",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TranscriptSegment {
    pub(crate) message_id: String,
    pub(crate) role: SegmentRole,
    /// The exact text included in the prompt, truncated the same way, so a
    /// quote can only resolve to text the model actually saw.
    pub(crate) text: String,
    /// Assistant messages only. Unresolved attribution degrades to tainted.
    pub(crate) tainted: bool,
}

/// Ordered transcript segments plus the concatenated prompt text.
#[derive(Debug, Default)]
pub(crate) struct Transcript {
    pub(crate) segments: Vec<TranscriptSegment>,
    pub(crate) text: String,
}

/// Ordered transcript segments plus the count of server-authored messages
/// excluded before role assignment.
pub(crate) fn transcript_segments(
    detail: &ConversationDetail,
    through_message_id: &str,
) -> Option<(Vec<TranscriptSegment>, usize)> {
    let end = detail
        .messages
        .iter()
        .position(|message| message.id == through_message_id)?;
    let mut segments = Vec::new();
    let mut bytes = 0;
    let mut rejected_server = 0;
    for message in detail.messages[..=end].iter().rev() {
        let text = crate::message_text(&message.content_json);
        // Memory M009: a wake brief is written by EggUI and stored as a `user`
        // message. It is excluded here, before the role match, so no later step
        // can read it as owner text, resolve a quote to it, offer it as an
        // existing memory or supersede anything with it.
        if is_wake_brief(&text) {
            rejected_server += 1;
            continue;
        }
        let role = match message.role.as_str() {
            "user" => SegmentRole::Owner,
            "assistant" => SegmentRole::Assistant,
            _ => continue,
        };
        let text = text
            .trim()
            .chars()
            .take(MAX_TRANSCRIPT_MESSAGE_CHARS)
            .collect::<String>();
        if text.is_empty() {
            continue;
        }
        let next = bytes + role.label().len() + text.len() + 4;
        if next > MAX_INPUT_BYTES || segments.len() >= MAX_INPUT_MESSAGES {
            break;
        }
        bytes = next;
        segments.push(TranscriptSegment {
            message_id: message.id.clone(),
            role,
            text,
            tainted: false,
        });
    }
    segments.reverse();
    (!segments.is_empty()).then_some((segments, rejected_server))
}

impl Transcript {
    pub(crate) fn new(segments: Vec<TranscriptSegment>) -> Self {
        let text = segments
            .iter()
            .map(|segment| format!("{}: {}", segment.role.label(), segment.text))
            .collect::<Vec<_>>()
            .join("\n\n");
        Self { segments, text }
    }

    /// The last [`CONTRADICTION_QUERY_CHARS`] characters, used to rank the
    /// contradiction window against the conversation tail.
    pub(crate) fn tail(&self) -> String {
        self.text
            .chars()
            .rev()
            .take(CONTRADICTION_QUERY_CHARS)
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    }
}

/// Collapse every run of whitespace to one space and record, for each byte of
/// the collapsed string, the byte offset it came from in the source. The two
/// lengths always match, so a collapsed match maps back to an exact source
/// slice.
fn collapse_with_offsets(source: &str) -> (String, Vec<usize>) {
    let mut collapsed = String::with_capacity(source.len());
    let mut offsets: Vec<usize> = Vec::with_capacity(source.len());
    let mut pending_space = false;
    for (index, character) in source.char_indices() {
        if character.is_whitespace() {
            pending_space = !collapsed.is_empty();
            continue;
        }
        if pending_space {
            collapsed.push(' ');
            offsets.push(index.saturating_sub(1));
            pending_space = false;
        }
        collapsed.push(character);
        for offset in 0..character.len_utf8() {
            offsets.push(index + offset);
        }
    }
    (collapsed, offsets)
}

/// The exact source slice that a whitespace-normalized quote resolves to, or
/// `None` when the quote is not a verbatim substring of the source.
fn verbatim_slice(quote: &str, source: &str) -> Option<String> {
    let (needle, _) = collapse_with_offsets(quote);
    if needle.is_empty() {
        return None;
    }
    let (haystack, offsets) = collapse_with_offsets(source);
    let start = haystack.find(&needle)?;
    let end = start + needle.len();
    let source_start = *offsets.get(start)?;
    let source_end = offsets.get(end - 1)? + 1;
    source.get(source_start..source_end).map(str::to_owned)
}

/// Normalize a model quote and enforce the minimum evidence floor: at least
/// [`MIN_QUOTE_BYTES`] bytes, at least [`MIN_QUOTE_TOKENS`] tokens and no more
/// than [`MAX_QUOTE_BYTES`] bytes. `None` means the candidate is ungrounded.
pub(crate) fn normalize_quote(quote: &str) -> Option<String> {
    let collapsed = quote.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.len() < MIN_QUOTE_BYTES || collapsed.len() > MAX_QUOTE_BYTES {
        return None;
    }
    if collapsed.split(' ').count() < MIN_QUOTE_TOKENS {
        return None;
    }
    Some(collapsed)
}

/// Whitespace-collapsed exact substring verification.
pub(crate) fn quote_is_verbatim(quote: &str, transcript_text: &str) -> bool {
    verbatim_slice(quote, transcript_text).is_some()
}

#[derive(Debug)]
pub(crate) struct QuoteResolution {
    /// `owner`, `assistant` or `mixed`.
    pub(crate) role: &'static str,
    pub(crate) message_id: String,
    /// The exact stored evidence, always a substring of the transcript.
    pub(crate) excerpt: String,
    /// True when any assistant segment the quote resolved to is tainted.
    pub(crate) tainted: bool,
}

/// Resolve a verbatim quote to the transcript segment or segments that contain
/// it. The first match in transcript order supplies the message id and the
/// stored excerpt; every match contributes to the evidence role.
pub(crate) fn resolve_quote(
    quote: &str,
    segments: &[TranscriptSegment],
) -> Option<QuoteResolution> {
    let mut owner = false;
    let mut assistant = false;
    let mut tainted = false;
    let mut message_id: Option<String> = None;
    let mut excerpt: Option<String> = None;
    for segment in segments {
        let Some(slice) = verbatim_slice(quote, &segment.text) else {
            continue;
        };
        match segment.role {
            SegmentRole::Owner => owner = true,
            SegmentRole::Assistant => {
                assistant = true;
                tainted |= segment.tainted;
            }
        }
        if message_id.is_none() {
            message_id = Some(segment.message_id.clone());
            // Always store a real substring. Collapsing whitespace can make the
            // source slice longer than the cap even though the normalized quote
            // fits, so truncate the slice instead of falling back to the
            // normalized quote, which would not be verbatim.
            excerpt = Some(if slice.len() <= MAX_QUOTE_BYTES {
                slice
            } else {
                let mut end = MAX_QUOTE_BYTES;
                while end > 0 && !slice.is_char_boundary(end) {
                    end -= 1;
                }
                slice[..end].to_owned()
            });
        }
    }
    let role = match (owner, assistant) {
        (true, true) => "mixed",
        (true, false) => "owner",
        (false, true) => "assistant",
        (false, false) => return None,
    };
    Some(QuoteResolution {
        role,
        message_id: message_id?,
        excerpt: excerpt?,
        tainted,
    })
}
