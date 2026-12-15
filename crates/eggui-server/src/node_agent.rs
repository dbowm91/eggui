//! H012: the node agent and the node-side ownership check.
//!
//! ADR-0045 gives every content node a row in the shared control plane, a
//! heartbeat that says it is alive, and a check that refuses a request for an
//! account the node does not own. The check is defence in depth: the router
//! routes by placement, so a request that reaches the wrong node is a
//! routing bug, and refusing it before the account database is opened is
//! what keeps one account from having two writers.

use std::{sync::Arc, time::Duration};

use eggui_control::{ControlError, ControlStore, Node};

/// The interval between two heartbeats.
pub const HEARTBEAT_INTERVAL_MS: i64 = 15_000;

/// Who this process is, as the control plane records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeIdentity {
    /// The node's stable id. Every placement names it.
    pub node_id: String,
    /// The address other nodes and routers reach this node on.
    pub endpoint: String,
    /// The release this process runs, so an operator can see the versions in
    /// a cluster.
    pub release: String,
}

impl NodeIdentity {
    /// Build an identity.
    pub fn new(
        node_id: impl Into<String>,
        endpoint: impl Into<String>,
        release: impl Into<String>,
    ) -> Self {
        Self {
            node_id: node_id.into(),
            endpoint: endpoint.into(),
            release: release.into(),
        }
    }
}

/// What this node is holding right now.
///
/// The router reads the node's row to decide whether the node is full, so
/// the usage has to be reported rather than guessed.
pub trait CapacityReporter: Send + Sync {
    /// The account runtimes this node has open.
    fn open_runtimes(&self) -> i64;
    /// The SSE streams this node is holding.
    fn active_streams(&self) -> i64;
}

/// A capacity reporter that always reports zero.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct NoCapacity;

#[cfg(test)]
impl CapacityReporter for NoCapacity {
    fn open_runtimes(&self) -> i64 {
        0
    }

    fn active_streams(&self) -> i64 {
        0
    }
}

/// Why the node refused to serve an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnershipRefusal {
    /// The account has no placement, so no node owns it.
    NotPlaced,
    /// The account is placed on another node.
    WrongNode {
        /// The node that owns the account.
        owning_node: String,
    },
    /// The account is moving and its bytes are in flight.
    Moving,
    /// The owning node is unreachable.
    Unreachable,
    /// The request carried a placement generation the node does not hold.
    StaleGeneration {
        /// The generation the node holds.
        current: i64,
    },
}

impl OwnershipRefusal {
    /// The named error code the refusal answers with.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotPlaced => "wrong_node",
            Self::WrongNode { .. } => "wrong_node",
            Self::Moving => "account_moving",
            Self::Unreachable => "account_unavailable",
            Self::StaleGeneration { .. } => "stale_placement",
        }
    }

    /// The status the refusal answers with.
    pub fn status(&self) -> axum::http::StatusCode {
        use axum::http::StatusCode;
        match self {
            Self::Moving | Self::Unreachable => StatusCode::SERVICE_UNAVAILABLE,
            Self::NotPlaced | Self::WrongNode { .. } | Self::StaleGeneration { .. } => {
                StatusCode::CONFLICT
            }
        }
    }
}

/// The node's presence in the shared control plane.
///
/// The agent registers the node, keeps its heartbeat fresh, and drains the
/// node when the process is asked to stop.
#[derive(Clone)]
pub struct NodeAgent {
    control: Arc<ControlStore>,
    identity: NodeIdentity,
    capacity: Arc<dyn CapacityReporter>,
    capacity_runtimes: i64,
    capacity_streams: i64,
}

impl NodeAgent {
    /// Build an agent for one node.
    pub fn new(
        control: Arc<ControlStore>,
        identity: NodeIdentity,
        capacity: Arc<dyn CapacityReporter>,
        capacity_runtimes: i64,
        capacity_streams: i64,
    ) -> Self {
        Self {
            control,
            identity,
            capacity,
            capacity_runtimes,
            capacity_streams,
        }
    }

    /// The node's identity.
    pub fn identity(&self) -> &NodeIdentity {
        &self.identity
    }

    /// Register the node and return the generation it now holds.
    ///
    /// A restart increments the generation, so a lease held by the previous
    /// process of the same node cannot be mistaken for one held now. This is
    /// called once per process start; calling it twice in one process bumps
    /// the generation twice.
    pub async fn register(&self) -> Result<i64, ControlError> {
        let generation = match self.control.node_by_id(&self.identity.node_id).await? {
            Some(existing) => existing.generation.checked_add(1).ok_or_else(|| {
                ControlError(format!(
                    "node generation overflow for {}",
                    self.identity.node_id
                ))
            })?,
            None => 1,
        };

        self.control
            .register_node(&Node {
                node_id: self.identity.node_id.clone(),
                endpoint: self.identity.endpoint.clone(),
                node_role: "content".into(),
                generation,
                capacity_runtimes: self.capacity_runtimes,
                capacity_streams: self.capacity_streams,
                open_runtimes: 0,
                active_streams: 0,
                state: "ready".into(),
                heartbeat_at_ms: eggui_control::now_ms(),
                release: self.identity.release.clone(),
            })
            .await?;
        Ok(generation)
    }

