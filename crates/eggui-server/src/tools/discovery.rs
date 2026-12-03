//! Tools M007: the discovery tool, its request and its bound.
//!
//! A run authorizes once and advertises progressively (ADR-0038). `tool_search`
//! is the only way an authorized-but-unadvertised definition reaches the
//! provider, and it can only return definitions from the surface the round
//! already built — so a discovery is a read of the run's own resolution and can
//! never widen a surface, a grant or a setting.

use eggui_integrations::openai::{ToolDefinition, ToolFunctionDefinition};
use serde_json::{Value, json};

/// The longest free-text query one call may carry, in bytes.
pub const MAX_QUERY_BYTES: usize = 200;

/// The most exact ids one call may name.
pub const MAX_IDS: usize = 8;

/// The most definitions one discovery adds.
///
/// Derived in Tools M007 WP4 from two measured ceilings, and the smaller one
/// wins — a discovery is bounded both by the round it grows and by the single
/// tool result it returns:
///
/// - **the surface budget:** the widest core round among the five run shapes
///   measures 8,508 bytes and the largest definition 2,435 bytes, so
///   `(TOOL_SURFACE_SOFT_BUDGET_BYTES - 8_508) / 2_435 = 36` definitions of the
///   largest size still fit;
/// - **one tool result:** the surface with the largest average definition
///   measures 1,161 bytes per definition, so `MAX_TOOL_PAYLOAD_CHARS / 1_161`
///   = `12_000 / 1_161 = 10` fit one model-facing result.
///
/// Ten is therefore the count at which neither bound binds before the other,
/// and it is reachable: the widest gap between round 1 and a run's whole surface
/// is fifteen definitions. `m007_round_one_cost_per_surface_and_the_discovery_bound`
/// recomputes both ceilings and fails if this constant drifts from them, so a
/// grown catalog lowers the bound rather than the budget.
pub const MAX_DISCOVERED_PER_CALL: usize = 10;

/// The query words that carry no tool meaning.
///
/// A model writes prose, not keywords: "memory remember stored facts about the
/// user" would otherwise match a definition on "the", "about" or "the user"
/// alone and spend the whole bound on tools it did not ask for.
const STOPWORDS: &[&str] = &[
    // Two-letter function words first: the split drops one-letter words, so these
    // are the shortest that can still flood a query.
    "an",
    "as",
    "at",
    "be",
    "by",
    "do",
    "he",
    "if",
    "in",
    "is",
    "it",
    "me",
    "my",
    "no",
    "of",
    "on",
    "or",
    "so",
    "to",
    "us",
    "we",
    "about",
    "after",
    "again",
    "against",
    "all",
    "also",
    "and",
    "any",
    "anything",
    "are",
    "back",
    "been",
    "before",
    "being",
    "both",
    "but",
    "can",
    "could",
    "does",
    "doing",
    "done",
    "down",
    "each",
    "else",
    "even",
    "every",
    "few",
    "find",
    "for",
    "from",
    "further",
    "get",
    "give",
    "goes",
    "going",
    "got",
    "had",
    "has",
    "have",
    "here",
    "hers",
    "herself",
    "him",
    "himself",
    "his",
    "how",
    "however",
    "into",
    "its",
    "itself",
    "just",
    "let",
    "like",
    "load",
    "loaded",
    "make",
    "many",
    "may",
    "might",
    "more",
    "most",
    "much",
    "must",
    "myself",
    "need",
    "needs",
    "neither",
    "never",
    "none",
    "nor",
    "not",
    "now",
    "off",
    "once",
    "one",
    "only",
    "other",
    "others",
    "our",
    "ours",
    "ourselves",
    "out",
    "over",
    "own",
    "please",
    "put",
    "rather",
    "really",
    "return",
    "returns",
    "same",
    "say",
    "see",
    "she",
    "should",
    "show",
    "since",
    "some",
    "something",
    "still",
    "such",
    "take",
    "tell",
    "than",
    "that",
    "the",
    "their",
    "theirs",
    "them",
    "themselves",
    "then",
    "there",
    "these",
    "they",
    "thing",
    "things",
    "this",
    "those",
    "through",
    "too",
    "tool",
    "tools",
    "under",
    "until",
    "up",
    "upon",
    "use",
    "used",
    "user",
    "uses",
    "using",
    "very",
    "want",
    "was",
    "way",
    "well",
    "were",
    "what",
    "when",
    "where",
    "whether",
    "which",
    "while",
    "who",
    "whom",
    "why",
    "will",
    "with",
    "within",
    "without",
    "would",
    "you",
    "your",
    "yours",
    "yourself",
];

