//! Tools M001: catalog resolution and per-tool settings.
//!
//! The catalog ([`catalog`]) is metadata only. This module turns a run's hard
//! facts plus the owner's `tool.<id>.enabled` settings into a [`ToolSet`]:
//! the exact allow list for that run. Resolution order is fixed:
//!
//! 1. the hard surface mask,
//! 2. the hard dependency requirements (attachments, workspace, runtime, bot
//!    identity, MCP approval),
//! 3. the build state (a tool whose milestone has not landed cannot be enabled),
//! 4. the owner setting, or the catalog default when no key exists.
//!
//! A settings change therefore applies to the next run: the set is resolved
//! once at dispatch and stored in the run state. The coarse switches
//! (`web_search_enabled`, `memory_enabled`, `coding_enabled`,
//! `attachment_tools_enabled`) are applied when the facts are built, so the
//! catalog never redefines them.

pub mod catalog;
pub mod discovery;
pub mod routes;
pub mod wire;

use std::collections::{BTreeMap, BTreeSet};

use eggui_integrations::openai::ToolDefinition;

pub use catalog::{
    CATALOG, CapabilityClass, Requirement, SurfaceMask, ToolAvailability, ToolBudgetClass,
    ToolCategory, ToolExecution, ToolSpec, ToolTier, entry, family_for, valid_setting_id,
    wire_entries,
};

/// A per-tool override. An absent key means "use the catalog default".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolSettings {
    values: BTreeMap<String, bool>,
}

impl ToolSettings {
    /// Builds a snapshot from stored `tool.<id>.enabled` rows. Only catalog ids
    /// are retained; a stale row for a removed tool is ignored, never applied.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, bool)>) -> Self {
        let values = pairs
            .into_iter()
            .filter(|(id, _)| entry(id).is_some() && valid_setting_id(id))
            .collect();
        Self { values }
    }

    pub fn get(&self, id: &str) -> Option<bool> {
        self.values.get(id).copied()
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }
}

/// How one catalog entry resolved for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedTool {
    /// In the run's allow list: built, hard-available, and enabled.
    pub enabled: bool,
    /// Can be enabled at all: the milestone that builds it has landed. This is
    /// a property of the build, not of this run.
    pub available: bool,
    /// The hard surface/requirement refusal for this run, if any. Cleared by no
    /// setting; it is why a built tool is not in this run's set.
    pub blocked: Option<&'static str>,
    /// The explanation shown on the page and in the dispatch body.
    pub reason: Option<&'static str>,
}

impl ResolvedTool {
    const fn allowed() -> Self {
        Self {
            enabled: true,
            available: true,
            blocked: None,
            reason: None,
        }
    }
}

/// A dispatch refusal. `disabled` distinguishes an owner choice from a hard
/// restriction so the tool result carries `tool_disabled` or
/// `tool_unavailable` respectively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolBlock {
    pub disabled: bool,
    pub code: &'static str,
    /// The refusal text. Owned because a merged wire names the action and the
    /// actions still available, which is not a fixed string.
    pub message: String,
}

/// The effective tool set of one run. Cheap to clone and immutable after
/// resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSet {
    enabled: BTreeSet<&'static str>,
    resolved: BTreeMap<&'static str, ResolvedTool>,
    /// Tools M007: the surfaces this run is, which decides which entries are
    /// core for it. `ALL` for the open set, so a test harness that is not about
    /// exposure sees every core entry rather than a chat's subset.
    surfaces: SurfaceMask,
}

impl Default for ToolSet {
    /// The open set: every catalog tool allowed. Run state is always replaced
    /// with a resolved set at dispatch; this default exists so a test harness
    /// that constructs [`crate::ToolRunState`] directly keeps today's dispatch
    /// behavior and only the new guard tests opt into a closed set.
    fn default() -> Self {
        Self::open()
    }
}

