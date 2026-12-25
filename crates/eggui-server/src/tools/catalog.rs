//! The code-defined catalog of provider-facing tools.
//!
//! Every tool that can appear in a provider request registers exactly one
//! [`ToolSpec`] here. The catalog is the single source of truth for per-tool
//! exposure: [`super::ToolSet::resolve`] turns the run's hard facts plus the
//! owner's settings into the effective set, and `run_tool_definitions` can only
//! emit a definition through an entry. A definition builder with no entry is
//! unreachable and therefore dead code, which fails `-D warnings`.
//!
//! The hard layer (surfaces, dependency requirements) is evaluated before the
//! catalog's owner layer and is never widened by a setting. A disabled tool is
//! absent from the schema and refused at dispatch; an unavailable one is
//! refused with its specific reason code.

use serde::{Serialize, Serializer};

/// The UI group on Settings → Tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    Search,
    Attachments,
    Memory,
    Scheduling,
    Bots,
    Coding,
    Documents,
    Workspace,
    Browser,
    Mcp,
    Plugins,
    Questions,
}

/// What a tool can do, for the Settings badge. This is documentation and UI,
/// not enforcement: enforcement stays in the handler and the surface matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityClass {
    Read,
    Write,
    Execute,
    Network,
    Egress,
}

/// Where a tool is structurally allowed to appear. The run's mask is the union
/// of the surfaces it is: an ordinary chat is `CHAT`; a scheduled run is
/// `SCHEDULED` (plus `BOT` inside a bot conversation); a bot run is `CHAT|BOT`;
/// deep research replaces chat with `DEEP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SurfaceMask(u8);

impl SurfaceMask {
    pub const CHAT: Self = Self(1 << 0);
    pub const SCHEDULED: Self = Self(1 << 1);
    pub const BOT: Self = Self(1 << 2);
    pub const DEEP: Self = Self(1 << 3);
    pub const AGENT: Self = Self(1 << 4);
    /// No surface. The value of "core on no extra surface".
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(0b1_1111);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Stable surface names, in UI order.
    pub fn names(self) -> Vec<&'static str> {
        let mut names = Vec::new();
        for (mask, name) in [
            (Self::CHAT, "chat"),
            (Self::SCHEDULED, "scheduled"),
            (Self::BOT, "bot"),
            (Self::DEEP, "deep_research"),
            (Self::AGENT, "agent"),
        ] {
            if self.intersects(mask) {
                names.push(name);
            }
        }
        names
    }
}

impl Serialize for SurfaceMask {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.names().serialize(serializer)
    }
}

/// A hard dependency of a tool. Each variant reads one fact the server computes
/// before resolution; a setting can never satisfy it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    /// Eggsearch is configured, enabled and has a tool list.
    SearchReady,
    /// The bounded `research` worker is enabled.
    ResearchSubagent,
    /// The Eggsearch server advertised `knowledge_brief`.
    /// A 0.4.4 server and a preset that hides the tool both fail here.
    KnowledgeBriefReady,
    /// The run's memory policy allows memory operations.
    MemoryPolicy,
    /// This is a direct owner chat, not a bot, agent, scheduled, or deep run.
    OwnerChat,
    /// A direct owner chat or bot wake, but not an agent or scheduled run.
    OwnerChatOrBot,
    /// An image-generation connection and model are configured and the
    /// connection resolves for this account. A setting can never satisfy it.
    ImageGenerationReady,
    /// This run may propose a revision: a scheduled page refresh, or a direct
    /// owner chat whose conversation carries a page id.
    PageProposalScope,
    /// An ordinary or bot chat may create a scheduled task.
    ScheduleCreation,
    /// A scheduled or bot run with notifications on.
    Notifications,
    /// At least one non-image attachment in the branch.
    AttachmentsListable,
    /// At least one attachment is extracted and ready.
    AttachmentsReadable,
    /// The `documents` feature is compiled in.
    DocumentsCompiled,
    /// The coding runtime, image and setting are ready.
    CodingRuntime,
    /// This conversation owns a live coding workspace.
    Workspace,
    /// The run belongs to a bot.
    BotIdentity,
    /// The conversation opted into plugin tools.
    PluginsConsented,
    /// At least one MCP tool is approved and the client is present.
    /// A settings change is applied to the next run.
    McpApproved,
    /// The browser master switch is on and an installed browser is present.
    /// Computed by the server; the catalog is the only
    /// consumer, so there is no second exposure decision outside it.
    BrowserReady,
    DelegationAllowed,
    AgentIdentity,
}

impl Requirement {
    /// A stable refusal code. The dispatch guard reports it inside its
    /// `tool_unavailable` body so a specific reason is never lost.
    pub const fn code(self) -> &'static str {
        match self {
            Self::SearchReady => "search_unavailable",
            Self::ResearchSubagent => "research_unavailable",
            Self::KnowledgeBriefReady => "knowledge_brief_unavailable",
            Self::MemoryPolicy => "memory_unavailable",
            Self::OwnerChat => "owner_chat_unavailable",
            Self::OwnerChatOrBot => "owner_or_bot_unavailable",
            Self::ImageGenerationReady => "image_generation_unavailable",
            Self::PageProposalScope => "page_proposal_unavailable",
            Self::ScheduleCreation => "schedule_unavailable",
            Self::Notifications => "notify_unavailable",
            Self::AttachmentsListable | Self::AttachmentsReadable => "file_tools_unavailable",
            Self::DocumentsCompiled => "documents_unavailable",
            Self::CodingRuntime => "coding_unavailable",
            Self::Workspace => "workspace_unavailable",
            Self::BotIdentity => "bot_unavailable",
            Self::PluginsConsented => "plugin_unavailable",
            Self::McpApproved => "mcp_unavailable",
            Self::BrowserReady => "browser_unavailable",
            Self::DelegationAllowed => "delegation_unavailable",
            Self::AgentIdentity => "agent_identity_unavailable",
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::SearchReady => "Web search is not available for this run.",
            Self::ResearchSubagent => "The research worker is not enabled for this run.",
            Self::KnowledgeBriefReady => {
                "The knowledge brief needs Eggsearch 0.4.5 or later with the \"full\" or \"research\" tool preset."
            }
            Self::MemoryPolicy => "Memory is not available for this chat.",
            Self::OwnerChat => "This action is available only in direct owner chats.",
            Self::OwnerChatOrBot => {
                "This action is available only in a direct owner chat or bot wake."
            }
            Self::ImageGenerationReady => {
                "Image generation is not configured. Turn it on and choose a connection and model in Settings → General."
            }
            Self::PageProposalScope => {
                "This action is available only in a page refresh run or a page chat about a page."
            }
            Self::ScheduleCreation => "This run cannot create a scheduled task.",
            Self::Notifications => "This run cannot notify you.",
            Self::AttachmentsListable => "This conversation branch has no readable attachment.",
            Self::AttachmentsReadable => "No attachment in this branch is extracted and ready.",
            Self::DocumentsCompiled => "Document tools are not built in this configuration.",
            Self::CodingRuntime => {
                "Coding is not available for this run. It needs a ready coding runtime and a pinned coding image."
            }
            Self::Workspace => "This conversation has no coding workspace.",
            Self::BotIdentity => "This run does not belong to a bot.",
            Self::PluginsConsented => "Plugin tools are not enabled for this conversation.",
            Self::McpApproved => "No MCP tool is approved.",
            Self::BrowserReady => {
                "The browser is not available. Turn it on in Settings and install Chrome, Chromium, Edge or Brave."
            }
            Self::DelegationAllowed => "This agent has no available delegation slots.",
            Self::AgentIdentity => "This run does not belong to an agent.",
        }
    }

    pub const fn satisfied(self, facts: &ToolAvailability) -> bool {
        match self {
            Self::SearchReady => facts.eggsearch_ready,
            Self::ResearchSubagent => facts.subagent_enabled,
            Self::KnowledgeBriefReady => facts.knowledge_brief_ready,
            Self::MemoryPolicy => facts.memory_allowed,
            Self::OwnerChat => {
                !facts.bot_identity
                    && !facts.agent_identity
                    && !facts.scheduled
                    && !facts.deep_requested
            }
            Self::OwnerChatOrBot => {
                !facts.agent_identity && !facts.scheduled && !facts.deep_requested
            }
            Self::ImageGenerationReady => facts.image_generation_ready,
            Self::PageProposalScope => (facts.scheduled && facts.page_refresh) || facts.page_chat,
            Self::ScheduleCreation => facts.schedule_task_allowed,
            Self::Notifications => facts.notify_owner_allowed,
            Self::AttachmentsListable => facts.attachments_listable,
            Self::AttachmentsReadable => facts.attachments_readable,
            Self::DocumentsCompiled => cfg!(feature = "documents"),
            Self::CodingRuntime => facts.coding_allowed,
            Self::Workspace => facts.workspace_present,
            Self::BotIdentity => facts.bot_identity,
            Self::PluginsConsented => facts.plugins_allowed,
            Self::McpApproved => facts.mcp_allowed,
            Self::BrowserReady => facts.browser_ready,
            Self::DelegationAllowed => facts.delegation_allowed,
            Self::AgentIdentity => facts.agent_identity,
        }
    }
}