    /// Keep the heartbeat fresh until the token is cancelled.
    ///
    /// The agent is borrowed and cloned into the task, so the caller keeps
    /// the agent and can still drain the node when the process stops.
    pub fn spawn_heartbeat(
        &self,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        let agent = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_millis(HEARTBEAT_INTERVAL_MS as u64)) => {}
                }

                let result = tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => break,
                    result = agent.report_heartbeat() => result,
                };
                if let Err(error) = result {
                    tracing::error!(
                        node_id = %agent.identity.node_id,
                        %error,
                        "failed to write node heartbeat"
                    );
                }
            }
        })
    }

    /// Stop accepting new accounts and report the node as draining.
    pub async fn drain(&self) -> Result<(), ControlError> {
        self.control
            .set_node_state(&self.identity.node_id, "draining", eggui_control::now_ms())
            .await?;
        Ok(())
    }

    async fn report_heartbeat(&self) -> Result<bool, ControlError> {
        self.control
            .heartbeat_node(
                &self.identity.node_id,
                eggui_control::now_ms(),
                self.capacity.open_runtimes(),
                self.capacity.active_streams(),
            )
            .await
    }
}

/// The node-side ownership check.
///
/// A request reaches the owning node or it is refused. The check runs
/// before the account database is opened, so a misrouted request never
/// opens a database it must not write to.
#[derive(Clone)]
pub struct PlacementGuard {
    control: Arc<ControlStore>,
    node_id: String,
}

impl PlacementGuard {
    /// Build a guard for one node.
    pub fn new(control: Arc<ControlStore>, node_id: impl Into<String>) -> Self {
        Self {
            control,
            node_id: node_id.into(),
        }
    }

