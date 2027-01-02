//! LSP language-server plugin contribution model and file/language router.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::jsonrpc::{JsonRpcId, JsonRpcRequest};

/// Declarative Language Server Protocol contribution provided by a plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LspContribution {
    pub plugin_id: String,
    pub language_ids: Vec<String>,
    pub file_extensions: Vec<String>,
    pub command: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initialization_options: Option<Value>,
}

/// Routes language IDs and file extensions to their registered [`LspContribution`].
#[derive(Debug, Clone, Default)]
pub struct LspRouter {
    contributions: Vec<LspContribution>,
    by_language: BTreeMap<String, usize>,
    by_extension: BTreeMap<String, usize>,
}

impl LspRouter {
    /// Creates an empty LSP router.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an [`LspContribution`] for all of its declared languages and file extensions.
    pub fn register(&mut self, contribution: LspContribution) {
        let idx = self.contributions.len();
        for lang in &contribution.language_ids {
            let key = normalize_language_id(lang);
            if !key.is_empty() {
                self.by_language.insert(key, idx);
            }
        }
        for ext in &contribution.file_extensions {
            let key = normalize_extension(ext);
            if !key.is_empty() {
                self.by_extension.insert(key, idx);
            }
        }
        self.contributions.push(contribution);
    }

    /// Returns all registered LSP contributions.
    #[must_use]
    pub fn contributions(&self) -> &[LspContribution] {
        &self.contributions
    }

    /// Resolves a language server by LSP language identifier (e.g. `"rust"`, `"typescript"`).
    #[must_use]
    pub fn route_by_language(&self, language_id: &str) -> Option<&LspContribution> {
        let key = normalize_language_id(language_id);
        self.by_language
            .get(&key)
            .and_then(|&idx| self.contributions.get(idx))
    }

    /// Resolves a language server by file extension (with or without leading `.`).
    #[must_use]
    pub fn route_by_extension(&self, extension: &str) -> Option<&LspContribution> {
        let key = normalize_extension(extension);
        self.by_extension
            .get(&key)
            .and_then(|&idx| self.contributions.get(idx))
    }

    /// Resolves a language server by extracting the extension from a file path.
    #[must_use]
    pub fn route_by_path(&self, file_path: &str) -> Option<&LspContribution> {
        let file_name = file_path.rsplit(['/', '\\']).next()?;
        let (_, ext) = file_name.rsplit_once('.')?;
        self.route_by_extension(ext)
    }

    /// Builds a standard LSP `initialize` JSON-RPC 2.0 request for `contribution`.
    #[must_use]
    pub fn build_initialize_request(
        id: impl Into<JsonRpcId>,
        root_uri: Option<&str>,
        process_id: Option<u32>,
        contribution: &LspContribution,
    ) -> JsonRpcRequest {
        let mut params = json!({
            "processId": process_id,
            "rootUri": root_uri,
            "capabilities": {
                "textDocument": {
                    "synchronization": {
                        "didSave": true
                    }
                }
            }
        });
        if let Some(options) = &contribution.initialization_options
            && let Some(obj) = params.as_object_mut()
        {
            obj.insert("initializationOptions".to_string(), options.clone());
        }
        JsonRpcRequest::new(id, "initialize", Some(params))
    }
}

fn normalize_language_id(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

fn normalize_extension(raw: &str) -> String {
    raw.trim().trim_start_matches('.').to_ascii_lowercase()
}