/// The hard facts of one run, computed by the server before resolution. These
/// are never owner-editable: they are the surface, the dependency state and the
/// bot identity/consent layer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolAvailability {
    pub eggsearch_ready: bool,
    /// The Eggsearch client is present, web search is on
    /// and the last probe advertised `knowledge_brief`. It is a hard fact,
    /// never an owner toggle.
    pub knowledge_brief_ready: bool,
    pub deep_requested: bool,
    pub subagent_enabled: bool,
    pub memory_allowed: bool,
    pub schedule_task_allowed: bool,
    pub notify_owner_allowed: bool,
    pub attachments_listable: bool,
    pub attachments_readable: bool,
    pub coding_allowed: bool,
    /// An image-generation connection and model are configured and the
    /// connection resolves for this account.
    pub image_generation_ready: bool,
    /// A live coding workspace belongs to this conversation.
    pub workspace_present: bool,
    /// The run belongs to a bot (ADR-0020 grants are applied here).
    pub bot_identity: bool,
    pub scheduled: bool,
    /// The scheduled task belongs to a page refresh.
    pub page_refresh: bool,
    /// This run is a direct owner chat whose conversation carries
    /// a page id, so it may propose a revision of that page.
    pub page_chat: bool,
    pub plugins_allowed: bool,
    /// The MCP host is attached, the kill switch is on and at
    /// least one tool is approved. Per-conversation consent and bot grants are
    /// enforced at dispatch, not here, so a refusal can name the exact reason.
    pub mcp_allowed: bool,
    /// The `browser_enabled` master switch is on and one of
    /// the supported browsers is installed. It is a hard fact, never a per-run
    /// owner toggle; the nine catalog entries stay individually disableable.
    pub browser_ready: bool,
    pub agent_identity: bool,
    pub agent_depth: u32,
    pub delegation_allowed: bool,
}

impl ToolAvailability {
    /// The surface set this run is. Deep research replaces ordinary chat; a
    /// scheduled run is its own surface; a bot run is chat plus bot.
    pub fn surfaces(&self) -> SurfaceMask {
        if self.agent_identity && !self.bot_identity {
            return SurfaceMask::AGENT;
        }
        let base = if self.deep_requested {
            SurfaceMask::DEEP
        } else if self.scheduled {
            SurfaceMask::SCHEDULED
        } else {
            SurfaceMask::CHAT
        };
        let base = if self.bot_identity {
            base.union(SurfaceMask::BOT)
        } else {
            base
        };
        if self.agent_identity {
            base.union(SurfaceMask::AGENT)
        } else {
            base
        }
    }

    /// The page's preview: a new ordinary chat with a configured search
    /// integration, no attachments and no workspace. It is only a summary.
    pub fn page_preview() -> Self {
        Self {
            eggsearch_ready: true,
            // The preview never probes, so the brief's own capability is not
            // claimed here; the route reads the cached probe instead.
            knowledge_brief_ready: false,
            subagent_enabled: true,
            memory_allowed: true,
            schedule_task_allowed: true,
            coding_allowed: true,
            ..Self::default()
        }
    }
}

/// Whether a tool has been built yet. A pending tool is
/// listed with its reason and can never be enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildState {
    Built,
    NotCompiled,
}

impl BuildState {
    pub const fn available(self) -> bool {
        matches!(self, Self::Built)
    }

    pub const fn reason(self) -> Option<&'static str> {
        match self {
            Self::Built => None,
            Self::NotCompiled => Some("This tool is not built in this configuration."),
        }
    }
}

/// Whether calls to a tool may overlap within one assistant turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToolExecution {
    /// The safe default: execute in model call order as a barrier.
    #[default]
    Exclusive,
    /// An independent read whose effects are merged in model call order.
    ConcurrentRead,
}

/// The per-run counter a concurrent tool must reserve before dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolBudgetClass {
    Calls,
    Searches,
    Fetches,
    MemorySearches,
    None,
}

/// Whether a run is given this entry in its first round.
///
/// The tier is not a popularity or cost ranking. ADR-0038 decision 2 defines it
/// structurally: an entry is `Core` only when the run's own loop would dead-end
/// without it, and every core entry has to say which part of the rule it
/// satisfies in [`CoreReason`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolTier {
    /// Advertised in round 1 on every surface the entry can reach.
    Core,
    /// Advertised only after `tool_search` returns it.
    Discoverable,
}

/// Why an entry is core, in ADR-0038 decision 2's own terms. This is the rule
/// stated as data: a new entry declares the clause it meets, or it is
/// discoverable by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreReason {
    /// The harness loop itself calls it to report, block, hand off, wake or
    /// govern a delegated run.
    RunProtocol,
    /// It is how the run talks to the owner.
    TalkToOwner,
    /// It is the memory-write path selected for this run.
    MemoryWritePath,
    /// It is the surface's own mechanism: a deep-research run's worker.
    SurfaceMechanism,
    /// It is the discovery tool itself.
    Discovery,
}

