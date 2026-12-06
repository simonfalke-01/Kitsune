//! Dynamic challenge instance lifecycle rules.

use serde::{Deserialize, Serialize};

use crate::{DomainError, DomainResult};

/// Maximum UTF-8 bytes returned in one runtime log snapshot.
pub const RUNTIME_LOG_BYTES: usize = 32 * 1024;
/// Maximum number of gateway checks leased to a runtime agent at once.
pub const RUNTIME_HEALTH_BATCH: usize = 16;
/// Age in seconds at which a runtime agent's last heartbeat counts as offline.
pub const RUNTIME_AGENT_OFFLINE_AFTER: i64 = 45;

/// Agent names are optional operator labels carried in diagnostics.
#[must_use]
pub fn valid_runtime_agent_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control)
}

/// Limit independently scheduled copies of one shared challenge.
pub const MAX_SHARED_REPLICAS: i16 = 16;

/// Runtime selected by the challenge manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Docker,
    Podman,
    Kubernetes,
    Nomad,
}

impl Provider {
    /// Stable persistence and API key.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::Podman => "podman",
            Self::Kubernetes => "kubernetes",
            Self::Nomad => "nomad",
        }
    }
}

/// Limits pinned with a release so admission can run without fetching Git.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimePool {
    pub id: String,
    pub provider: Provider,
    pub enabled: bool,
    pub max_active: u32,
    pub max_queued: u32,
    #[serde(default)]
    pub warm_capacity: u32,
}

/// An event operator's ceilings on admission and startup for a named pool.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimePoolLimits {
    pub max_active: u32,
    pub max_queued: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warm_capacity: Option<u32>,
}

/// Bounds on the capacity signal sent to a pool's infrastructure scaler.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeAutoscaleBounds {
    pub min_slots: u32,
    pub max_slots: u32,
}

/// Provider-independent lifecycle for a challenge instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceState {
    /// Accepted by Kitsune but not yet sent to a provider.
    Requested,
    /// Provider resources are being created.
    Provisioning,
    /// Connection and flag are ready for the competitor.
    Ready,
    /// The lease exists but its most recent health check failed.
    Unhealthy,
    /// Deprovisioning has begun and new connections are blocked.
    Stopping,
    /// Provider resources are gone.
    Deleted,
    /// Provisioning or cleanup failed and needs reconciliation.
    Failed,
}

impl InstanceState {
    /// Stable persistence and event key.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Provisioning => "provisioning",
            Self::Ready => "ready",
            Self::Unhealthy => "unhealthy",
            Self::Stopping => "stopping",
            Self::Deleted => "deleted",
            Self::Failed => "failed",
        }
    }

    /// Whether a previously issued flag remains eligible for submission.
    pub const fn accepts_flags(self) -> bool {
        matches!(self, Self::Ready | Self::Unhealthy)
    }

    /// Validates one provider-independent lifecycle transition.
    pub fn transition(self, next: Self) -> DomainResult<Self> {
        let allowed = matches!(
            (self, next),
            (Self::Requested, Self::Provisioning | Self::Failed)
                | (
                    Self::Provisioning | Self::Unhealthy,
                    Self::Ready | Self::Failed | Self::Stopping
                )
                | (Self::Ready, Self::Unhealthy | Self::Stopping | Self::Failed)
                | (Self::Stopping, Self::Deleted | Self::Failed)
                | (
                    Self::Failed,
                    Self::Provisioning | Self::Stopping | Self::Deleted
                )
        );
        if allowed {
            Ok(next)
        } else {
            Err(DomainError::Conflict(format!(
                "instance cannot transition from {} to {}",
                self.as_str(),
                next.as_str()
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::InstanceState;

    #[test]
    fn lifecycle_requires_cleanup_before_deletion() {
        assert_eq!(
            InstanceState::Ready.transition(InstanceState::Unhealthy),
            Ok(InstanceState::Unhealthy)
        );
        assert!(
            InstanceState::Ready
                .transition(InstanceState::Deleted)
                .is_err()
        );
        assert_eq!(
            InstanceState::Stopping.transition(InstanceState::Deleted),
            Ok(InstanceState::Deleted)
        );
    }
}
