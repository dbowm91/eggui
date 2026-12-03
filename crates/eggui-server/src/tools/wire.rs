//! Tools M006: one provider-facing definition per wire tool.
//!
//! A catalog entry stays the unit of authorization, settings and dispatch; a
//! *wire* is the unit of advertisement. When several entries share a wire, the
//! provider sees one function with an `action` discriminator plus the union of
//! the actions' parameters, and the server resolves the action back to exactly
//! one entry before any handler runs.
//!
//! The merged schema is a superset and nothing more: a required field of one
//! action is not required by the wire, the server enforces each action's own
//! required fields and bounds, and an action the wire does not declare never
//! reaches a handler.

use eggui_integrations::openai::{ToolDefinition, ToolFunctionDefinition};
use serde_json::{Map, Value, json};

use super::catalog::ToolSpec;

/// The largest description the provider boundary accepts for one definition
/// (`validate_chat_request`). A merged description that grew past it would make
/// every run fail at the provider, so a test pins it.
pub const MAX_DESCRIPTION_BYTES: usize = 2048;

/// The merged definition for `wire`, built from its actions' own definitions.
///
/// `actions` is in catalog order and holds one definition per enabled action.
/// A single unmerged entry keeps today's definition byte for byte; a merged wire
/// with one enabled action still carries the `action` discriminator, because the
/// call shape does not change with the number of actions on offer.
pub fn wire_definition(
    wire: &str,
    actions: &[(&'static ToolSpec, ToolDefinition)],
) -> ToolDefinition {
    debug_assert!(!actions.is_empty(), "wire `{wire}` has no actions");
    if actions.len() == 1 && !actions[0].0.is_merged() {
        return actions[0].1.clone();
    }

    let mut properties: Map<String, Value> = Map::new();
    let mut action_names: Vec<Value> = Vec::new();
    let mut guide: Vec<String> = Vec::new();

    for (spec, definition) in actions {
        let action = spec.action.unwrap_or(spec.id);
        action_names.push(Value::String(action.to_owned()));
        if let Some(params) = definition
            .function
            .parameters
            .get("properties")
            .and_then(Value::as_object)
        {
            for (name, schema) in params {
                // `action` is the discriminator, so no action may declare its
                // own; the catalog test pins that, and the wire cannot carry a
                // parameter whose meaning changes with the action it selects.
                debug_assert_ne!(
                    name.as_str(),
                    "action",
                    "action `{action}` of `{wire}` declares the reserved `action` property"
                );
                match properties.get(name) {
                    None => {
                        properties.insert(name.clone(), schema.clone());
                    }
                    Some(existing) => match widen(existing, schema) {
                        Some(widened) => {
                            properties.insert(name.clone(), widened);
                        }
                        None => debug_assert!(
                            false,
                            "action `{action}` of `{wire}` redefines `{name}` incompatibly: {existing} vs {schema}"
                        ),
                    },
                }
            }
        }
        let required = definition
            .function
            .parameters
            .get("required")
            .and_then(Value::as_array)
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|fields| !fields.is_empty());
        guide.push(match required {
            Some(fields) => format!("{action} (requires {fields}): {}", spec.name),
            None => format!("{action}: {}", spec.name),
        });
    }

    let mut merged = Map::new();
    merged.insert(
        "action".into(),
        json!({ "type": "string", "enum": action_names }),
    );
    for (name, schema) in properties {
        merged.insert(name, schema);
    }

    let description = format!(
        "One tool for related operations. Choose exactly one `action` and pass that action's own parameters; an action this tool does not declare is refused. {}",
        guide.join("; ")
    );
    debug_assert!(
        description.len() <= MAX_DESCRIPTION_BYTES,
        "the `{wire}` description is {} bytes",
        description.len()
    );

    ToolDefinition {
        tool_type: "function".into(),
        function: ToolFunctionDefinition {
            name: wire.into(),
            description,
            parameters: json!({
                "type": "object",
                "properties": Value::Object(merged),
                "required": ["action"],
                "additionalProperties": false
            }),
        },
    }
}

/// The JSON types one `type` keyword accepts, scalar or array form.
fn type_set(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::String(name) => Some(vec![name.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    }
}

/// The loosest schema that accepts everything either action accepts.
///
/// A merged wire advertises a superset, and the handler for each action still
/// enforces that action's own bounds, so widening a bound here cannot widen an
/// operation. `None` means the two schemas disagree on something that cannot be
/// widened — a different type, or a keyword this rule does not know how to
/// reconcile — which is a catalog bug rather than something to guess about.
fn widen(left: &Value, right: &Value) -> Option<Value> {
    let (left_map, right_map) = (left.as_object()?, right.as_object()?);
    let mut out = Map::new();
    let mut keys = left_map.keys().chain(right_map.keys()).collect::<Vec<_>>();
    keys.sort_unstable();
    keys.dedup();
    for key in keys {
        if key == "description" {
            if let Some(value) = left_map.get(key).or_else(|| right_map.get(key)) {
                out.insert(key.clone(), value.clone());
            }
            continue;
        }
        match (left_map.get(key), right_map.get(key)) {
            (Some(a), Some(b)) => {
                let merged = match key.as_str() {
                    "enum" => {
                        let (a, b) = (a.as_array()?, b.as_array()?);
                        let mut union = a.clone();
                        for item in b {
                            if !union.contains(item) {
                                union.push(item.clone());
                            }
                        }
                        Value::Array(union)
                    }
                    "minimum" | "minLength" | "minItems" => {
                        Value::from(a.as_u64()?.min(b.as_u64()?))
                    }
                    "maximum" | "maxLength" | "maxItems" => {
                        Value::from(a.as_u64()?.max(b.as_u64()?))
                    }
                    // Two actions may accept different JSON types for one
                    // name; the wire accepts the union and each handler keeps
                    // its own check.
                    "type" => {
                        let mut types = type_set(a)?;
                        for next in type_set(b)? {
                            if !types.contains(&next) {
                                types.push(next);
                            }
                        }
                        match types.len() {
                            1 => Value::String(types.remove(0)),
                            _ => Value::Array(types.into_iter().map(Value::String).collect()),
                        }
                    }
                    _ => {
                        if without_descriptions(a) != without_descriptions(b) {
                            return None;
                        }
                        a.clone()
                    }
                };
                out.insert(key.clone(), merged);
            }
            // A bound only one action declares is not a constraint on the
            // other, so it cannot stay on the merged wire.
            (Some(value), None) | (None, Some(value)) => {
                if matches!(
                    key.as_str(),
                    "minimum" | "minLength" | "minItems" | "maximum" | "maxLength" | "maxItems"
                ) {
                    continue;
                }
                out.insert(key.clone(), value.clone());
            }
            (None, None) => {}
        }
    }
    Some(Value::Object(out))
}

/// The schema with every `description` removed, recursively. Two actions may
/// document the same field differently; they may not type it differently.
pub fn without_descriptions(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| key.as_str() != "description")
                .map(|(key, value)| (key.clone(), without_descriptions(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_descriptions).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(id: &'static str, wire: &'static str, action: Option<&'static str>) -> ToolSpec {
        ToolSpec {
            id,
            wire,
            action,
            name: id,
            description: "test",
            category: super::super::catalog::ToolCategory::Search,
            capability: super::super::catalog::CapabilityClass::Network,
            surfaces: super::super::catalog::SurfaceMask::ALL,
            default_enabled: true,
            requirements: &[],
            managed_by: None,
            family_prefix: None,
            execution: super::super::catalog::ToolExecution::Exclusive,
            budget: super::super::catalog::ToolBudgetClass::None,
            tier: super::super::catalog::ToolTier::Discoverable,
            core_on: super::super::catalog::SurfaceMask::default(),
            core_reason: None,
        }
    }

    fn definition(name: &str, properties: Value, required: Value) -> ToolDefinition {
        ToolDefinition {
            tool_type: "function".into(),
            function: ToolFunctionDefinition {
                name: name.into(),
                description: format!("{name} does a thing."),
                parameters: json!({
                    "type": "object",
                    "properties": properties,
                    "required": required,
                    "additionalProperties": false
                }),
            },
        }
    }

    #[test]
    fn a_single_unmerged_entry_keeps_todays_definition() {
        let entry = Box::leak(Box::new(spec("web_search", "web_search", None)));
        let today = definition(
            "web_search",
            json!({"query": {"type": "string"}}),
            json!(["query"]),
        );
        let merged = wire_definition("web_search", &[(entry, today.clone())]);
        assert_eq!(merged, today);
    }

    #[test]
    fn a_merged_wire_unions_properties_and_declares_every_action() {
        let first = Box::leak(Box::new(spec(
            "browser_navigate",
            "browser",
            Some("navigate"),
        )));
        let second = Box::leak(Box::new(spec("browser_click", "browser", Some("click"))));
        let merged = wire_definition(
            "browser",
            &[
                (
                    first,
                    definition(
                        "browser_navigate",
                        json!({"url": {"type": "string"}}),
                        json!(["url"]),
                    ),
                ),
                (
                    second,
                    definition(
                        "browser_click",
                        json!({"ref": {"type": "string"}}),
                        json!(["ref"]),
                    ),
                ),
            ],
        );
        assert_eq!(merged.function.name, "browser");
        let parameters = &merged.function.parameters;
        assert_eq!(parameters["required"], json!(["action"]));
        assert_eq!(parameters["additionalProperties"], json!(false));
        let properties = parameters["properties"].as_object().unwrap();
        assert!(properties.contains_key("url"));
        assert!(properties.contains_key("ref"));
        assert_eq!(
            properties["action"]["enum"],
            json!(["navigate", "click"]),
            "the enum is the actions on offer, in catalog order"
        );
        assert!(
            merged
                .function
                .description
                .contains("navigate (requires url)")
        );
        assert!(merged.function.description.len() <= MAX_DESCRIPTION_BYTES);
    }

    #[test]
    fn one_enabled_action_of_a_merged_wire_still_carries_the_action_field() {
        let entry = Box::leak(Box::new(spec("browser_click", "browser", Some("click"))));
        let merged = wire_definition(
            "browser",
            &[(
                entry,
                definition(
                    "browser_click",
                    json!({"ref": {"type": "string"}}),
                    json!(["ref"]),
                ),
            )],
        );
        assert!(merged.function.parameters["properties"]["action"].is_object());
        assert_eq!(
            merged.function.parameters["properties"]["action"]["enum"],
            json!(["click"])
        );
    }

    #[test]
    fn the_merged_schema_is_a_superset_of_each_actions_properties() {
        let first = Box::leak(Box::new(spec("workspace_read", "workspace", Some("read"))));
        let second = Box::leak(Box::new(spec(
            "workspace_write",
            "workspace",
            Some("write"),
        )));
        let read = definition(
            "workspace_read",
            json!({"path": {"type": "string", "minLength": 1}, "offset": {"type": "integer"}}),
            json!(["path"]),
        );
        let write = definition(
            "workspace_write",
            json!({"path": {"type": "string", "minLength": 1, "description": "Different prose."}, "content": {"type": "string"}}),
            json!(["path", "content"]),
        );
        let merged = wire_definition(
            "workspace",
            &[(first, read.clone()), (second, write.clone())],
        );
        let merged_properties = merged.function.parameters["properties"]
            .as_object()
            .unwrap();
        for action in [read, write] {
            for (name, schema) in action.function.parameters["properties"]
                .as_object()
                .unwrap()
            {
                assert!(
                    widen(schema, &merged_properties[name]).is_some(),
                    "{name} must survive the union"
                );
            }
        }
        // A required field of one action is not required by the wire.
        assert_eq!(merged.function.parameters["required"], json!(["action"]));
    }
}