/// One catalog entry. `id` is the tool name, except for a family whose tools
/// are discovered at run time (`plugin__*`, `mcp__*`). The nine browser tools
/// are a closed surface, so each is its own entry.
#[derive(Debug)]
pub struct ToolSpec {
    pub id: &'static str,
    /// The provider-facing tool this entry is an action of. Equal
    /// to `id` when the entry is its own tool.
    pub wire: &'static str,
    /// The action name inside `wire`, or `None` when the entry is its own
    /// tool. The pair `(wire, action)` is unique across the catalog.
    pub action: Option<&'static str>,
    pub name: &'static str,
    pub description: &'static str,
    pub category: ToolCategory,
    pub capability: CapabilityClass,
    pub surfaces: SurfaceMask,
    pub default_enabled: bool,
    pub requirements: &'static [Requirement],
    /// An existing coarse switch that owns the control for this tool.
    pub managed_by: Option<&'static str>,
    /// Set for a family entry: the tool-name prefix it governs.
    pub family_prefix: Option<&'static str>,
    /// Whether independent calls to this tool may overlap.
    pub execution: ToolExecution,
    /// The per-run counter reserved before concurrent dispatch.
    pub budget: ToolBudgetClass,
    /// Round-1 advertisement on an owner-steered chat, which is
    /// what the Settings page reports (ADR-0038 decision 2).
    pub tier: ToolTier,
    /// Surfaces other than an owner-steered chat where this entry is core
    /// anyway, because the run there has no owner to steer it and a discovery
    /// round is the most expensive round it has (ADR-0038 decision 7).
    pub core_on: SurfaceMask,
    /// The core rule clause this entry satisfies; `Some` exactly when the entry
    /// is core somewhere — `tier == Core` or a non-empty `core_on` — which the
    /// catalog invariant test enforces.
    ///
    /// No run reads it: it is the rule written down as data, so that adding an
    /// entry forces the author to say which clause it meets and the catalog test
    /// can check that they did. That is the whole of its use, hence the allow.
    #[allow(dead_code)]
    pub core_reason: Option<CoreReason>,
}

impl ToolSpec {
    pub const fn is_family(&self) -> bool {
        self.family_prefix.is_some()
    }

    /// True when this entry is one action of a shared wire tool, so its
    /// provider-facing name is `wire` plus an `action` argument rather than
    /// `id`.
    pub const fn is_merged(&self) -> bool {
        self.action.is_some()
    }

    /// True when this entry is advertised in the first round on
    /// every surface it can reach.
    pub const fn is_core(&self) -> bool {
        matches!(self.tier, ToolTier::Core)
    }

    /// True when this entry is core on a run whose mask is
    /// `surfaces`. A core entry is core everywhere it is available; a
    /// surface-core entry adds the surfaces named in `core_on`.
    pub const fn is_core_on(&self, surfaces: SurfaceMask) -> bool {
        self.is_core() || self.core_on.intersects(surfaces)
    }

    /// Build state. Documents depend on the feature; every other built tool is
    /// available and its run availability is the hard layer.
    pub fn build_state(&self) -> BuildState {
        match self.id {
            "write_document" | "edit_document" => {
                if cfg!(feature = "documents") {
                    BuildState::Built
                } else {
                    BuildState::NotCompiled
                }
            }
            _ => BuildState::Built,
        }
    }

    /// The hard layer: surface then requirements. `Some` is the refusal code.
    pub fn hard_refusal(&self, facts: &ToolAvailability) -> Option<&'static str> {
        if !self.surfaces.intersects(facts.surfaces()) {
            return Some("surface_unavailable");
        }
        self.requirements
            .iter()
            .find(|requirement| !requirement.satisfied(facts))
            .map(|requirement| requirement.code())
    }
}

const CHAT_OR_LATER: SurfaceMask = SurfaceMask::CHAT
    .union(SurfaceMask::SCHEDULED)
    .union(SurfaceMask::BOT)
    .union(SurfaceMask::AGENT);

/// The surfaces with no owner in the loop. A discovery round costs a round
/// everywhere, and it costs the most here: a scheduled run and a bot wake are
/// capped by [ADR-0009] budgets and the Thorough profile, and a child agent's
/// parent is waiting. ADR-0038 decision 7 requires these to reach their own
/// retrieval without a discovery, which is why `web_search` and `fetch` are
/// core on them and discoverable in an owner-steered chat.
///
/// [ADR-0009]: ../../../plans/adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md
const AUTONOMOUS: SurfaceMask = SurfaceMask::DEEP
    .union(SurfaceMask::SCHEDULED)
    .union(SurfaceMask::BOT)
    .union(SurfaceMask::AGENT);

