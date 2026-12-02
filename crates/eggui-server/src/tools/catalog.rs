//! Tools M001: the code-defined catalog of provider-facing tools.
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
    /// The Eggsearch server advertised `knowledge_brief` (Integration M017).
    /// A 0.4.4 server and a preset that hides the tool both fail here.
    KnowledgeBriefReady,
    /// The run's memory policy allows memory operations.
    MemoryPolicy,
    /// This is a direct owner chat, not a bot, agent, scheduled, or deep run.
    OwnerChat,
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
    /// At least one MCP tool is approved and the client is present
    /// (Integration M015). A settings change is applied to the next run.
    McpApproved,
    /// The browser master switch is on and an installed browser is present
    /// (Integration M014). Computed by the server; the catalog is the only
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
            Self::OwnerChat => "Memory changes are available only in direct owner chats.",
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
    /// Integration M017: the Eggsearch client is present, web search is on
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
    /// A live coding workspace belongs to this conversation.
    pub workspace_present: bool,
    /// The run belongs to a bot (ADR-0020 grants are applied here).
    pub bot_identity: bool,
    pub scheduled: bool,
    pub plugins_allowed: bool,
    /// Integration M015: the MCP host is attached, the kill switch is on and at
    /// least one tool is approved. Per-conversation consent and bot grants are
    /// enforced at dispatch, not here, so a refusal can name the exact reason.
    pub mcp_allowed: bool,
    /// Integration M014: the `browser_enabled` master switch is on and one of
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

/// Whether the milestone that builds a tool has landed. A pending tool is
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

/// One catalog entry. `id` is the tool name, except for a family whose tools
/// are discovered at run time (`plugin__*`, `mcp__*`). The nine browser tools
/// are a closed surface, so each is its own entry.
#[derive(Debug)]
pub struct ToolSpec {
    pub id: &'static str,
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
}

impl ToolSpec {
    pub const fn is_family(&self) -> bool {
        self.family_prefix.is_some()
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

/// The catalog. Order is the definition order a provider sees.
pub const CATALOG: &[ToolSpec] = &[
    ToolSpec {
        id: "web_search",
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
    },
    ToolSpec {
        id: "web_fetch",
        name: "Web fetch",
        description: "Read one to five URLs from this run's search results.",
        category: ToolCategory::Search,
        capability: CapabilityClass::Network,
        surfaces: SurfaceMask::ALL,
        default_enabled: true,
        requirements: &[Requirement::SearchReady],
        managed_by: Some("web_search_enabled"),
        family_prefix: None,
        execution: ToolExecution::Exclusive,
        budget: ToolBudgetClass::Fetches,
    },
    ToolSpec {
        id: "knowledge_brief",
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
    },
    ToolSpec {
        id: "research",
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
    },
    ToolSpec {
        id: "memory_search",
        name: "Memory search",
        description: "Search the project and global memory that applies to this chat.",
        category: ToolCategory::Memory,
        capability: CapabilityClass::Read,
        surfaces: CHAT_OR_LATER,
        default_enabled: true,
        requirements: &[Requirement::MemoryPolicy],
        managed_by: Some("memory_enabled"),
        family_prefix: None,
        execution: ToolExecution::ConcurrentRead,
        budget: ToolBudgetClass::MemorySearches,
    },
    ToolSpec {
        id: "memory_manage",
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
    },
    ToolSpec {
        id: "schedule_task",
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
    },
    ToolSpec {
        id: "ask_question",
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
    },
    ToolSpec {
        id: "notify_owner",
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
    },
    ToolSpec {
        id: "list_attachments",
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
    },
    ToolSpec {
        id: "search_attachments",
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
    },
    ToolSpec {
        id: "read_attachment",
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
    },
    ToolSpec {
        id: "write_document",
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
    },
    ToolSpec {
        id: "edit_document",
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
    },
    ToolSpec {
        id: "build_software",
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
    },
    ToolSpec {
        id: "workspace_list",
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
    },
    ToolSpec {
        id: "workspace_read",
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
    },
    ToolSpec {
        id: "workspace_write",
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
    },
    ToolSpec {
        id: "workspace_edit",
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
    },
    ToolSpec {
        id: "workspace_search",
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
    },
    ToolSpec {
        id: "workspace_exec",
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
    },
    ToolSpec {
        id: "set_bot_name",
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
    },
    ToolSpec {
        id: "bot_schedule_wake",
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
    },
    ToolSpec {
        id: "set_bot_continuity",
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
    },
    ToolSpec {
        id: "bot_check",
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
    },
    ToolSpec {
        id: "memory_propose",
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
    },
    ToolSpec {
        id: "memory_harness_log",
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
    },
    ToolSpec {
        id: "delegate_agent",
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
    },
    ToolSpec {
        id: "ask_parent",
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
    },
    ToolSpec {
        id: "answer_agent",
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
    },
    ToolSpec {
        id: "report_parent",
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
    },
    ToolSpec {
        id: "request_capability",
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
    },
    ToolSpec {
        id: "grant_capability",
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
    },
    ToolSpec {
        id: "revoke_capability",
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
    },
    ToolSpec {
        id: "resolve_capability_request",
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
    },
    ToolSpec {
        id: "memory_remember",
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
    },
    ToolSpec {
        id: "request_budget",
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
    },
    ToolSpec {
        id: "request_slots",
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
    },
    ToolSpec {
        id: "manage_agent",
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
    },
    ToolSpec {
        id: "manage_subagent",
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
    },
    ToolSpec {
        id: "task_verify",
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
    },
    ToolSpec {
        id: "read_task_result",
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
    },
    ToolSpec {
        id: "plugin",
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
    },
    ToolSpec {
        id: "browser_navigate",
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
    },
    ToolSpec {
        id: "browser_back",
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
    },
    ToolSpec {
        id: "browser_snapshot",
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
    },
    ToolSpec {
        id: "browser_click",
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
    },
    ToolSpec {
        id: "browser_type",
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
    },
    ToolSpec {
        id: "browser_press",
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
    },
    ToolSpec {
        id: "browser_wait",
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
    },
    ToolSpec {
        id: "browser_screenshot",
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
    },
    ToolSpec {
        id: "browser_upload",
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
    },
    ToolSpec {
        id: "mcp",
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
    },
];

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
            "web_fetch",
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