/// The discovery tool's provider-facing definition.
pub fn tool_search_definition() -> ToolDefinition {
    ToolDefinition {
        tool_type: "function".into(),
        function: ToolFunctionDefinition {
            name: "tool_search".into(),
            description: "Load tools this run is allowed to use but has not been given yet. Call with no arguments to list every remaining tool, or with a query to search by name and purpose, or with exact ids. A loaded tool is callable from the next turn; it is never a way to gain a permission you do not already have.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Words to match against a tool's name and purpose, for example \"calendar\" or \"workspace file\"."
                    },
                    "ids": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Exact tool names to load, when you already know them."
                    }
                },
                "additionalProperties": false
            }),
        },
    }
}

/// The refusal for a call to an authorized tool this run has not advertised.
///
/// It names the discovery tool, because "not loaded" is only useful to a model
/// that is told how to load it. The code is `tool_not_advertised` and the call
/// runs no handler (ADR-0038 decision 4).
pub fn not_advertised_message(name: &str) -> String {
    format!(
        "`{name}` is allowed for this run but has not been loaded. Call `tool_search` with `{{\"ids\":[\"{name}\"]}}` to load it, then call it on the next turn."
    )
}

/// What one discovery call asked for.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DiscoveryRequest {
    pub query: Option<String>,
    pub ids: Vec<String>,
}

impl DiscoveryRequest {
    /// Parse a call's arguments. `Err` is a message the model can act on: a
    /// malformed discovery is a tool result, never a run failure (ADR-0038
    /// decision 4's discipline applied to the request itself).
    pub fn parse(arguments: &str) -> Result<Self, String> {
        let trimmed = arguments.trim();
        if trimmed.is_empty() {
            return Ok(Self::default());
        }
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|_| "The arguments were not a JSON object.".to_owned())?;
        let object = value
            .as_object()
            .ok_or_else(|| "The arguments were not a JSON object.".to_owned())?;
        let query = match object.get("query") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => {
                let text = text.trim();
                if text.is_empty() {
                    None
                } else if text.len() > MAX_QUERY_BYTES {
                    return Err(format!(
                        "The `query` must be at most {MAX_QUERY_BYTES} bytes."
                    ));
                } else {
                    Some(text.to_owned())
                }
            }
            Some(_) => return Err("The `query` must be a string.".to_owned()),
        };
        let ids = match object.get("ids") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => {
                if items.len() > MAX_IDS {
                    return Err(format!("Name at most {MAX_IDS} ids."));
                }
                let mut ids = Vec::new();
                for item in items {
                    match item {
                        Value::String(id) if !id.trim().is_empty() => {
                            ids.push(id.trim().to_owned());
                        }
                        _ => return Err("Every `ids` entry must be a non-empty string.".to_owned()),
                    }
                }
                ids
            }
            Some(_) => return Err("The `ids` must be a list of tool names.".to_owned()),
        };
        Ok(Self { query, ids })
    }
}

/// Words a free-text query matches on: lowercase, split on any non-alphanumeric
/// character, minus the words that carry no tool meaning.
///
/// Splitting on `_` and `-` as well as spaces means "workspace read" reaches
/// `workspace_read`, and a query that names a URL still yields the words a
/// description uses.
pub fn query_words(query: &str) -> Vec<String> {
    query
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .filter(|word| word.len() > 1 && !STOPWORDS.contains(&word.as_str()))
        .collect()
}