/// The catalog. Order is the definition order a provider sees.
pub const CATALOG: &[ToolSpec] = &[
    ToolSpec {
        id: "web_search",
        wire: "web_search",
        action: None,
        name: "Web search",
        description: "Search the web and return filtered, annotated source cards.",
        category: ToolCategory::Search,
        capability: CapabilityClass::Network,
        surfaces: SurfaceMask::ALL,
        default_enabled: true,
        requirements: &[Requirement::SearchReady],
        managed_by: Some("web_search_enabled"),
        family_prefix: None,
        execution: ToolExecution::ConcurrentRead,
        budget: ToolBudgetClass::Searches,
        tier: ToolTier::Discoverable,
        core_reason: Some(CoreReason::SurfaceMechanism),
        core_on: AUTONOMOUS,
    },
    ToolSpec {
        id: "fetch",
        wire: "fetch",
        action: None,
        name: "Web fetch",
        description: "Read one to five http or https URLs; the URL need not appear in this run's search results.",
        category: ToolCategory::Search,
        capability: CapabilityClass::Network,
        surfaces: SurfaceMask::ALL,
        default_enabled: true,
        requirements: &[Requirement::SearchReady],
        managed_by: Some("web_search_enabled"),
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Fetches,
        tier: ToolTier::Discoverable,
        core_reason: Some(CoreReason::SurfaceMechanism),
        core_on: AUTONOMOUS,
    },
    ToolSpec {
        id: "knowledge_brief",
        wire: "knowledge_brief",
        action: None,
        name: "Knowledge brief",
        description: "Find dated developments after the model's knowledge cutoff and return them as cited source links.",
        category: ToolCategory::Search,
        capability: CapabilityClass::Network,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::SearchReady, Requirement::KnowledgeBriefReady],
        managed_by: Some("web_search_enabled"),
        family_prefix: None,
        execution: ToolExecution::ConcurrentRead,
        budget: ToolBudgetClass::Searches,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "research",
        wire: "research",
        action: None,
        name: "Research worker",
        description: "Run bounded parallel retrieval workers and return cited evidence bundles.",
        category: ToolCategory::Search,
        capability: CapabilityClass::Network,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::SearchReady, Requirement::ResearchSubagent],
        managed_by: Some("web_search_enabled"),
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        // Discoverable: an owner-steered chat can search for itself and decide
        // whether to fan out, so nothing in the loop dead-ends without it. The
        // surface that IS a research worker is the deep surface, and it does not
        // reach this entry at all — its own retrieval is core through
        // `AUTONOMOUS` instead.
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "memory_search",
        wire: "memory_search",
        action: None,
        name: "Memory search",
        description: "Search applicable facts, and subject-owned episodes and summaries, with bounded filters and paging.",
        category: ToolCategory::Memory,
        capability: CapabilityClass::Read,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::MemoryPolicy],
        managed_by: Some("memory_enabled"),
        family_prefix: None,
        execution: ToolExecution::ConcurrentRead,
        budget: ToolBudgetClass::MemorySearches,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "memory_manage",
        wire: "memory_manage",
        action: None,
        name: "Manage memory",
        description: "Add, update or delete owner memory using exact evidence from this chat.",
        category: ToolCategory::Memory,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT,
        default_enabled: true,
        requirements: &[Requirement::MemoryPolicy, Requirement::OwnerChat],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "memory_open",
        wire: "memory_open",
        action: None,
        name: "Open memory",
        description: "Open one full memory record inside the effective scope.",
        category: ToolCategory::Memory,
        capability: CapabilityClass::Read,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::MemoryPolicy],
        managed_by: Some("memory_enabled"),
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::MemorySearches,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "schedule_task",
        wire: "schedule_task",
        action: None,
        name: "Schedule a task",
        description: "Create one recurring or one-off scheduled task from this chat.",
        category: ToolCategory::Scheduling,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::DEEP),
        default_enabled: true,
        requirements: &[Requirement::ScheduleCreation],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "ask_question",
        wire: "ask_question",
        action: None,
        name: "Ask the owner",
        description: "Ask the owner one or more structured questions and wait for the answers.",
        category: ToolCategory::Questions,
        capability: CapabilityClass::Execute,
        surfaces: SurfaceMask::CHAT.union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::TalkToOwner),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "notify_owner",
        wire: "notify_owner",
        action: None,
        name: "Notify the owner",
        description: "Queue one local notification from a scheduled or bot run.",
        category: ToolCategory::Scheduling,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::SCHEDULED.union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[Requirement::Notifications],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::TalkToOwner),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "list_attachments",
        wire: "list_attachments",
        action: None,
        name: "List attachments",
        description: "List the documents attached to this conversation branch.",
        category: ToolCategory::Attachments,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::AttachmentsListable],
        managed_by: Some("attachment_tools_enabled"),
        family_prefix: None,
        execution: ToolExecution::ConcurrentRead,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "search_attachments",
        wire: "search_attachments",
        action: None,
        name: "Search attachments",
        description: "Search the extracted text of this branch's documents.",
        category: ToolCategory::Attachments,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::AttachmentsReadable],
        managed_by: Some("attachment_tools_enabled"),
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "read_attachment",
        wire: "read_attachment",
        action: None,
        name: "Read an attachment",
        description: "Read a bounded page range from one extracted document.",
        category: ToolCategory::Attachments,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::AttachmentsReadable],
        managed_by: Some("attachment_tools_enabled"),
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "generate_image",
        wire: "generate_image",
        action: None,
        name: "Generate image",
        description: "Generate one image from a text prompt with the configured image-generation model and attach it to this reply.",
        category: ToolCategory::Attachments,
        capability: CapabilityClass::Egress,
        surfaces: SurfaceMask::CHAT,
        default_enabled: true,
        requirements: &[Requirement::OwnerChat, Requirement::ImageGenerationReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_search",
        wire: "page",
        action: Some("search"),
        name: "Search pages",
        description: "Search page titles and bodies; return up to eight matching pages with paths and short excerpts.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::SCHEDULED)
            .union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_read",
        wire: "page",
        action: Some("read"),
        name: "Read a page",
        description: "Read one page with its path and attached Library files; the body is capped at 32 KiB and any cut is disclosed.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::SCHEDULED)
            .union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_propose_revision",
        wire: "page",
        action: Some("propose_revision"),
        name: "Propose a page revision",
        description: "Submit a complete candidate page revision for owner review; this never writes the page head. The body is limited to 16 KiB.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT.union(SurfaceMask::SCHEDULED),
        default_enabled: true,
        requirements: &[Requirement::PageProposalScope],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_create",
        wire: "page",
        action: Some("create"),
        name: "Create a page",
        description: "Create a page with a title, optional parent and up to 8 KiB of Markdown.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT.union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[Requirement::OwnerChatOrBot],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_append",
        wire: "page",
        action: Some("append"),
        name: "Append to a page",
        description: "Append up to 8 KiB of Markdown to a page using its expected revision.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT.union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[Requirement::OwnerChatOrBot],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_replace_section",
        wire: "page",
        action: Some("replace_section"),
        name: "Replace a page section",
        description: "Replace exactly one matching Markdown heading section, outside fenced code, using its expected revision and up to 8 KiB of Markdown.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT.union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[Requirement::OwnerChatOrBot],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_attach",
        wire: "page",
        action: Some("attach"),
        name: "Attach a Library file to a page",
        description: "Attach one existing Library file by reference. This is idempotent and does not create a page revision.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT.union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[Requirement::OwnerChatOrBot],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "page_check_item",
        wire: "page",
        action: Some("check_item"),
        name: "Check a page checklist item",
        description: "Check or uncheck exactly one checklist item on a page by its exact item text. An ambiguous text is refused and names the match count.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT.union(SurfaceMask::BOT),
        default_enabled: true,
        requirements: &[Requirement::OwnerChatOrBot],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "write_document",
        wire: "write_document",
        action: None,
        name: "Write a document",
        description: "Create a DOCX, XLSX, PPTX or Markdown document as an attachment.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::DocumentsCompiled],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "edit_document",
        wire: "edit_document",
        action: None,
        name: "Edit a document",
        description: "Edit a DOCX or XLSX attachment and save a new copy.",
        category: ToolCategory::Documents,
        capability: CapabilityClass::Write,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::DocumentsCompiled],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "build_software",
        wire: "build_software",
        action: None,
        name: "Build software",
        description: "Delegate one coding turn to a Linux VM workspace.",
        category: ToolCategory::Coding,
        capability: CapabilityClass::Execute,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::CodingRuntime],
        managed_by: Some("coding_enabled"),
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "workspace_list",
        wire: "workspace",
        action: Some("list"),
        name: "List workspace files",
        description: "List files and directories in this conversation's workspace.",
        category: ToolCategory::Workspace,
        capability: CapabilityClass::Read,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::Workspace],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "workspace_read",
        wire: "workspace",
        action: Some("read"),
        name: "Read a workspace file",
        description: "Read a bounded byte range from one workspace file.",
        category: ToolCategory::Workspace,
        capability: CapabilityClass::Read,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::Workspace],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "workspace_write",
        wire: "workspace",
        action: Some("write"),
        name: "Write a workspace file",
        description: "Create or replace one workspace file atomically.",
        category: ToolCategory::Workspace,
        capability: CapabilityClass::Write,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::Workspace],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "workspace_edit",
        wire: "workspace",
        action: Some("edit"),
        name: "Edit a workspace file",
        description: "Replace exactly one occurrence in a workspace file.",
        category: ToolCategory::Workspace,
        capability: CapabilityClass::Write,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::Workspace],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "workspace_search",
        wire: "workspace",
        action: Some("search"),
        name: "Search workspace files",
        description: "Search workspace text for a literal string or bounded regular expression.",
        category: ToolCategory::Workspace,
        capability: CapabilityClass::Read,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::Workspace],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Calls,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "workspace_exec",
        wire: "workspace",
        action: Some("exec"),
        name: "Run a workspace command",
        description: "Run one bounded command inside the workspace VM.",
        category: ToolCategory::Workspace,
        capability: CapabilityClass::Execute,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::Workspace],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "set_bot_name",
        wire: "bot",
        action: Some("set_name"),
        name: "Set the bot name",
        description: "Rename the bot that owns this conversation.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT,
        default_enabled: true,
        requirements: &[Requirement::BotIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "bot_schedule_wake",
        wire: "bot",
        action: Some("schedule_wake"),
        name: "Schedule a bot wake",
        description: "Schedule this bot's next autonomous wake.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT,
        default_enabled: true,
        requirements: &[Requirement::BotIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "set_bot_continuity",
        wire: "bot",
        action: Some("set_continuity"),
        name: "Set bot continuity",
        description: "Refresh this bot's bounded continuity note.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT,
        default_enabled: true,
        requirements: &[Requirement::BotIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "bot_check",
        // Its `name` parameter is a check name, not a bot name, and the
        // two schemas are incompatible, so the wire cannot carry both without
        // oneOf. It stays its own tool.
        wire: "bot_check",
        action: None,
        name: "Manage bot checks",
        description: "Create and manage deterministic checks that wake this bot.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Execute,
        surfaces: SurfaceMask::BOT,
        default_enabled: true,
        requirements: &[Requirement::BotIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "memory_propose",
        wire: "memory_propose",
        action: None,
        name: "Propose a memory",
        description: "Propose one memory change for the owner to apply.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT,
        default_enabled: true,
        requirements: &[Requirement::BotIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::MemoryWritePath),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "memory_harness_log",
        wire: "memory_harness_log",
        action: None,
        name: "Memory harness decision log",
        description: "Read bounded, read-only decisions from this bot's memory harness development.",
        category: ToolCategory::Memory,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::MemoryWritePath),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "delegate_agent",
        wire: "agent_lifecycle",
        action: Some("delegate"),
        name: "Delegate work",
        description: "Delegate one bounded work item to a child agent.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT.union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::DelegationAllowed],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "ask_parent",
        wire: "agent_messages",
        action: Some("ask_parent"),
        name: "Ask parent agent",
        description: "Ask the parent agent a question and wait for its answer.",
        category: ToolCategory::Questions,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "answer_agent",
        wire: "agent_messages",
        action: Some("answer_agent"),
        name: "Answer an agent",
        description: "Answer an internal question from a child agent.",
        category: ToolCategory::Questions,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT.union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "report_parent",
        wire: "agent_messages",
        action: Some("report_parent"),
        name: "Report to parent",
        description: "Submit a structured result for parent review.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "request_capability",
        wire: "agent_capabilities",
        action: Some("request"),
        name: "Request a capability",
        description: "Request an additional capability from the parent agent.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "grant_capability",
        wire: "agent_capabilities",
        action: Some("grant"),
        name: "Grant an agent capability",
        description: "Grant a descendant only a capability in the current effective set.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "revoke_capability",
        wire: "agent_capabilities",
        action: Some("revoke"),
        name: "Revoke an agent capability",
        description: "Revoke a grant made by this agent or a descendant grant.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "resolve_capability_request",
        wire: "agent_capabilities",
        action: Some("resolve_request"),
        name: "Resolve a capability request",
        description: "Grant, deny or escalate a descendant capability request.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "memory_remember",
        wire: "memory_remember",
        action: None,
        name: "Remember task evidence",
        description: "Store one evidence-backed note in your own agent scope; it is active under bot autonomy and quarantined for review otherwise.",
        category: ToolCategory::Memory,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::MemoryWritePath),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "request_budget",
        wire: "agent_budget",
        action: Some("request_budget"),
        name: "Request a budget",
        description: "Request additional token budget from the parent agent.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "request_slots",
        wire: "agent_budget",
        action: Some("request_slots"),
        name: "Request slots",
        description: "Request additional delegation slots from the parent agent.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "manage_agent",
        // It already takes an `action` of its own (pause, archive, ...),
        // which cannot share a wire with the discriminator. It stays its own
        // tool; it stays separate.
        wire: "manage_agent",
        action: None,
        name: "Manage an agent",
        description: "The root agent can pause, activate, archive, delete, repurpose, supersede or move agents.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT.union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "manage_subagent",
        // Same `action` collision as manage_agent.
        wire: "manage_subagent",
        action: None,
        name: "Manage a subagent",
        description: "A lead manages agents in its own subtree.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::AGENT,
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "task_verify",
        wire: "agent_lifecycle",
        action: Some("task_verify"),
        name: "Verify delegated work",
        description: "Verify or reject another agent's completed work item.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::BOT.union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "read_task_result",
        wire: "agent_lifecycle",
        action: Some("read_task_result"),
        name: "Read delegated result",
        description: "Read a bounded structured result from an item in your subtree.",
        category: ToolCategory::Bots,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::BOT.union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::AgentIdentity],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::RunProtocol),
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "plugin",
        wire: "plugin",
        action: None,
        name: "Plugin tools",
        description: "Tools exposed by an enabled MCP Apps plugin (plugin__*).",
        category: ToolCategory::Plugins,
        capability: CapabilityClass::Egress,
        surfaces: SurfaceMask::ALL,
        default_enabled: true,
        requirements: &[Requirement::PluginsConsented],
        managed_by: None,
        family_prefix: Some("plugin__"),
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_navigate",
        wire: "browser",
        action: Some("navigate"),
        name: "Open a page",
        description: "Navigate the dedicated browser to one http or https URL and read its accessibility tree.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Network,
        // Ordinary chat only: never deep research, a scheduled run or a bot.
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_back",
        wire: "browser",
        action: Some("back"),
        name: "Go back",
        description: "Return the browser to the previous history entry.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Network,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_snapshot",
        wire: "browser",
        action: Some("snapshot"),
        name: "Read the page",
        description: "Read the current page as a bounded accessibility tree with element refs.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_click",
        wire: "browser",
        action: Some("click"),
        name: "Click an element",
        description: "Click one element from the current snapshot by its ref.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_type",
        wire: "browser",
        action: Some("type"),
        name: "Type into a field",
        description: "Type text into one non-password field and optionally submit.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_press",
        wire: "browser",
        action: Some("press"),
        name: "Press a key",
        description: "Press one keyboard key, optionally after focusing an element ref.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_wait",
        wire: "browser",
        action: Some("wait"),
        name: "Wait for the page",
        description: "Wait for a load, a selector or literal text, up to the timeout.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_screenshot",
        wire: "browser",
        action: Some("screenshot"),
        name: "Screenshot the page",
        description: "Capture the page as a PNG attachment and Library asset.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Network,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "browser_upload",
        wire: "browser",
        action: Some("upload"),
        name: "Upload a file",
        description: "Attach one existing conversation attachment to a file input.",
        category: ToolCategory::Browser,
        capability: CapabilityClass::Write,
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::BrowserReady],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "mcp",
        wire: "mcp",
        action: None,
        name: "MCP tools",
        description: "Tools from owner-added MCP servers (mcp__*).",
        category: ToolCategory::Mcp,
        capability: CapabilityClass::Egress,
        // Ordinary chat, explicitly granted bot runs and capability-checked
        // agent runs. Deep research and scheduled runs never receive MCP tools.
        surfaces: SurfaceMask::CHAT
            .union(SurfaceMask::BOT)
            .union(SurfaceMask::AGENT),
        default_enabled: true,
        requirements: &[Requirement::McpApproved],
        managed_by: None,
        family_prefix: Some("mcp__"),
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Discoverable,
        core_reason: None,
        core_on: SurfaceMask::NONE,
    },
    ToolSpec {
        id: "tool_search",
        wire: "tool_search",
        action: None,
        name: "Find more tools",
        description: "Load tools this run is allowed to use but has not been given yet. Call with no arguments to list every remaining tool, or with a query to search by name and purpose. A loaded tool is callable from the next turn.",
        category: ToolCategory::Search,
        capability: CapabilityClass::Read,
        surfaces: SurfaceMask::ALL,
        default_enabled: true,
        requirements: &[],
        managed_by: None,
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::None,
        tier: ToolTier::Core,
        core_reason: Some(CoreReason::Discovery),
        core_on: SurfaceMask::NONE,
    },
];

