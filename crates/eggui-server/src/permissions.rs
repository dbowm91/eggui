//! Permission catalogue and complete HTTP route policy table.
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    ServerRead,
    ServerManage,
    AccountsRead,
    AccountsWrite,
    RolesRead,
    RolesWrite,
    SessionsRead,
    SessionsRevoke,
    AuditRead,
    ProvidersGlobalRead,
    ProvidersGlobalWrite,
    ProvidersGlobalUse,
    ChatUse,
    MemoryUse,
    BotsUse,
    AgentsUse,
    CodingUse,
    SpaceUse,
    LibraryUse,
    SchedulesUse,
    McpUse,
    ToolsConfigure,
}
impl Permission {
    pub const ALL: [Self; 22] = [
        Self::ServerRead,
        Self::ServerManage,
        Self::AccountsRead,
        Self::AccountsWrite,
        Self::RolesRead,
        Self::RolesWrite,
        Self::SessionsRead,
        Self::SessionsRevoke,
        Self::AuditRead,
        Self::ProvidersGlobalRead,
        Self::ProvidersGlobalWrite,
        Self::ProvidersGlobalUse,
        Self::ChatUse,
        Self::MemoryUse,
        Self::BotsUse,
        Self::AgentsUse,
        Self::CodingUse,
        Self::SpaceUse,
        Self::LibraryUse,
        Self::SchedulesUse,
        Self::McpUse,
        Self::ToolsConfigure,
    ];
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ServerRead => "server.read",
            Self::ServerManage => "server.manage",
            Self::AccountsRead => "accounts.read",
            Self::AccountsWrite => "accounts.write",
            Self::RolesRead => "roles.read",
            Self::RolesWrite => "roles.write",
            Self::SessionsRead => "sessions.read",
            Self::SessionsRevoke => "sessions.revoke",
            Self::AuditRead => "audit.read",
            Self::ProvidersGlobalRead => "providers.global.read",
            Self::ProvidersGlobalWrite => "providers.global.write",
            Self::ProvidersGlobalUse => "providers.global.use",
            Self::ChatUse => "chat.use",
            Self::MemoryUse => "memory.use",
            Self::BotsUse => "bots.use",
            Self::AgentsUse => "agents.use",
            Self::CodingUse => "coding.use",
            Self::SpaceUse => "space.use",
            Self::LibraryUse => "library.use",
            Self::SchedulesUse => "schedules.use",
            Self::McpUse => "mcp.use",
            Self::ToolsConfigure => "tools.configure",
        }
    }
}
impl FromStr for Permission {
    type Err = ();
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str() == value)
            .ok_or(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Public,
    Session,
    Permission(Permission),
}
#[derive(Clone, Copy)]
struct RouteRule {
    method: Option<&'static str>,
    prefix: &'static str,
    policy: Policy,
}
const fn need(p: Permission) -> Policy {
    Policy::Permission(p)
}

