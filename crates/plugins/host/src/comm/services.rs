//! OSGi-inspired typed service registry with SemVer discovery and plugin-unload revocation.

use std::collections::BTreeMap;
use std::fmt;

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Unique monotonic identifier for a registered plugin service.
pub type ServiceId = u64;

/// A service exported by a plugin on the inter-plugin service bus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceRecord {
    /// Host-assigned unique service identifier.
    pub id: ServiceId,
    /// Owning plugin identifier.
    pub owner: String,
    /// Logical service contract name (e.g. `"ironside.search"`).
    pub name: String,
    /// SemVer 2.0 contract version string.
    pub version: String,
    /// Arbitrary JSON metadata describing service capabilities or endpoints.
    pub metadata: Value,
}

/// Errors returned by [`ServiceRegistry`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceRegistryError {
    /// Owner plugin ID was empty or whitespace.
    EmptyOwner,
    /// Service name was empty or whitespace.
    EmptyServiceName,
    /// Service version failed SemVer parsing.
    InvalidVersion { version: String, reason: String },
    /// No service exists for the given ID.
    NotFound { service_id: ServiceId },
    /// Caller attempted to unregister a service owned by another plugin.
    NotOwner {
        service_id: ServiceId,
        owner: String,
        caller: String,
    },
}

impl fmt::Display for ServiceRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyOwner => write!(f, "service owner plugin id must not be empty"),
            Self::EmptyServiceName => write!(f, "service name must not be empty"),
            Self::InvalidVersion { version, reason } => {
                write!(f, "invalid service SemVer '{version}': {reason}")
            }
            Self::NotFound { service_id } => {
                write!(f, "service id {service_id} not found in registry")
            }
            Self::NotOwner {
                service_id,
                owner,
                caller,
            } => write!(
                f,
                "plugin '{caller}' cannot unregister service {service_id} owned by '{owner}'"
            ),
        }
    }
}

impl std::error::Error for ServiceRegistryError {}

/// Registry managing plugin-provided services with SemVer discovery and ownership revocation.
#[derive(Debug, Clone, Default)]
pub struct ServiceRegistry {
    next_id: ServiceId,
    services: BTreeMap<ServiceId, (ServiceRecord, Version)>,
}

impl ServiceRegistry {
    /// Creates an empty service registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a new service owned by `owner` and returns its assigned [`ServiceId`].
    pub fn register_service(
        &mut self,
        owner: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        metadata: Value,
    ) -> Result<ServiceId, ServiceRegistryError> {
        let owner = owner.into();
        if owner.trim().is_empty() {
            return Err(ServiceRegistryError::EmptyOwner);
        }
        let name = name.into();
        if name.trim().is_empty() {
            return Err(ServiceRegistryError::EmptyServiceName);
        }
        let version = version.into();
        let parsed =
            Version::parse(version.trim()).map_err(|err| ServiceRegistryError::InvalidVersion {
                version: version.clone(),
                reason: err.to_string(),
            })?;

        self.next_id += 1;
        let id = self.next_id;
        let record = ServiceRecord {
            id,
            owner,
            name,
            version,
            metadata,
        };
        self.services.insert(id, (record, parsed));
        Ok(id)
    }

    /// Discovers all services matching `name` and optional SemVer `version_req`.
    ///
    /// Results are ordered deterministically by highest SemVer version first, then lowest ID.
    #[must_use]
    pub fn discover_services(
        &self,
        name: &str,
        version_req: Option<&VersionReq>,
    ) -> Vec<ServiceRecord> {
        let mut matches: Vec<(&ServiceRecord, &Version)> = self
            .services
            .values()
            .filter(|(record, parsed)| {
                record.name == name && version_req.is_none_or(|req| req.matches(parsed))
            })
            .map(|(record, parsed)| (record, parsed))
            .collect();

        matches.sort_by(|(rec_a, ver_a), (rec_b, ver_b)| {
            ver_b.cmp(ver_a).then_with(|| rec_a.id.cmp(&rec_b.id))
        });

        matches
            .into_iter()
            .map(|(record, _)| record.clone())
            .collect()
    }

    /// Looks up a registered service by ID.
    #[must_use]
    pub fn get_service(&self, service_id: ServiceId) -> Option<&ServiceRecord> {
        self.services.get(&service_id).map(|(record, _)| record)
    }

    /// Unregisters a service after verifying that `owner` matches the registered owner.
    pub fn unregister_service(
        &mut self,
        owner: &str,
        service_id: ServiceId,
    ) -> Result<ServiceRecord, ServiceRegistryError> {
        let Some((existing, _)) = self.services.get(&service_id) else {
            return Err(ServiceRegistryError::NotFound { service_id });
        };
        if existing.owner != owner {
            return Err(ServiceRegistryError::NotOwner {
                service_id,
                owner: existing.owner.clone(),
                caller: owner.to_string(),
            });
        }
        let (removed, _) = self
            .services
            .remove(&service_id)
            .ok_or(ServiceRegistryError::NotFound { service_id })?;
        Ok(removed)
    }

    /// Revokes all services owned by `owner` (invoked automatically when unloading a plugin).
    pub fn revoke_all_for_plugin(&mut self, owner: &str) -> Vec<ServiceRecord> {
        let ids: Vec<ServiceId> = self
            .services
            .iter()
            .filter_map(|(&id, (record, _))| {
                if record.owner == owner {
                    Some(id)
                } else {
                    None
                }
            })
            .collect();

        let mut revoked = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some((record, _)) = self.services.remove(&id) {
                revoked.push(record);
            }
        }
        revoked
    }

    /// Returns the total number of currently registered services.
    #[must_use]
    pub fn len(&self) -> usize {
        self.services.len()
    }

    /// Returns `true` when no services are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.services.is_empty()
    }
}