    /// The node this guard protects.
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Refuse the request unless this node owns the account.
    ///
    /// expected_generation is the generation the router forwarded, when it
    /// forwarded one. A mismatch means the router is working from a stale
    /// placement and the request is refused rather than served.
    pub async fn check(
        &self,
        account_id: &str,
        expected_generation: Option<i64>,
    ) -> Result<(), OwnershipRefusal> {
        let placement = self
            .control
            .placement_for(account_id)
            .await
            .map_err(|_| OwnershipRefusal::Unreachable)?
            .ok_or(OwnershipRefusal::NotPlaced)?;

        match placement.state.as_str() {
            "moving" => return Err(OwnershipRefusal::Moving),
            "unreachable" => return Err(OwnershipRefusal::Unreachable),
            _ => {}
        }
        if placement.node_id != self.node_id {
            return Err(OwnershipRefusal::WrongNode {
                owning_node: placement.node_id,
            });
        }
        if let Some(expected) = expected_generation
            && expected != placement.generation
        {
            return Err(OwnershipRefusal::StaleGeneration {
                current: placement.generation,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Arc, time::Duration};

    struct FixedCapacity {
        open_runtimes: i64,
        active_streams: i64,
    }

    impl CapacityReporter for FixedCapacity {
        fn open_runtimes(&self) -> i64 {
            self.open_runtimes
        }

        fn active_streams(&self) -> i64 {
            self.active_streams
        }
    }

    async fn control_store() -> (Arc<ControlStore>, tempfile::TempDir) {
        let directory = tempfile::tempdir().expect("create a temporary control directory");
        let control = ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .expect("open the control store");
        (Arc::new(control), directory)
    }

    fn agent(control: Arc<ControlStore>, capacity: Arc<dyn CapacityReporter>) -> NodeAgent {
        NodeAgent::new(
            control,
            NodeIdentity::new("node-a", "http://127.0.0.1:8080", "test-release"),
            capacity,
            32,
            16,
        )
    }

    fn account(account_id: &str) -> eggui_control::Account {
        let now = eggui_control::now_ms();
        eggui_control::Account {
            id: account_id.to_owned(),
            username: account_id.to_owned(),
            display_name: account_id.to_owned(),
            password_hash: "test-password-hash".into(),
            role: "admin".into(),
            role_id: "admin".into(),
            state: "active".into(),
            data_root: String::new(),
            disabled_at_ms: None,
            must_change_password: true,
            created_at_ms: now,
            updated_at_ms: now,
            last_login_at_ms: None,
        }
    }

    async fn place_account(control: &ControlStore, account_id: &str, node_id: &str) {
        control
            .insert_account(&account(account_id))
            .await
            .expect("insert the account");
        // H012: the control store refuses a placement on a node it has never
        // seen, so the fixture registers the node before it places on it.
        if control
            .node_by_id(node_id)
            .await
            .expect("read the node")
            .is_none()
        {
            control
                .register_node(&eggui_control::Node {
                    node_id: node_id.to_owned(),
                    endpoint: "http://127.0.0.1:8080".to_owned(),
                    node_role: "content".to_owned(),
                    generation: 1,
                    capacity_runtimes: 32,
                    capacity_streams: 16,
                    open_runtimes: 0,
                    active_streams: 0,
                    state: "ready".to_owned(),
                    heartbeat_at_ms: eggui_control::now_ms(),
                    release: "test".to_owned(),
                })
                .await
                .expect("register the node");
        }
        control
            .place_account(account_id, node_id, None, eggui_control::now_ms())
            .await
            .expect("place the account");
    }

    #[tokio::test]
    async fn registration_starts_at_generation_one_and_bumps_on_restart() {
        let (control, _directory) = control_store().await;
        let agent = agent(control.clone(), Arc::new(NoCapacity));

        assert_eq!(agent.register().await.unwrap(), 1);
        let row = control
            .node_by_id("node-a")
            .await
            .unwrap()
            .expect("registered node row");
        assert_eq!(row.generation, 1);
        assert_eq!(row.node_role, "content");
        assert_eq!(row.state, "ready");

        assert_eq!(agent.register().await.unwrap(), 2);
        let row = control
            .node_by_id("node-a")
            .await
            .unwrap()
            .expect("updated node row");
        assert_eq!(row.generation, 2);
    }

    #[tokio::test]
    async fn heartbeat_updates_usage_and_preserves_registered_capacity() {
        let (control, _directory) = control_store().await;
        let capacity = Arc::new(FixedCapacity {
            open_runtimes: 5,
            active_streams: 9,
        });
        let agent = agent(control.clone(), capacity);
        agent.register().await.unwrap();
        assert!(control.heartbeat_node("node-a", 1, 0, 0).await.unwrap());

        let before = control.node_by_id("node-a").await.unwrap().unwrap();
        assert!(agent.report_heartbeat().await.unwrap());
        let after = control.node_by_id("node-a").await.unwrap().unwrap();

        assert!(after.heartbeat_at_ms > before.heartbeat_at_ms);
        assert_eq!(after.open_runtimes, 5);
        assert_eq!(after.active_streams, 9);
        assert_eq!(after.capacity_runtimes, 32);
        assert_eq!(after.capacity_streams, 16);
    }

    #[tokio::test]
    async fn drain_marks_the_node_draining() {
        let (control, _directory) = control_store().await;
        let agent = agent(control.clone(), Arc::new(NoCapacity));
        agent.register().await.unwrap();

        agent.drain().await.unwrap();

        let row = control.node_by_id("node-a").await.unwrap().unwrap();
        assert_eq!(row.state, "draining");
    }

    #[tokio::test]
    async fn guard_accepts_an_account_placed_here_and_ready() {
        let (control, _directory) = control_store().await;
        place_account(&control, "account-ready", "node-a").await;
        let guard = PlacementGuard::new(control, "node-a");

        assert_eq!(guard.check("account-ready", None).await, Ok(()));
    }

    #[tokio::test]
    async fn guard_refuses_missing_wrong_node_moving_and_unreachable_placements() {
        let (control, _directory) = control_store().await;
        place_account(&control, "account-other", "node-b").await;
        place_account(&control, "account-moving", "node-a").await;
        place_account(&control, "account-unreachable", "node-a").await;
        control
            .set_placement_state("account-moving", "moving", eggui_control::now_ms())
            .await
            .unwrap();
        control
            .set_placement_state(
                "account-unreachable",
                "unreachable",
                eggui_control::now_ms(),
            )
            .await
            .unwrap();
        let guard = PlacementGuard::new(control, "node-a");

        assert_eq!(
            guard.check("account-not-placed", None).await,
            Err(OwnershipRefusal::NotPlaced)
        );
        assert_eq!(
            guard.check("account-other", None).await,
            Err(OwnershipRefusal::WrongNode {
                owning_node: "node-b".into()
            })
        );
        assert_eq!(
            guard.check("account-moving", None).await,
            Err(OwnershipRefusal::Moving)
        );
        assert_eq!(
            guard.check("account-unreachable", None).await,
            Err(OwnershipRefusal::Unreachable)
        );
    }

    #[tokio::test]
    async fn guard_refuses_a_stale_generation_and_accepts_the_current_one() {
        let (control, _directory) = control_store().await;
        place_account(&control, "account-generation", "node-a").await;
        let current = control
            .place_account(
                "account-generation",
                "node-a",
                Some(1),
                eggui_control::now_ms(),
            )
            .await
            .unwrap();
        assert_eq!(current.generation, 2);
        let guard = PlacementGuard::new(control, "node-a");

        assert_eq!(
            guard.check("account-generation", Some(1)).await,
            Err(OwnershipRefusal::StaleGeneration { current: 2 })
        );
        assert_eq!(guard.check("account-generation", Some(2)).await, Ok(()));
    }

    #[tokio::test]
    async fn heartbeat_task_stops_when_cancelled() {
        let (control, _directory) = control_store().await;
        let agent = agent(control, Arc::new(NoCapacity));
        let shutdown = tokio_util::sync::CancellationToken::new();
        let task = agent.spawn_heartbeat(shutdown.clone());
        tokio::task::yield_now().await;

        shutdown.cancel();

        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("heartbeat task stops promptly after cancellation")
            .expect("heartbeat task joins cleanly");
    }
}