// Prefixes are explicit resource-family declarations; admin methods refine to distinct permissions.
const ROUTE_POLICY_TABLE: &[RouteRule] = &[
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/healthz",
        policy: Policy::Public,
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/readyz",
        policy: Policy::Public,
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/auth/login",
        policy: Policy::Public,
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/auth/logout",
        policy: Policy::Public,
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/auth/me",
        policy: Policy::Session,
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/auth/password",
        policy: Policy::Session,
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/providers",
        policy: need(Permission::ProvidersGlobalRead),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/quotas/",
        policy: need(Permission::ProvidersGlobalRead),
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/admin/providers",
        policy: need(Permission::ProvidersGlobalWrite),
    },
    RouteRule {
        method: Some("PUT"),
        prefix: "/api/v1/admin/providers/",
        policy: need(Permission::ProvidersGlobalWrite),
    },
    RouteRule {
        method: Some("PATCH"),
        prefix: "/api/v1/admin/providers/",
        policy: need(Permission::ProvidersGlobalWrite),
    },
    RouteRule {
        method: Some("DELETE"),
        prefix: "/api/v1/admin/providers/",
        policy: need(Permission::ProvidersGlobalWrite),
    },
    RouteRule {
        method: Some("PUT"),
        prefix: "/api/v1/admin/quotas/",
        policy: need(Permission::ProvidersGlobalWrite),
    },
    // The placement surface. Reading the topology is a server
    // read; changing it is a server management.
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/nodes",
        policy: need(Permission::ServerRead),
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/admin/nodes/",
        policy: need(Permission::ServerManage),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/placements",
        policy: need(Permission::ServerRead),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/backups",
        policy: need(Permission::ServerRead),
    },
    // The durable work queue. Reading the queue and its depth is a
    // server read; retrying or cancelling an item is a server management.
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/work-items",
        policy: need(Permission::ServerRead),
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/admin/work-items/",
        policy: need(Permission::ServerManage),
    },
    RouteRule {
        method: Some("DELETE"),
        prefix: "/api/v1/admin/work-items/",
        policy: need(Permission::ServerManage),
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/admin/accounts/",
        policy: need(Permission::ServerManage),
    },
    // The per-account backup interval. Reading it is a server read
    // and setting it is a server management, like the freshness report it
    // sits beside. These rules come before the account rules below,
    // because the prefix "/api/v1/admin/accounts" would otherwise answer
    // this route first.
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/accounts/",
        policy: need(Permission::ServerRead),
    },
    RouteRule {
        method: Some("PUT"),
        prefix: "/api/v1/admin/accounts/",
        policy: need(Permission::ServerManage),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/accounts",
        policy: need(Permission::AccountsRead),
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/admin/accounts",
        policy: need(Permission::AccountsWrite),
    },
    RouteRule {
        method: Some("PATCH"),
        prefix: "/api/v1/admin/accounts/",
        policy: need(Permission::AccountsWrite),
    },
    RouteRule {
        method: Some("DELETE"),
        prefix: "/api/v1/admin/accounts/",
        policy: need(Permission::SessionsRevoke),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/roles",
        policy: need(Permission::RolesRead),
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/admin/roles",
        policy: need(Permission::RolesWrite),
    },
    RouteRule {
        method: Some("PATCH"),
        prefix: "/api/v1/admin/roles/",
        policy: need(Permission::RolesWrite),
    },
    RouteRule {
        method: Some("DELETE"),
        prefix: "/api/v1/admin/roles/",
        policy: need(Permission::RolesWrite),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/sessions",
        policy: need(Permission::SessionsRead),
    },
    RouteRule {
        method: Some("DELETE"),
        prefix: "/api/v1/admin/sessions/",
        policy: need(Permission::SessionsRevoke),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/audit",
        policy: need(Permission::AuditRead),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/metrics",
        policy: need(Permission::ServerRead),
    },
    RouteRule {
        method: Some("GET"),
        prefix: "/api/v1/admin/server",
        policy: need(Permission::ServerRead),
    },
    RouteRule {
        method: Some("PATCH"),
        prefix: "/api/v1/admin/server",
        policy: need(Permission::ServerManage),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/coding",
        policy: need(Permission::CodingUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/memories",
        policy: need(Permission::MemoryUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/memory",
        policy: need(Permission::MemoryUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/bots",
        policy: need(Permission::BotsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/agents",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/agent-memories",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/agent-notes",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/blackboard-entries",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/task-groups",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/task-items",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/work-items",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/owner-queue",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/playbooks",
        policy: need(Permission::AgentsUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/scheduled-tasks",
        policy: need(Permission::SchedulesUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/mcp",
        policy: need(Permission::McpUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/conversations",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/plugins",
        policy: need(Permission::ToolsConfigure),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/tools",
        policy: need(Permission::ToolsConfigure),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/browser",
        policy: need(Permission::ToolsConfigure),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/pages",
        policy: need(Permission::SpaceUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/library",
        policy: need(Permission::LibraryUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/attachments",
        policy: need(Permission::SpaceUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/search",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/folders",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/pets",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/connections",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/messages",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/questions",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/export",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/import",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/runs",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/notifications",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/settings",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: Some("POST"),
        prefix: "/api/v1/tts/speech",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/integrations",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/favicons",
        policy: need(Permission::ChatUse),
    },
    RouteRule {
        method: None,
        prefix: "/api/v1/images",
        policy: need(Permission::ChatUse),
    },
];
fn prefix_matches(prefix: &str, path: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|suffix| prefix.ends_with('/') || suffix.starts_with('/'))
}
/// None means that the route has no declared policy; completeness is tested at startup/test time.
pub fn policy_for(method: &str, path: &str) -> Option<Policy> {
    if path.ends_with("/mcp-consent") && prefix_matches("/api/v1/conversations/", path) {
        return Some(need(Permission::McpUse));
    }
    ROUTE_POLICY_TABLE
        .iter()
        .find(|rule| rule.method.is_none_or(|m| m == method) && prefix_matches(rule.prefix, path))
        .map(|rule| rule.policy)
}
/// The builtin administrator's permission set: every permission in the
/// catalogue. The control schema seeds the same list; the drift test below
/// keeps the two in step.
#[cfg(test)]
pub fn builtin_admin_permissions() -> Vec<String> {
    Permission::ALL
        .into_iter()
        .map(|p| p.as_str().to_owned())
        .collect()
}
/// The builtin user's permission set: the content permissions, without any
/// administration or provider grant.
#[cfg(test)]
pub fn builtin_user_permissions() -> Vec<String> {
    Permission::ALL
        .into_iter()
        .filter(|p| {
            matches!(
                p,
                Permission::ChatUse
                    | Permission::MemoryUse
                    | Permission::BotsUse
                    | Permission::AgentsUse
                    | Permission::CodingUse
                    | Permission::SpaceUse
                    | Permission::LibraryUse
                    | Permission::SchedulesUse
                    | Permission::McpUse
                    | Permission::ToolsConfigure
            )
        })
        .map(|p| p.as_str().to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_matrix_has_exact_builtins_and_rejects_unknown_names() {
        assert_eq!(Permission::ALL.len(), 22);
        assert!(
            Permission::ALL
                .iter()
                .all(|p| Permission::from_str(p.as_str()).is_ok())
        );
        assert!(Permission::from_str("accounts.root").is_err());
        let admin = builtin_admin_permissions();
        let user = builtin_user_permissions();
        assert_eq!(admin.len(), 22);
        assert_eq!(user.len(), 10);
        assert!(!user.contains(&"accounts.read".to_owned()));
        assert!(user.contains(&"chat.use".to_owned()));
    }
    #[test]
    fn the_backup_interval_route_is_admin_only() {
        // Reading an account's backup interval is a server read and
        // setting it is a server management, like the freshness report it
        // sits beside.
        assert_eq!(
            policy_for("GET", "/api/v1/admin/accounts/acct-a/backup-interval"),
            Some(need(Permission::ServerRead))
        );
        assert_eq!(
            policy_for("PUT", "/api/v1/admin/accounts/acct-a/backup-interval"),
            Some(need(Permission::ServerManage))
        );
        // The account list keeps the permission it always had.
        assert_eq!(
            policy_for("GET", "/api/v1/admin/accounts"),
            Some(need(Permission::AccountsRead))
        );
    }

    #[tokio::test]
    async fn the_seeded_builtin_roles_match_the_permission_catalogue() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let control = eggui_control::ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .expect("the control plane opens");
        let roles = control.list_roles().await.expect("the roles are listed");
        let admin = roles
            .iter()
            .find(|role| role.name == "admin")
            .expect("the admin role is seeded");
        let user = roles
            .iter()
            .find(|role| role.name == "user")
            .expect("the user role is seeded");
        let mut seeded_admin = admin.permissions.clone();
        seeded_admin.sort();
        let mut expected_admin = builtin_admin_permissions();
        expected_admin.sort();
        assert_eq!(seeded_admin, expected_admin);
        let mut seeded_user = user.permissions.clone();
        seeded_user.sort();
        let mut expected_user = builtin_user_permissions();
        expected_user.sort();
        assert_eq!(seeded_user, expected_user);
    }

    #[test]
    fn every_production_route_has_a_declared_policy() {
        let routes = crate::client_api_contract::production_routes();
        let mut undeclared = Vec::new();
        for (method, path) in &routes {
            if policy_for(method, path).is_none() {
                undeclared.push(format!("{method} {path}"));
            }
        }
        assert!(
            undeclared.is_empty(),
            "undeclared production routes: {undeclared:?}"
        );
    }
}
