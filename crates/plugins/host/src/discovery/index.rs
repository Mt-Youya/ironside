//! Priority-resolved plugin discovery index with shadowing records and hot-discovery diffing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::scanner::{
    DiscoveredPlugin, DiscoveryError, DiscoveryScanRoot, DiscoverySource, scan_directory,
};

/// A lower-precedence or duplicate plugin entry shadowed by an active entry with the same ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowedPlugin {
    /// The shadowed plugin discovery record.
    pub plugin: DiscoveredPlugin,
    /// Source tier of the winning active plugin.
    pub shadowed_by_source: DiscoverySource,
    /// Manifest path of the winning active plugin.
    pub shadowed_by_path: PathBuf,
}

/// Incremental diff between two [`DiscoveryIndex`] snapshots for hot discovery.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DiscoveryDiff {
    /// Plugins newly present in the next snapshot.
    pub added: Vec<DiscoveredPlugin>,
    /// Plugins present in both snapshots whose manifest hash, source, or path changed.
    pub updated: Vec<DiscoveredPlugin>,
    /// Plugin IDs removed in the next snapshot, sorted deterministically.
    pub removed: Vec<String>,
}

impl DiscoveryDiff {
    /// Returns `true` when there are no added, updated, or removed plugins.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.removed.is_empty()
    }
}

/// Deterministic index of discovered plugins deduplicated by [`DiscoverySource`] precedence.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DiscoveryIndex {
    active: BTreeMap<String, DiscoveredPlugin>,
    shadowed: BTreeMap<String, Vec<ShadowedPlugin>>,
}

impl DiscoveryIndex {
    /// Creates an empty discovery index.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Scans all configured roots and builds a priority-resolved index.
    pub fn scan_roots(roots: &[DiscoveryScanRoot]) -> Result<Self, DiscoveryError> {
        let mut index = Self::new();
        for root in roots {
            for plugin in scan_directory(&root.dir, root.source)? {
                index.insert(plugin);
            }
        }
        Ok(index)
    }

    /// Builds an index from an iterator of pre-discovered plugin records.
    #[must_use]
    pub fn from_discovered(plugins: impl IntoIterator<Item = DiscoveredPlugin>) -> Self {
        let mut index = Self::new();
        for plugin in plugins {
            index.insert(plugin);
        }
        index
    }

    /// Inserts a discovered plugin, resolving collisions by [`DiscoverySource`] precedence.
    ///
    /// A plugin with strictly higher [`DiscoverySource`] replaces the current active entry and
    /// moves the replaced entry into the shadowed list. Equal or lower precedence entries are
    /// recorded as shadowed by the current active entry.
    pub fn insert(&mut self, plugin: DiscoveredPlugin) {
        let id = plugin.manifest.plugin.id.clone();
        match self.active.get(&id) {
            None => {
                self.active.insert(id, plugin);
            }
            Some(existing) if plugin.source > existing.source => {
                let winner_source = plugin.source;
                let winner_path = plugin.manifest_path.clone();
                if let Some(previous) = self.active.insert(id.clone(), plugin) {
                    self.shadowed.entry(id).or_default().push(ShadowedPlugin {
                        plugin: previous,
                        shadowed_by_source: winner_source,
                        shadowed_by_path: winner_path,
                    });
                }
            }
            Some(existing) => {
                let winner_source = existing.source;
                let winner_path = existing.manifest_path.clone();
                self.shadowed.entry(id).or_default().push(ShadowedPlugin {
                    plugin,
                    shadowed_by_source: winner_source,
                    shadowed_by_path: winner_path,
                });
            }
        }
    }

    /// Looks up the active discovered plugin by ID.
    #[must_use]
    pub fn get(&self, plugin_id: &str) -> Option<&DiscoveredPlugin> {
        self.active.get(plugin_id)
    }

    /// Iterates over all active discovered plugins in deterministic ID order.
    pub fn plugins(&self) -> impl Iterator<Item = &DiscoveredPlugin> {
        self.active.values()
    }

    /// Returns the shadowed records for `plugin_id`, if any.
    #[must_use]
    pub fn shadowed_for(&self, plugin_id: &str) -> &[ShadowedPlugin] {
        self.shadowed
            .get(plugin_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Returns all shadowed plugin records keyed by plugin ID.
    #[must_use]
    pub fn all_shadowed(&self) -> &BTreeMap<String, Vec<ShadowedPlugin>> {
        &self.shadowed
    }

    /// Returns the number of active discovered plugins.
    #[must_use]
    pub fn len(&self) -> usize {
        self.active.len()
    }

    /// Returns `true` if no active plugins have been discovered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// Computes the incremental hot-discovery diff from `self` to `next`.
    #[must_use]
    pub fn diff(&self, next: &DiscoveryIndex) -> DiscoveryDiff {
        let mut added = Vec::new();
        let mut updated = Vec::new();
        let mut removed = Vec::new();

        for (id, next_plugin) in &next.active {
            match self.active.get(id) {
                None => added.push(next_plugin.clone()),
                Some(prev_plugin) => {
                    if prev_plugin.manifest_sha256 != next_plugin.manifest_sha256
                        || prev_plugin.source != next_plugin.source
                        || prev_plugin.manifest_path != next_plugin.manifest_path
                    {
                        updated.push(next_plugin.clone());
                    }
                }
            }
        }

        for id in self.active.keys() {
            if !next.active.contains_key(id) {
                removed.push(id.clone());
            }
        }

        DiscoveryDiff {
            added,
            updated,
            removed,
        }
    }
}