impl ToolSet {
    /// Every catalog entry allowed. Only for the struct default and for tests
    /// that are not about exposure.
    pub fn open() -> Self {
        let mut enabled = BTreeSet::new();
        let mut resolved = BTreeMap::new();
        for spec in CATALOG {
            enabled.insert(spec.id);
            resolved.insert(spec.id, ResolvedTool::allowed());
        }
        Self {
            enabled,
            resolved,
            surfaces: SurfaceMask::ALL,
        }
    }

    /// Resolve one run: hard layer first, then build state, then the setting or
    /// default. The result is the run's allow list for its whole lifetime.
    pub fn resolve(availability: &ToolAvailability, settings: &ToolSettings) -> Self {
        let mut enabled = BTreeSet::new();
        let mut resolved = BTreeMap::new();
        for spec in CATALOG {
            let build = spec.build_state();
            let refusal = spec.hard_refusal(availability);
            let available = build.available();
            let enabled_here = available
                && refusal.is_none()
                && settings.get(spec.id).unwrap_or(spec.default_enabled);
            if enabled_here {
                enabled.insert(spec.id);
            }
            let reason = if available {
                refusal.map(reason_for)
            } else {
                build.reason()
            };
            resolved.insert(
                spec.id,
                ResolvedTool {
                    enabled: enabled_here,
                    available,
                    blocked: refusal,
                    reason,
                },
            );
        }
        Self {
            enabled,
            resolved,
            surfaces: availability.surfaces(),
        }
    }

    /// True when an exact catalog id (or an enabled family) is in the set.
    pub fn contains(&self, name: &str) -> bool {
        if let Some(resolved) = self.resolved.get(name) {
            return resolved.enabled;
        }
        family_for(name).is_some_and(|spec| self.enabled.contains(spec.id))
    }

    /// The refusal for a provider-supplied name, or `None` when the name is
    /// unknown (the existing "Unsupported tool" path owns that case).
    pub fn block(&self, name: &str) -> Option<ToolBlock> {
        let spec = family_for(name)?;
        let resolved = self.resolved.get(spec.id)?;
        if resolved.enabled {
            return None;
        }
        let (disabled, code) = match resolved.blocked {
            // A hard surface or requirement refusal is not an owner choice.
            Some(code) => (false, code),
            // Built and structurally available, so the owner turned it off (or
            // its milestone has not landed).
            None => (true, "tool_disabled"),
        };
        Some(ToolBlock {
            disabled,
            code,
            message: resolved
                .reason
                .unwrap_or("This tool is turned off.")
                .to_owned(),
        })
    }

    /// Tools M006: the refusal for one catalog entry, with the action named
    /// when the entry is part of a merged wire.
    ///
    /// The code is unchanged — `tool_disabled` for an owner choice, the hard
    /// code for a surface or requirement refusal — so a client sees exactly the
    /// same vocabulary. Only the message carries the action and the actions that
    /// are still available, because that is what the model needs to retry well.
    pub fn block_call(&self, spec: &'static ToolSpec) -> Option<ToolBlock> {
        let mut block = self.block(spec.id)?;
        if spec.is_merged() {
            let available = self.available_actions(spec.wire);
            block.message = format!(
                "The `{}` action of `{}` is not available for this run: {} Actions available now: {}.",
                spec.action.unwrap_or_default(),
                spec.wire,
                block.message,
                if available.is_empty() {
                    "none".to_owned()
                } else {
                    available.join(", ")
                }
            );
        }
        Some(block)
    }

    /// Tools M007: the provider-facing names a run starts with — the wires of
    /// every core entry this run has enabled (ADR-0038 decisions 2 and 7).
    ///
    /// "Core" is decided against the surfaces this run *is*, so a scheduled
    /// run or a bot wake gets its retrieval mechanism without spending a
    /// discovery round while an owner-steered chat is left to ask. A wire is
    /// core when at least one of its actions is, so a wire the owner partly
    /// disabled still starts visible. This is the whole of the round-1
    /// advertisement; anything else in the set is reachable only through
    /// `tool_search`, and nothing here can widen the set itself.
    pub fn core_wires(&self) -> std::collections::BTreeSet<String> {
        CATALOG
            .iter()
            .filter(|spec| {
                spec.is_core_on(self.surfaces)
                    && !spec.is_family()
                    && self.enabled.contains(spec.id)
            })
            .map(|spec| spec.wire.to_owned())
            .collect()
    }