/// Every catalog entry the provider-facing name `wire` governs, in catalog
/// order. A name that is not a wire yields nothing, so this is also how a
/// dispatch decides whether a call names a merged tool.
pub fn wire_entries(wire: &str) -> impl Iterator<Item = &'static ToolSpec> + '_ {
    CATALOG.iter().filter(move |spec| spec.wire == wire)
}

/// Lookup by exact id.
pub fn entry(id: &str) -> Option<&'static ToolSpec> {
    CATALOG.iter().find(|spec| spec.id == id)
}

/// Lookup by provider tool name, including a family prefix.
pub fn family_for(name: &str) -> Option<&'static ToolSpec> {
    entry(name).or_else(|| {
        CATALOG.iter().find(|spec| {
            spec.family_prefix
                .is_some_and(|prefix| name.starts_with(prefix) && name.len() > prefix.len())
        })
    })
}

/// A `tool.<id>.enabled` id: lowercase ASCII, digits and underscores, 1-64.
pub fn valid_setting_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{ToolSet, ToolSettings};

    #[test]
    fn catalog_ids_are_unique_and_valid_setting_ids() {
        let mut seen = std::collections::BTreeSet::new();
        for spec in CATALOG {
            assert!(seen.insert(spec.id), "duplicate catalog id {}", spec.id);
            assert!(valid_setting_id(spec.id), "invalid id {}", spec.id);
            assert!(!spec.name.is_empty());
            assert!(!spec.description.is_empty());
            assert!(
                spec.surfaces != SurfaceMask::default(),
                "{} has no surface",
                spec.id
            );
        }
    }

    /// The rule is data, and the data agrees with itself.
    ///
    /// The biconditional is the contract: an entry is core exactly when it
    /// names the clause of ADR-0038 decision 2 that it satisfies. A new entry
    /// therefore has to decide, and the compiler makes it say so.
    #[test]
    fn every_entry_declares_a_tier_and_the_core_rule_clause_it_meets() {
        for spec in CATALOG {
            // The biconditional, with the surface dimension folded in: an entry
            // is core somewhere exactly when it names the clause it meets.
            let core_somewhere = spec.is_core() || spec.core_on != SurfaceMask::NONE;
            match (core_somewhere, spec.core_reason) {
                (true, Some(_)) | (false, None) => {}
                _ => panic!("{} disagrees with the core rule", spec.id),
            }
            // And a surface-core entry names only surfaces it can actually reach.
            assert!(
                spec.core_on == SurfaceMask::NONE || spec.core_on.intersects(spec.surfaces),
                "{} declares a surface it cannot reach",
                spec.id
            );
            // A family entry is never advertised under its own name, so it can
            // only be discoverable.
            if spec.is_family() {
                assert!(!spec.is_core(), "{} is a family", spec.id);
            }
        }
        // The discovery tool is always advertised, or nothing could be loaded.
        assert!(entry("tool_search").is_some_and(ToolSpec::is_core));
        // The loop's own protocol is core: every entry of the delegating and bot
        // wires, so a run can report, block and wake without a discovery round.
        for wire in [
            "agent_lifecycle",
            "agent_messages",
            "agent_capabilities",
            "agent_budget",
            "bot",
        ] {
            let entries = wire_entries(wire).collect::<Vec<_>>();
            assert!(!entries.is_empty(), "{wire} has no entries");
            for spec in entries {
                assert!(spec.is_core(), "{} is loop protocol but not core", spec.id);
            }
        }
    }

    /// The memory-write clause names two tools with "or", and that "or" is a
    /// property of the catalog rather than of the run: the two never share a
    /// surface, so a run resolves at most one of them and reads it from
    /// `MemoryWriteMode::tool`.
    #[test]
    fn the_two_memory_write_paths_never_reach_the_same_surface() {
        let remember = entry("memory_remember").unwrap();
        let propose = entry("memory_propose").unwrap();
        assert!(
            !remember.surfaces.intersects(propose.surfaces),
            "a run could then be handed two write paths at once"
        );
        for spec in [remember, propose] {
            assert!(spec.is_core(), "{} is a write path", spec.id);
        }
    }

    #[test]
    fn canonical_fetch_is_core_on_the_four_autonomous_surfaces() {
        let fetch = entry("fetch").expect("canonical fetch catalog entry");
        assert_eq!(fetch.wire, "fetch");
        assert_eq!(fetch.tier, ToolTier::Discoverable);
        assert_eq!(fetch.core_reason, Some(CoreReason::SurfaceMechanism));
        assert!(
            entry("web_fetch").is_none(),
            "the old wire is not in the catalog"
        );

        let availabilities = [
            ToolAvailability {
                deep_requested: true,
                eggsearch_ready: true,
                ..Default::default()
            },
            ToolAvailability {
                scheduled: true,
                eggsearch_ready: true,
                ..Default::default()
            },
            ToolAvailability {
                bot_identity: true,
                eggsearch_ready: true,
                ..Default::default()
            },
            ToolAvailability {
                agent_identity: true,
                eggsearch_ready: true,
                ..Default::default()
            },
        ];
        for availability in availabilities {
            let surface = availability.surfaces();
            let core = ToolSet::resolve(&availability, &ToolSettings::default()).core_wires();
            assert!(
                core.contains("fetch"),
                "fetch must be core on {:?}",
                surface.names()
            );
        }
    }

    /// The rule, applied to every surface, rather than a frozen list.
    #[test]
    fn the_core_set_covers_every_surface_and_stays_smaller_than_the_whole_set() {
        for deep in [false, true] {
            for bot in [false, true] {
                for agent in [false, true] {
                    let availability = ToolAvailability {
                        eggsearch_ready: true,
                        knowledge_brief_ready: true,
                        deep_requested: deep,
                        subagent_enabled: true,
                        memory_allowed: true,
                        schedule_task_allowed: true,
                        notify_owner_allowed: true,
                        attachments_listable: true,
                        attachments_readable: true,
                        coding_allowed: true,
                        workspace_present: true,
                        bot_identity: bot,
                        plugins_allowed: true,
                        mcp_allowed: true,
                        browser_ready: true,
                        agent_identity: agent,
                        agent_depth: 1,
                        delegation_allowed: agent,
                        ..Default::default()
                    };
                    let set = ToolSet::resolve(&availability, &ToolSettings::default());
                    let core = set.core_wires();
                    assert!(
                        core.contains("tool_search"),
                        "every surface advertises the discovery tool"
                    );
                    assert!(
                        core.len() < set.enabled_ids().len(),
                        "progressive exposure must leave something to discover"
                    );
                    // Decision 2 names search and fetch as discoverable, and
                    // decision 7 requires the surfaces with no owner in the loop
                    // to reach their retrieval without a discovery round. The
                    // difference between the two is the surface, not the tool.
                    let surface = availability.surfaces();
                    if surface.names() == vec!["chat"] {
                        assert!(!core.contains("web_search"), "a chat discovers search");
                        assert!(!core.contains("fetch"), "a chat discovers fetch");
                    } else {
                        for wire in ["web_search", "fetch"] {
                            assert!(
                                core.contains(wire),
                                "{wire} must be core on {:?}",
                                surface.names()
                            );
                        }
                    }
                    if bot {
                        assert!(core.contains("bot"), "a bot run needs its wake tools");
                    }
                    if agent {
                        // Decision 7: an attenuated run must be able to report,
                        // block, ask and be governed without a discovery round.
                        for wire in [
                            "agent_lifecycle",
                            "agent_messages",
                            "agent_capabilities",
                            "agent_budget",
                        ] {
                            assert!(
                                core.contains(wire),
                                "an agent run needs {wire} without a discovery"
                            );
                        }
                    }
                }
            }
        }
    }

    /// The mapping is the invariant, not the spelling.
    ///
    /// Every entry names exactly one wire and one action; an entry that is its
    /// own tool is its own wire; a merged wire has at least two actions; and the
    /// entries of one wire agree on their surface and capability, because a
    /// definition cannot promise two different authorization scopes.
    #[test]
    fn every_entry_maps_to_exactly_one_wire_and_action() {
        let mut pairs = std::collections::BTreeSet::new();
        for spec in CATALOG {
            assert!(!spec.wire.is_empty(), "{} has no wire", spec.id);
            assert!(
                pairs.insert((spec.wire, spec.action)),
                "{} duplicates a wire/action pair",
                spec.id
            );
            if spec.action.is_none() {
                assert_eq!(spec.wire, spec.id, "{} is not its own wire", spec.id);
            } else {
                assert_ne!(spec.wire, spec.id, "{} must not be its own wire", spec.id);
            }
            if spec.is_family() {
                assert!(
                    spec.action.is_none(),
                    "{} is a family with an action",
                    spec.id
                );
            }
        }

        let mut wires: std::collections::BTreeMap<&'static str, Vec<&'static ToolSpec>> =
            std::collections::BTreeMap::new();
        for spec in CATALOG {
            wires.entry(spec.wire).or_default().push(spec);
        }
        for (wire, entries) in &wires {
            let merged = entries.iter().any(|entry| entry.is_merged());
            if merged {
                assert!(entries.len() >= 2, "{wire} is merged with one entry");
                assert!(
                    entries.iter().all(|entry| entry.is_merged()),
                    "{wire} mixes merged and unmerged entries"
                );
            }
            // Surfaces are the authorization layer, so a wire that advertised
            // two of them would be a capability change in disguise. Resolution
            // still checks each entry's own mask, which is why a listed
            // exception is safe: the pair names the wire and the entry that
            // deliberately differs from its wire's first entry.
            //
            // Capability is not checked: it is a display label read only by
            // `ToolRow` (no grant, guard or handler reads it), so two actions
            // of one wire may honestly report Read and Network.
            const SURFACE_EXCEPTIONS: &[(&str, &str)] = &[
                ("agent_lifecycle", "manage_subagent"),
                ("agent_messages", "answer_agent"),
                // The `page` wire spans owner, scheduled, and bot surfaces.
                // read actions are widened to CHAT | SCHEDULED | BOT so a
                // refresh run can read the page it refreshes. The write
                // writes allow CHAT | BOT and the proposal action is
                // CHAT | SCHEDULED, so each entry keeps its own mask and the
                // wire advertises exactly the actions that surface allows.
                ("page", "page_create"),
                ("page", "page_append"),
                ("page", "page_replace_section"),
                ("page", "page_attach"),
                ("page", "page_check_item"),
                ("page", "page_propose_revision"),
            ];
            let surfaces = entries[0].surfaces;
            for entry in entries {
                if !SURFACE_EXCEPTIONS.contains(&(wire, entry.id)) {
                    assert_eq!(
                        entry.surfaces, surfaces,
                        "{wire}/{} changes the surface",
                        entry.id
                    );
                }
            }
        }

        // The count claim, as a measurement rather than a name list: of the 33
        // entries it counted, 30 merge into 7 wire tools; `manage_agent`,
        // `manage_subagent` and `bot_check` stay their own tools for the
        // conflicts the split list records. A name list here would be the earlier
        // snapshot over again; the counts are what a merge has to preserve.
        let merged_entries = CATALOG.iter().filter(|spec| spec.is_merged()).count();
        let merged_wires = wires
            .values()
            .filter(|entries| entries.iter().any(|entry| entry.is_merged()))
            .count();
        // Added `page_check_item`, the eighth action of the page
        // wire, so the merged count is one higher than the snapshot above.
        assert_eq!(merged_entries, 38);
        assert_eq!(merged_wires, 8);
        assert_eq!(merged_entries - merged_wires, 30);
    }

    #[test]
    fn concurrent_read_allowlist_is_closed_and_budgeted() {
        let concurrent = CATALOG
            .iter()
            .filter(|spec| spec.execution == ToolExecution::ConcurrentRead)
            .map(|spec| spec.id)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            concurrent,
            [
                "web_search",
                "knowledge_brief",
                "memory_search",
                "list_attachments"
            ]
            .into_iter()
            .collect()
        );
        for spec in CATALOG {
            if spec.execution == ToolExecution::ConcurrentRead {
                assert_ne!(
                    spec.budget,
                    ToolBudgetClass::None,
                    "{} lacks a budget class",
                    spec.id
                );
            }
        }
        for id in [
            "fetch",
            "search_attachments",
            "read_attachment",
            "workspace_list",
            "workspace_read",
            "workspace_search",
            "bot_check",
        ] {
            assert_eq!(
                entry(id).unwrap().execution,
                ToolExecution::Exclusive,
                "{id}"
            );
        }
    }

    #[test]
    fn a_family_entry_owns_its_prefix_and_nothing_else() {
        let plugin = family_for("plugin__echo").expect("plugin family");
        assert_eq!(plugin.id, "plugin");
        assert!(plugin.is_family());
        let mcp = family_for("mcp__calendar_list").expect("mcp family");
        assert_eq!(mcp.id, "mcp");
        assert!(
            family_for("plugin__").is_none(),
            "a bare prefix is not a tool"
        );
        assert!(family_for("not_a_tool").is_none());
    }

    #[test]
    fn setting_ids_are_a_closed_shape() {
        assert!(valid_setting_id("write_document"));
        assert!(valid_setting_id("mcp"));
        assert!(!valid_setting_id(""));
        assert!(!valid_setting_id("Write_Document"));
        assert!(!valid_setting_id("write-document"));
        assert!(!valid_setting_id("write.document"));
        // The shape is not the catalog: `plugin__echo` is well-shaped but no
        // entry owns it, so the server refuses it while the store accepts it.
        assert!(valid_setting_id("plugin__echo"));
        assert!(entry("plugin__echo").is_none());
        assert!(!valid_setting_id(&"a".repeat(65)));
        assert!(valid_setting_id(&"a".repeat(64)));
    }

    #[test]
    fn surfaces_follow_the_run_shape() {
        let ordinary = ToolAvailability::default();
        assert_eq!(ordinary.surfaces().names(), vec!["chat"]);
        let scheduled = ToolAvailability {
            scheduled: true,
            ..Default::default()
        };
        assert_eq!(scheduled.surfaces().names(), vec!["scheduled"]);
        let bot = ToolAvailability {
            bot_identity: true,
            ..Default::default()
        };
        assert_eq!(bot.surfaces().names(), vec!["chat", "bot"]);
        let deep_bot = ToolAvailability {
            deep_requested: true,
            scheduled: true,
            bot_identity: true,
            ..Default::default()
        };
        assert_eq!(deep_bot.surfaces().names(), vec!["bot", "deep_research"]);
    }

    #[test]
    fn memory_management_is_limited_to_direct_owner_chats() {
        let spec = entry("memory_manage").unwrap();
        let owner = ToolAvailability {
            memory_allowed: true,
            ..Default::default()
        };
        assert_eq!(spec.hard_refusal(&owner), None);
        for (facts, expected_refusal) in [
            (
                ToolAvailability {
                    bot_identity: true,
                    memory_allowed: true,
                    ..Default::default()
                },
                "owner_chat_unavailable",
            ),
            (
                ToolAvailability {
                    agent_identity: true,
                    memory_allowed: true,
                    ..Default::default()
                },
                "surface_unavailable",
            ),
            (
                ToolAvailability {
                    scheduled: true,
                    memory_allowed: true,
                    ..Default::default()
                },
                "surface_unavailable",
            ),
            (
                ToolAvailability {
                    deep_requested: true,
                    memory_allowed: true,
                    ..Default::default()
                },
                "surface_unavailable",
            ),
        ] {
            assert_eq!(spec.hard_refusal(&facts), Some(expected_refusal));
        }
    }

    #[test]
    fn page_proposals_are_scoped_to_page_chats_and_refresh_runs() {
        let proposal = entry("page_propose_revision").unwrap();
        assert_eq!(proposal.surfaces.names(), vec!["chat", "scheduled"]);

        let owner_chat = ToolAvailability::default();
        assert!(
            !ToolSet::resolve(&owner_chat, &ToolSettings::default())
                .contains("page_propose_revision")
        );

        let page_chat = ToolAvailability {
            page_chat: true,
            ..ToolAvailability::default()
        };
        assert!(
            ToolSet::resolve(&page_chat, &ToolSettings::default())
                .contains("page_propose_revision")
        );

        let refresh = ToolAvailability {
            scheduled: true,
            page_refresh: true,
            ..ToolAvailability::default()
        };
        assert!(
            ToolSet::resolve(&refresh, &ToolSettings::default()).contains("page_propose_revision")
        );

        let ordinary_scheduled = ToolAvailability {
            scheduled: true,
            ..ToolAvailability::default()
        };
        assert!(
            !ToolSet::resolve(&ordinary_scheduled, &ToolSettings::default())
                .contains("page_propose_revision")
        );

        for facts in [
            ToolAvailability {
                agent_identity: true,
                page_chat: true,
                ..ToolAvailability::default()
            },
            ToolAvailability {
                deep_requested: true,
                page_chat: true,
                ..ToolAvailability::default()
            },
        ] {
            assert_eq!(proposal.hard_refusal(&facts), Some("surface_unavailable"));
        }
    }

    #[test]
    fn page_tools_allow_bot_wakes_without_widening_owner_chat_requirements() {
        let bot = ToolAvailability {
            bot_identity: true,
            memory_allowed: true,
            ..Default::default()
        };
        for id in [
            "page_search",
            "page_read",
            "page_create",
            "page_append",
            "page_replace_section",
            "page_attach",
            "page_check_item",
        ] {
            assert_eq!(entry(id).unwrap().hard_refusal(&bot), None, "{id}");
            assert!(
                ToolSet::resolve(&bot, &ToolSettings::default()).contains(id),
                "{id}"
            );
        }
        assert_eq!(
            entry("memory_manage").unwrap().hard_refusal(&bot),
            Some("owner_chat_unavailable"),
            "OwnerChat remains an identity restriction even when CHAT intersects the bot surface"
        );
        let agent = ToolAvailability {
            agent_identity: true,
            ..Default::default()
        };
        for id in ["page_read", "page_create", "page_check_item"] {
            assert_eq!(
                entry(id).unwrap().hard_refusal(&agent),
                Some("surface_unavailable"),
                "{id} stays unavailable to agents"
            );
        }
    }

    #[test]
    fn a_surface_refusal_wins_before_a_requirement() {
        let facts = ToolAvailability {
            bot_identity: true,
            ..Default::default()
        };
        let write_document = entry("write_document").unwrap();
        assert_eq!(write_document.hard_refusal(&facts), None);
        // Bot tools are structurally absent from an ordinary chat.
        let set_bot_name = entry("set_bot_name").unwrap();
        assert_eq!(
            set_bot_name.hard_refusal(&ToolAvailability::default()),
            Some("surface_unavailable")
        );
        assert_eq!(set_bot_name.hard_refusal(&facts), None);
    }
}