/// One definition's matchable text: its name with the separator opened up, so a
/// single query word meets it, and its purpose.
fn haystack(definition: &ToolDefinition) -> String {
    format!(
        "{} {}",
        definition.function.name.to_lowercase().replace('_', " "),
        definition.function.description.to_lowercase()
    )
}

/// How many of the query's words this definition answers, counted once each.
///
/// The count is the order: a model that writes "web search fetch url" names
/// `fetch` three times and `web_search` twice, and the tool it named most is
/// offered first.
pub fn match_score(definition: &ToolDefinition, words: &[String]) -> usize {
    let haystack = haystack(definition);
    let mut matched = words
        .iter()
        .filter(|word| haystack.contains(word.as_str()))
        .collect::<Vec<_>>();
    matched.sort();
    matched.dedup();
    matched.len()
}

/// One discovery's answer.
#[derive(Debug, Default, PartialEq)]
pub struct Discovery<'a> {
    /// The definitions the model now has, in the order they were offered.
    pub returned: Vec<&'a ToolDefinition>,
    /// Matched definitions the bound or the budget left out, by name.
    pub withheld: Vec<String>,
}

/// Choose what one discovery returns.
///
/// `candidates` is the run's authorized, not-yet-advertised surface in catalog
/// order. Exact ids win when given, otherwise a query filters, otherwise
/// everything remaining is offered. The result never carries more than
/// [`MAX_DISCOVERED_PER_CALL`] definitions and never takes the advertised
/// surface past `budget`, which is measured on the same array with the same
/// serializer the round uses — so a discovery cannot pass here and then be
/// refused at the provider boundary. What did not fit is named in `withheld`
/// rather than dropped silently (ADR-0038 decision 5).
pub fn select<'a>(
    candidates: &[&'a ToolDefinition],
    advertised: &[ToolDefinition],
    request: &DiscoveryRequest,
    budget: usize,
) -> Discovery<'a> {
    let wanted: Vec<&'a ToolDefinition> = if request.ids.is_empty() {
        match request.query.as_deref() {
            Some(query) => {
                let words = query_words(query);
                let mut scored = candidates
                    .iter()
                    .copied()
                    .filter_map(|definition| {
                        let score = match_score(definition, &words);
                        (score > 0).then_some((score, definition))
                    })
                    .collect::<Vec<_>>();
                // Stable: definitions that score alike keep the catalog's order.
                scored.sort_by(|left, right| right.0.cmp(&left.0));
                scored
                    .into_iter()
                    .map(|(_, definition)| definition)
                    .collect()
            }
            None => candidates.to_vec(),
        }
    } else {
        request
            .ids
            .iter()
            .filter_map(|id| {
                candidates
                    .iter()
                    .copied()
                    .find(|definition| &definition.function.name == id)
            })
            .collect()
    };
    let mut discovery = Discovery::default();
    // The advertised surface as the round will send it, so the measurement is
    // the provider boundary's own number rather than a per-definition estimate
    // that could round a whole surface over the budget.
    let mut working = advertised.to_vec();
    for definition in wanted {
        if discovery.returned.len() >= MAX_DISCOVERED_PER_CALL {
            discovery.withheld.push(definition.function.name.clone());
            continue;
        }
        working.push(definition.clone());
        if super::serialized_definition_bytes(&working) > budget {
            working.pop();
            discovery.withheld.push(definition.function.name.clone());
            continue;
        }
        discovery.returned.push(definition);
    }
    discovery
}