    /// The enabled actions of one wire, in catalog order. Used by a refusal
    /// message and by the page, never to widen a grant.
    pub fn available_actions(&self, wire: &str) -> Vec<&'static str> {
        CATALOG
            .iter()
            .filter(|spec| spec.wire == wire && self.enabled.contains(spec.id))
            .filter_map(|spec| spec.action)
            .collect()
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled.contains(id)
    }

    /// Further attenuate a child agent's resolved tool set. This can only
    /// remove tools; the catalog's hard surface and requirement checks remain
    /// authoritative.
    pub fn restrict_to(&mut self, allowed: &[String]) {
        for spec in CATALOG {
            if allowed.iter().any(|name| name == spec.id) {
                continue;
            }
            self.enabled.remove(spec.id);
            if let Some(resolved) = self.resolved.get_mut(spec.id) {
                resolved.enabled = false;
                if resolved.blocked.is_none() {
                    resolved.reason = Some("This tool is not in the parent agent's allowlist.");
                }
            }
        }
    }

    /// Enabled ids in catalog order, for the once-per-run debug log.
    pub fn enabled_ids(&self) -> Vec<&'static str> {
        CATALOG
            .iter()
            .filter(|spec| self.enabled.contains(spec.id))
            .map(|spec| spec.id)
            .collect()
    }

    /// One API row per catalog entry. `enabled` is the owner's choice (stored
    /// value or catalog default); `effective` is whether that choice actually
    /// reaches a new ordinary chat. `available` means the tool exists in this
    /// build at all.
    pub fn rows(&self, settings: &ToolSettings) -> Vec<ToolRow> {
        CATALOG
            .iter()
            .map(|spec| {
                let resolved = self.resolved.get(spec.id);
                ToolRow {
                    id: spec.id,
                    wire: spec.wire,
                    action: spec.action,
                    name: spec.name,
                    description: spec.description,
                    category: spec.category,
                    capability: spec.capability,
                    surfaces: spec.surfaces,
                    tier: spec.tier,
                    default_enabled: spec.default_enabled,
                    enabled: settings.get(spec.id).unwrap_or(spec.default_enabled),
                    available: resolved.is_some_and(|resolved| resolved.available),
                    effective: resolved.is_some_and(|resolved| resolved.enabled),
                    unavailable_reason: resolved.and_then(|resolved| resolved.reason),
                    managed_by: spec.managed_by,
                }
            })
            .collect()
    }
}

/// Tools M005: the soft tool-surface budget, in serialized bytes.
///
/// A goal, not a gate. A run whose provider-facing definitions exceed it still
/// starts and records one `tool_activity` naming the size; the only hard stop is
/// [`eggui_integrations::openai::MAX_TOOL_SURFACE_BYTES`].
///
/// Derived, never picked. On 2026-12-02 the maximum default surface — every
/// hard fact true, no owner override, no plugin and no MCP definition — measured
/// **50 definitions, 38,020 serialized bytes** before Tools M006 merged the
/// wire tools and **27 definitions, 30,147 bytes** after it. The Space line
/// then added the `page` wire, and on 2026-12-05 the same fixture measured
/// **29 definitions, 31,850 bytes**
/// (`maximum_default_surface_fits_the_soft_budget` in `main.rs` prints it on
/// every run). The budget is derived from the largest of those measurements:
/// twice 38,020 is 76,040 bytes, and the budget is 96 KiB, the next 32 KiB
/// boundary above it, so a catalog that grows has
/// room before the goal itself has to move. That test fails when the surface
/// outgrows the budget, so the constant follows the measurement rather than the
/// other way round.
pub const TOOL_SURFACE_SOFT_BUDGET_BYTES: usize = 96 * 1024;

