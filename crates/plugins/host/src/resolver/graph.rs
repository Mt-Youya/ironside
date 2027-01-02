//! Directed dependency graph with deterministic Kahn topological sort and DFS cycle extraction.

use std::collections::{BTreeMap, BTreeSet};

/// Directed graph modeling `plugin -> dependencies` relationships.
///
/// An edge `plugin -> dep` means `dep` must be activated before `plugin`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DependencyGraph {
    nodes: BTreeSet<String>,
    dependencies: BTreeMap<String, BTreeSet<String>>,
}

impl DependencyGraph {
    /// Creates an empty dependency graph.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a plugin node in the graph.
    pub fn add_node(&mut self, id: impl Into<String>) {
        let id = id.into();
        self.dependencies.entry(id.clone()).or_default();
        self.nodes.insert(id);
    }

    /// Records that `plugin_id` depends on `dependency_id`.
    pub fn add_dependency(&mut self, plugin_id: &str, dependency_id: &str) {
        self.add_node(plugin_id);
        self.add_node(dependency_id);
        self.dependencies
            .entry(plugin_id.to_string())
            .or_default()
            .insert(dependency_id.to_string());
    }

    /// Returns all nodes currently registered in the graph.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<String> {
        &self.nodes
    }

    /// Detects the first cycle in deterministic lexical order, returning the cycle path
    /// closed at the repeated node (e.g. `["a", "b", "c", "a"]`).
    #[must_use]
    pub fn detect_cycle(&self) -> Option<Vec<String>> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Color {
            White,
            Gray,
            Black,
        }

        fn dfs(
            node: &str,
            deps: &BTreeMap<String, BTreeSet<String>>,
            colors: &mut BTreeMap<String, Color>,
            stack: &mut Vec<String>,
        ) -> Option<Vec<String>> {
            colors.insert(node.to_string(), Color::Gray);
            stack.push(node.to_string());

            if let Some(neighbors) = deps.get(node) {
                for next in neighbors {
                    match colors.get(next).copied().unwrap_or(Color::White) {
                        Color::White => {
                            if let Some(cycle) = dfs(next, deps, colors, stack) {
                                return Some(cycle);
                            }
                        }
                        Color::Gray => {
                            let start_idx = stack.iter().position(|item| item == next).unwrap_or(0);
                            let mut cycle = stack[start_idx..].to_vec();
                            cycle.push(next.clone());
                            return Some(cycle);
                        }
                        Color::Black => {}
                    }
                }
            }

            stack.pop();
            colors.insert(node.to_string(), Color::Black);
            None
        }

        let mut colors: BTreeMap<String, Color> = self
            .nodes
            .iter()
            .map(|id| (id.clone(), Color::White))
            .collect();
        let mut stack = Vec::new();

        for node in &self.nodes {
            if colors.get(node).copied().unwrap_or(Color::White) == Color::White
                && let Some(cycle) = dfs(node, &self.dependencies, &mut colors, &mut stack)
            {
                return Some(cycle);
            }
        }
        None
    }

    /// Computes a deterministic activation order (dependencies before dependents).
    ///
    /// When multiple nodes are simultaneously ready, the lexicographically smallest ID is chosen.
    /// Returns `Err(cycle_path)` if the graph contains a cycle.
    pub fn topological_order(&self) -> Result<Vec<String>, Vec<String>> {
        let mut in_degree: BTreeMap<String, usize> = BTreeMap::new();
        let mut dependents: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for node in &self.nodes {
            let deps = self.dependencies.get(node);
            let degree = deps.map_or(0, BTreeSet::len);
            in_degree.insert(node.clone(), degree);
            dependents.entry(node.clone()).or_default();
            if let Some(deps) = deps {
                for dep in deps {
                    dependents
                        .entry(dep.clone())
                        .or_default()
                        .insert(node.clone());
                }
            }
        }

        let mut ready: BTreeSet<String> = in_degree
            .iter()
            .filter_map(|(id, &deg)| if deg == 0 { Some(id.clone()) } else { None })
            .collect();

        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(next) = ready.pop_first() {
            order.push(next.clone());
            if let Some(children) = dependents.get(&next) {
                for child in children {
                    if let Some(deg) = in_degree.get_mut(child) {
                        *deg -= 1;
                        if *deg == 0 {
                            ready.insert(child.clone());
                        }
                    }
                }
            }
        }

        if order.len() != self.nodes.len() {
            let cycle = self.detect_cycle().unwrap_or_default();
            return Err(cycle);
        }

        Ok(order)
    }
}