/// The tool result: the definitions the model may now call.
///
/// Four answers, because a discovery that silently returns nothing is a model
/// retrying the same call: what was loaded, what did not fit, what this run
/// cannot have, and what it already had.
pub fn render(
    returned: &[&ToolDefinition],
    withheld: &[String],
    unknown: &[String],
    already: &[String],
) -> String {
    let tools = returned
        .iter()
        .map(|definition| {
            json!({
                "name": definition.function.name,
                "description": definition.function.description,
                "parameters": definition.function.parameters,
            })
        })
        .collect::<Vec<_>>();
    let mut payload = json!({
        "loaded": returned
            .iter()
            .map(|definition| definition.function.name.clone())
            .collect::<Vec<_>>(),
        "tools": tools,
    });
    if !withheld.is_empty() {
        payload["withheld"] = json!(format!(
            "Not loaded, because this run's discovery bound or its surface budget is reached: {}. Ask again in a later turn.",
            withheld.join(", ")
        ));
    }
    if !unknown.is_empty() {
        payload["unknown"] = json!(format!(
            "Not available to this run, so not loaded: {}.",
            unknown.join(", ")
        ));
    }
    if !already.is_empty() {
        payload["already_loaded"] = json!(format!(
            "Already available, so not loaded again: {}.",
            already.join(", ")
        ));
    }
    // Compact on purpose: the payload bound in `main.rs` is a character
    // budget, and indentation would spend it on whitespace instead of schemas.
    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule `select` applies to a query: one word is enough, and a query of
    /// nothing but stopwords answers nothing.
    fn matched(definition: &ToolDefinition, query: &str) -> bool {
        let words = query_words(query);
        !words.is_empty() && match_score(definition, &words) > 0
    }

    fn definition(name: &str, description: &str) -> ToolDefinition {
        ToolDefinition {
            tool_type: "function".into(),
            function: ToolFunctionDefinition {
                name: name.into(),
                description: description.into(),
                parameters: json!({"type": "object", "properties": {}}),
            },
        }
    }

    #[test]
    fn a_request_parses_its_query_and_ids_and_refuses_the_rest() {
        assert_eq!(
            DiscoveryRequest::parse("").unwrap(),
            DiscoveryRequest::default()
        );
        assert_eq!(
            DiscoveryRequest::parse("{}").unwrap(),
            DiscoveryRequest::default()
        );
        let parsed = DiscoveryRequest::parse(r#"{"query":"  calendar  "}"#).unwrap();
        assert_eq!(parsed.query.as_deref(), Some("calendar"));
        let parsed = DiscoveryRequest::parse(r#"{"ids":["browser","workspace"]}"#).unwrap();
        assert_eq!(
            parsed.ids,
            vec!["browser".to_owned(), "workspace".to_owned()]
        );
        assert!(DiscoveryRequest::parse("not json").is_err());
        let long = format!(r#"{{"query":"{}"}}"#, "x".repeat(MAX_QUERY_BYTES + 1));
        assert!(DiscoveryRequest::parse(&long).is_err());
        assert!(DiscoveryRequest::parse(r#"{"query":7}"#).is_err());
        assert!(DiscoveryRequest::parse(r#"{"ids":"browser"}"#).is_err());
        assert!(DiscoveryRequest::parse(r#"{"ids":[""]}"#).is_err());
        let many = format!(
            r#"{{"ids":[{}]}}"#,
            (0..9)
                .map(|index| format!("\"id{index}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(DiscoveryRequest::parse(&many).is_err());
    }

    #[test]
    fn a_query_matches_any_word_of_the_name_or_the_purpose() {
        let tool = definition("browser", "Navigate the dedicated browser and read a page.");
        assert!(matched(&tool, "browser"));
        assert!(matched(&tool, "BROWSER page"));
        // Any word is enough: the all-word rule this replaced answered a prose
        // query that named the tool it wanted with an empty inventory.
        assert!(matched(&tool, "browser calendar"));
        // Stopwords alone match nothing, so a vague query cannot flood the bound.
        assert!(!matched(&tool, "the of and it"));
        assert!(query_words("the of and it").is_empty());
    }

    #[test]
    fn a_prose_query_finds_the_tools_it_names_and_offers_the_best_first() {
        // The descriptions are the catalog's own and the query is the one a real
        // model wrote, which the all-word rule answered with an empty inventory.
        let web_search = definition(
            "web_search",
            "Search the web and return filtered, annotated source cards.",
        );
        let fetch = definition(
            "fetch",
            "Read one to five http or https URLs; the URL need not appear in this run's search results.",
        );
        let knowledge = definition("knowledge_brief", "Summarise recent developments.");
        let candidates = vec![&knowledge, &fetch, &web_search];
        let request = DiscoveryRequest {
            ids: Vec::new(),
            query: Some("web search fetch URL".to_owned()),
        };
        let discovery = select(&candidates, &[], &request, usize::MAX);
        let names = discovery
            .returned
            .iter()
            .map(|definition| definition.function.name.as_str())
            .collect::<Vec<_>>();
        // `fetch` answers three of the four words and `web_search` two, so the
        // better match comes first; the entry that shares none is not offered.
        assert_eq!(names, vec!["fetch", "web_search"]);
    }

    #[test]
    fn a_query_word_meets_a_name_written_with_a_separator() {
        let workspace = definition("workspace_read", "Read one file from the workspace.");
        assert!(matched(&workspace, "workspace"));
        assert!(matched(&workspace, "workspace read"));
        assert_eq!(
            query_words("workspace-read"),
            vec!["workspace".to_owned(), "read".to_owned()]
        );
    }

    #[test]
    fn a_discovery_returns_ids_in_the_order_it_was_asked_and_names_what_it_withheld() {
        let browser = definition("browser", "browser");
        let workspace = definition("workspace", "workspace");
        let coding = definition("build_software", "coding");
        let candidates = vec![&browser, &workspace, &coding];
        let request = DiscoveryRequest {
            ids: vec!["workspace".to_owned(), "browser".to_owned()],
            query: None,
        };
        let discovery = select(&candidates, &[], &request, usize::MAX);
        assert_eq!(
            discovery
                .returned
                .iter()
                .map(|definition| definition.function.name.as_str())
                .collect::<Vec<_>>(),
            vec!["workspace", "browser"]
        );
        assert!(discovery.withheld.is_empty());

        let all_right = DiscoveryRequest::default();
        let bounded = select(&candidates, &[], &all_right, usize::MAX);
        assert_eq!(bounded.returned.len(), 3);
        // Nothing is ever both returned and named as withheld, and the budget is
        // the round's own measurement: the advertised array plus what it adds.
        let tight = select(&candidates, &[], &all_right, 60);
        assert!(!tight.returned.is_empty() || !tight.withheld.is_empty());
        assert_eq!(tight.returned.len() + tight.withheld.len(), 3);
        let per_definition =
            super::super::serialized_definition_bytes(std::slice::from_ref(&browser));
        let fits_one = select(&candidates, &[], &all_right, per_definition);
        assert_eq!(fits_one.returned.len(), 1);
        assert_eq!(fits_one.withheld.len(), 2);
        // A surface that already spends the budget returns nothing new and says so.
        let full = select(
            &candidates,
            std::slice::from_ref(&browser),
            &all_right,
            per_definition,
        );
        assert!(full.returned.is_empty());
        assert_eq!(full.withheld.len(), 3);
    }

    #[test]
    fn a_discovery_never_carries_more_than_its_count_bound() {
        let definitions = (0..MAX_DISCOVERED_PER_CALL + 3)
            .map(|index| definition(&format!("tool{index}"), "a tool"))
            .collect::<Vec<_>>();
        let candidates = definitions.iter().collect::<Vec<_>>();
        let discovery = select(&candidates, &[], &DiscoveryRequest::default(), usize::MAX);
        assert_eq!(discovery.returned.len(), MAX_DISCOVERED_PER_CALL);
        assert_eq!(discovery.withheld.len(), 3);
    }
}