/// The serialized bytes of one round's tool definitions.
///
/// Measured the way the provider boundary measures it: the JSON array alone,
/// not the whole request. Pure and lock-free, so a round may call it every time.
pub fn serialized_definition_bytes(definitions: &[ToolDefinition]) -> usize {
    serde_json::to_vec(definitions).map_or(0, |bytes| bytes.len())
}

/// The largest definitions, largest first, at most `limit`.
///
/// Used by the over-budget activity and the hard refusal so a message names the
/// definitions that actually cost the bytes, not just a total.
pub fn largest_definitions(definitions: &[ToolDefinition], limit: usize) -> Vec<(String, usize)> {
    let mut measured = definitions
        .iter()
        .map(|definition| {
            (
                definition.function.name.clone(),
                serde_json::to_vec(definition).map_or(0, |bytes| bytes.len()),
            )
        })
        .collect::<Vec<_>>();
    measured.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    measured.truncate(limit);
    measured
}

fn reason_for(code: &'static str) -> &'static str {
    match code {
        "surface_unavailable" => "This tool is not available on this run's surface.",
        other => Requirement::message_for_code(other).unwrap_or("This tool is not available."),
    }
}

impl Requirement {
    /// Reverse lookup from a refusal code, so the page and the dispatch body
    /// share one message source.
    pub fn message_for_code(code: &str) -> Option<&'static str> {
        [
            Self::SearchReady,
            Self::ResearchSubagent,
            Self::MemoryPolicy,
            Self::OwnerChat,
            Self::ScheduleCreation,
            Self::Notifications,
            Self::AttachmentsListable,
            Self::AttachmentsReadable,
            Self::DocumentsCompiled,
            Self::CodingRuntime,
            Self::Workspace,
            Self::BotIdentity,
            Self::PluginsConsented,
            Self::McpApproved,
            Self::BrowserReady,
            Self::DelegationAllowed,
            Self::AgentIdentity,
        ]
        .into_iter()
        .find(|requirement| requirement.code() == code)
        .map(|requirement| requirement.message())
    }
}

/// One row of `GET /api/v1/tools`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolRow {
    pub id: &'static str,
    /// Tools M006: the provider-facing tool this row is advertised under, and
    /// the action name inside it. Both are the same for an unmerged entry.
    pub wire: &'static str,
    pub action: Option<&'static str>,
    pub name: &'static str,
    pub description: &'static str,
    pub category: ToolCategory,
    pub capability: CapabilityClass,
    pub surfaces: SurfaceMask,
    /// Tools M007: whether a new run starts with this entry advertised.
    pub tier: ToolTier,
    pub default_enabled: bool,
    pub enabled: bool,
    pub available: bool,
    /// In a new ordinary chat's resolved set.
    pub effective: bool,
    pub unavailable_reason: Option<&'static str>,
    pub managed_by: Option<&'static str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(pairs: &[(&str, bool)]) -> ToolSettings {
        ToolSettings::from_pairs(
            pairs
                .iter()
                .map(|(id, enabled)| ((*id).to_owned(), *enabled)),
        )
    }

    fn names(set: &ToolSet) -> Vec<&'static str> {
        set.enabled_ids()
    }

    fn full_chat() -> ToolAvailability {
        ToolAvailability {
            eggsearch_ready: true,
            knowledge_brief_ready: true,
            subagent_enabled: true,
            memory_allowed: true,
            schedule_task_allowed: true,
            attachments_listable: true,
            attachments_readable: true,
            coding_allowed: true,
            workspace_present: true,
            plugins_allowed: true,
            ..Default::default()
        }
    }

    #[test]
    fn defaults_match_the_current_matrix_on_every_surface() {
        // Ordinary chat with every dependency present.
        let chat = ToolSet::resolve(&full_chat(), &ToolSettings::default());
        assert_eq!(
            names(&chat),
            vec![
                "web_search",
                "fetch",
                "knowledge_brief",
                "research",
                "memory_search",
                "memory_manage",
                "memory_open",
                "schedule_task",
                "ask_question",
                "list_attachments",
                "search_attachments",
                "read_attachment",
                "page_search",
                "page_read",
                "page_create",
                "page_append",
                "page_replace_section",
                "page_attach",
                "page_check_item",
                "write_document",
                "edit_document",
                "build_software",
                "workspace_list",
                "workspace_read",
                "workspace_write",
                "workspace_edit",
                "workspace_search",
                "workspace_exec",
                "plugin",
                "tool_search",
            ]
        );

        // Deep research: search only, never attachments, documents, coding,
        // workspace or bot tools.
        let deep = ToolSet::resolve(
            &ToolAvailability {
                deep_requested: true,
                ..full_chat()
            },
            &ToolSettings::default(),
        );
        assert_eq!(
            names(&deep),
            vec![
                "web_search",
                "fetch",
                "schedule_task",
                "plugin",
                "tool_search"
            ]
        );

        // A scheduled run: no attachments, no schedule_task, no plugin tools.
        // Space M003 widens the two page read actions to the scheduled
        // surface; the proposal action needs a page refresh run, so it stays
        // out of a plain scheduled run.
        let scheduled = ToolSet::resolve(
            &ToolAvailability {
                scheduled: true,
                notify_owner_allowed: true,
                attachments_listable: false,
                attachments_readable: false,
                plugins_allowed: false,
                ..full_chat()
            },
            &ToolSettings::default(),
        );
        assert_eq!(
            names(&scheduled),
            vec![
                "web_search",
                "fetch",
                "knowledge_brief",
                "research",
                "memory_search",
                "memory_open",
                "notify_owner",
                "page_search",
                "page_read",
                "write_document",
                "edit_document",
                "build_software",
                "workspace_list",
                "workspace_read",
                "workspace_write",
                "workspace_edit",
                "workspace_search",
                "workspace_exec",
                "tool_search",
            ]
        );

        // A bot run: chat plus the five bot tools.
        let bot = ToolSet::resolve(
            &ToolAvailability {
                bot_identity: true,
                notify_owner_allowed: true,
                ..full_chat()
            },
            &ToolSettings::default(),
        );
        let bot_names = names(&bot);
        for id in [
            "set_bot_name",
            "bot_schedule_wake",
            "set_bot_continuity",
            "bot_check",
            "memory_propose",
        ] {
            assert!(bot_names.contains(&id), "missing {id}");
        }
    }

    #[test]
    fn a_setting_narrows_but_never_widens_the_hard_layer() {
        let chat = full_chat();
        // Documents off for this run only.
        let narrowed = ToolSet::resolve(&chat, &settings(&[("write_document", false)]));
        assert!(!narrowed.contains("write_document"));
        assert!(narrowed.contains("edit_document"));
        assert!(narrowed.block("write_document").unwrap().disabled);

        // Enabling a bot tool in an ordinary chat cannot widen the surface.
        let widened = ToolSet::resolve(&chat, &settings(&[("bot_check", true)]));
        assert!(!widened.contains("bot_check"));
        let block = widened.block("bot_check").unwrap();
        assert!(!block.disabled, "a surface refusal is not an owner choice");
        assert_eq!(block.code, "surface_unavailable");

        // A workspace tool with no workspace stays unavailable whatever the
        // setting says.
        let no_workspace = ToolSet::resolve(
            &ToolAvailability {
                workspace_present: false,
                ..chat
            },
            &settings(&[("workspace_exec", true)]),
        );
        assert!(!no_workspace.contains("workspace_exec"));
        assert_eq!(
            no_workspace.block("workspace_exec").unwrap().code,
            "workspace_unavailable"
        );

        // Coding off in settings (already reflected in the fact) cannot be
        // re-enabled by a per-tool key.
        let coding_off = ToolSet::resolve(
            &ToolAvailability {
                coding_allowed: false,
                ..chat
            },
            &settings(&[("build_software", true)]),
        );
        assert!(!coding_off.contains("build_software"));
    }

    #[test]
    fn an_unavailable_dependency_cannot_be_enabled_by_a_setting() {
        let chat = full_chat();
        let set = ToolSet::resolve(&chat, &settings(&[("mcp", true)]));
        // Integration M015 is built, but no MCP tool is approved in this chat.
        assert!(!set.contains("mcp__anything"));
        let mcp = set.block("mcp__anything").unwrap();
        assert!(!mcp.disabled);
        assert_eq!(mcp.code, "mcp_unavailable");
        assert!(!set.contains("mcp"));
        // Once the hard fact says a tool is approved the family resolves.
        let approved = ToolSet::resolve(
            &ToolAvailability {
                mcp_allowed: true,
                ..full_chat()
            },
            &ToolSettings::default(),
        );
        assert!(approved.contains("mcp"));
        assert!(approved.contains("mcp__anything"));
    }

    #[test]
    fn browser_tools_need_the_master_switch_and_default_on_when_ready() {
        // A per-tool toggle cannot conjure the owner master switch or an installed browser.
        let no_browser = ToolSet::resolve(
            &ToolAvailability {
                bot_identity: true,
                ..full_chat()
            },
            &settings(&[("browser_navigate", true)]),
        );
        assert!(!no_browser.contains("browser_navigate"));
        let refusal = no_browser.block("browser_navigate").unwrap();
        assert!(!refusal.disabled, "a hard refusal is not an owner choice");
        assert_eq!(refusal.code, "browser_unavailable");
        assert!(no_browser.block("browser__navigate").is_none());

        // Once ready, browser tools are enabled by default on bot and agent surfaces.
        let ready_bot = ToolSet::resolve(
            &ToolAvailability {
                bot_identity: true,
                browser_ready: true,
                ..full_chat()
            },
            &ToolSettings::default(),
        );
        let ready_agent = ToolSet::resolve(
            &ToolAvailability {
                agent_identity: true,
                browser_ready: true,
                ..full_chat()
            },
            &ToolSettings::default(),
        );
        for id in [
            "browser_navigate",
            "browser_back",
            "browser_snapshot",
            "browser_click",
            "browser_type",
            "browser_press",
            "browser_wait",
            "browser_screenshot",
            "browser_upload",
        ] {
            assert!(
                ready_bot.contains(id),
                "{id} must default on for a ready bot"
            );
            assert!(
                ready_agent.contains(id),
                "{id} must default on for a ready agent"
            );
        }

        // Owner overrides still disable a ready tool individually.
        let one = ToolSet::resolve(
            &ToolAvailability {
                browser_ready: true,
                ..full_chat()
            },
            &settings(&[("browser_snapshot", true), ("browser_click", false)]),
        );
        assert!(one.contains("browser_snapshot"));
        assert!(!one.contains("browser_click"));
    }

    #[test]
    fn widened_attachment_and_browser_tools_reach_bot_and_agent_surfaces() {
        for facts in [
            ToolAvailability {
                bot_identity: true,
                browser_ready: true,
                attachments_listable: true,
                attachments_readable: true,
                ..full_chat()
            },
            ToolAvailability {
                agent_identity: true,
                browser_ready: true,
                attachments_listable: true,
                attachments_readable: true,
                ..full_chat()
            },
        ] {
            let set = ToolSet::resolve(&facts, &ToolSettings::default());
            for id in [
                "list_attachments",
                "search_attachments",
                "read_attachment",
                "browser_navigate",
            ] {
                assert!(set.contains(id), "{id} missing from {:?}", facts.surfaces());
            }
        }
    }

    #[test]
    fn browser_tools_stay_off_surfaces_and_when_unready() {
        for facts in [
            ToolAvailability {
                deep_requested: true,
                browser_ready: true,
                ..full_chat()
            },
            ToolAvailability {
                scheduled: true,
                browser_ready: true,
                ..full_chat()
            },
        ] {
            let set = ToolSet::resolve(&facts, &ToolSettings::default());
            assert!(!set.contains("browser_navigate"));
            assert_eq!(
                set.block("browser_navigate").unwrap().code,
                "surface_unavailable"
            );
        }
        let unready_agent = ToolSet::resolve(
            &ToolAvailability {
                agent_identity: true,
                ..full_chat()
            },
            &ToolSettings::default(),
        );
        assert!(!unready_agent.contains("browser_navigate"));
        assert_eq!(
            unready_agent.block("browser_navigate").unwrap().code,
            "browser_unavailable"
        );
    }

    #[test]
    fn an_unknown_name_is_not_the_catalog_guards_business() {
        let set = ToolSet::resolve(&full_chat(), &ToolSettings::default());
        assert!(set.block("made_up_tool").is_none());
        assert!(!set.contains("made_up_tool"));
    }

    #[test]
    fn the_family_toggle_governs_dynamic_tools() {
        let set = ToolSet::resolve(&full_chat(), &settings(&[("plugin", false)]));
        assert!(!set.contains("plugin__echo"));
        assert!(set.block("plugin__echo").unwrap().disabled);
        let back = ToolSet::resolve(&full_chat(), &ToolSettings::default());
        assert!(back.contains("plugin__echo"));
    }

    #[test]
    fn a_disabled_document_degrades_without_a_run_failure() {
        let set = ToolSet::resolve(&full_chat(), &settings(&[("write_document", false)]));
        let block = set.block("write_document").unwrap();
        assert!(block.disabled);
        assert_eq!(block.code, "tool_disabled");
        assert!(block.message.contains("turned off"));
    }

    #[test]
    fn a_stale_or_removed_setting_row_is_ignored() {
        let settings = settings(&[("write_document", false), ("gone_tool", true)]);
        assert_eq!(settings.len(), 1);
        assert_eq!(settings.get("write_document"), Some(false));
        assert_eq!(settings.get("gone_tool"), None);
    }

    #[test]
    fn a004_agent_tools_are_identity_gated_and_have_agent_surfaces() {
        let availability = ToolAvailability {
            agent_identity: true,
            bot_identity: true,
            ..full_chat()
        };
        let set = ToolSet::resolve(&availability, &ToolSettings::default());
        for id in ["manage_agent", "manage_subagent", "task_verify"] {
            assert!(set.contains(id), "{id} should be available to an agent run");
            assert!(entry(id).is_some());
        }
        assert_eq!(
            entry("manage_agent").unwrap().surfaces.names(),
            vec!["bot", "agent"]
        );
        assert_eq!(
            entry("manage_subagent").unwrap().surfaces.names(),
            vec!["agent"]
        );
        assert_eq!(
            entry("task_verify").unwrap().surfaces.names(),
            vec!["bot", "agent"]
        );
        let ordinary = ToolSet::resolve(&full_chat(), &ToolSettings::default());
        assert!(!ordinary.contains("manage_agent"));
        assert!(!ordinary.contains("manage_subagent"));
        assert!(!ordinary.contains("task_verify"));
    }

    #[test]
    fn rows_cover_every_entry_and_report_the_build_state() {
        let settings = ToolSettings::default();
        let set = ToolSet::resolve(&full_chat(), &settings);
        let rows = set.rows(&settings);
        assert_eq!(rows.len(), CATALOG.len());
        let mcp = rows.iter().find(|row| row.id == "mcp").unwrap();
        assert!(mcp.available);
        assert!(mcp.enabled);
        assert!(!mcp.effective);
        assert_eq!(mcp.unavailable_reason, Some("No MCP tool is approved."));
        let write = rows.iter().find(|row| row.id == "write_document").unwrap();
        assert!(write.enabled);
        assert!(write.available);
        assert!(write.effective);
        assert_eq!(
            write.surfaces.names(),
            vec!["chat", "scheduled", "bot", "agent"]
        );
    }

    #[test]
    fn a_settings_snapshot_does_not_change_mid_run() {
        let facts = full_chat();
        let snapshot = settings(&[("memory_search", true)]);
        let first = ToolSet::resolve(&facts, &snapshot);
        // A later write would produce a new snapshot; this one is unchanged.
        let later = settings(&[("memory_search", false)]);
        let second = ToolSet::resolve(&facts, &snapshot);
        assert_eq!(first, second);
        assert!(first.contains("memory_search"));
        assert!(!ToolSet::resolve(&facts, &later).contains("memory_search"));
    }
}
