//! MCP tool plugin bridge mapping external tools into capability- and approval-gated Ironside Actions.

use std::collections::BTreeMap;

use ironside_core::agent::{ActionDescriptor, ActionRisk, CapabilityEffect};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::CapabilityHandle;

use super::jsonrpc::{JsonRpcId, JsonRpcRequest, OutOfProcessTransport, TransportError};

/// Approval requirement enforced before forwarding an MCP tool invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpApprovalMode {
    /// Rely solely on the active `CapabilityPolicy`.
    PolicyDefault,
    /// Require explicit human approval once per session or policy grant.
    AskOnce,
    /// Always require explicit approval before executing the remote tool.
    AlwaysAsk,
}

/// Declarative MCP tool exported by an external MCP plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpToolContribution {
    pub tool_name: String,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    pub required_capability: String,
    pub risk: ActionRisk,
    pub approval: McpApprovalMode,
}

/// Ironside Action binding synthesized from an [`McpToolContribution`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpActionBinding {
    pub action_name: String,
    pub mcp_tool_name: String,
    pub required_capability: String,
    pub approval: McpApprovalMode,
    pub descriptor: ActionDescriptor,
}

/// Adapter bridging an MCP plugin's tools into Ironside's Action and Capability model.
#[derive(Debug, Clone)]
pub struct McpPluginAdapter {
    plugin_id: String,
    tools: BTreeMap<String, McpToolContribution>,
    next_request_id: i64,
}

impl McpPluginAdapter {
    /// Creates a new MCP adapter bound to `plugin_id`.
    #[must_use]
    pub fn new(plugin_id: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            tools: BTreeMap::new(),
            next_request_id: 1,
        }
    }

    /// Returns the plugin identifier owning this adapter.
    #[must_use]
    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    /// Registers an MCP tool declaration on this adapter.
    pub fn register_tool(&mut self, contribution: McpToolContribution) {
        self.tools
            .insert(contribution.tool_name.clone(), contribution);
    }

    /// Looks up a registered tool by its MCP tool name.
    #[must_use]
    pub fn tool(&self, tool_name: &str) -> Option<&McpToolContribution> {
        self.tools.get(tool_name)
    }

    /// Computes the canonical namespaced Ironside Action name for an MCP tool.
    #[must_use]
    pub fn action_name_for(&self, tool_name: &str) -> String {
        format!("mcp.{}.{tool_name}", self.plugin_id)
    }

    /// Projects all registered MCP tools into capability- and approval-annotated Action bindings.
    #[must_use]
    pub fn action_bindings(&self) -> Vec<McpActionBinding> {
        self.tools
            .values()
            .map(|tool| {
                let action_name = self.action_name_for(&tool.tool_name);
                let descriptor = ActionDescriptor::new(
                    action_name.clone(),
                    tool.title.clone(),
                    tool.description.clone(),
                    tool.risk,
                    tool.input_schema.clone(),
                );
                McpActionBinding {
                    action_name,
                    mcp_tool_name: tool.tool_name.clone(),
                    required_capability: tool.required_capability.clone(),
                    approval: tool.approval,
                    descriptor,
                }
            })
            .collect()
    }

    /// Evaluates whether `capabilities` authorizes invoking `tool_name`.
    pub fn evaluate_authorization(
        &self,
        tool_name: &str,
        capabilities: &CapabilityHandle,
    ) -> Result<CapabilityEffect, TransportError> {
        let tool = self
            .tools
            .get(tool_name)
            .ok_or_else(|| TransportError::NotFound(format!("MCP tool '{tool_name}'")))?;

        let effect = capabilities.evaluate(&tool.required_capability, tool.risk, None);
        match (effect, tool.approval) {
            (CapabilityEffect::Deny, _) => Ok(CapabilityEffect::Deny),
            (CapabilityEffect::Allow, McpApprovalMode::AlwaysAsk | McpApprovalMode::AskOnce) => {
                Ok(CapabilityEffect::RequireApproval)
            }
            (other, _) => Ok(other),
        }
    }

    /// Builds a standard MCP JSON-RPC `tools/call` request for `tool_name`.
    pub fn build_tools_call_request(
        &mut self,
        tool_name: &str,
        arguments: Value,
    ) -> Result<JsonRpcRequest, TransportError> {
        if !self.tools.contains_key(tool_name) {
            return Err(TransportError::NotFound(format!("MCP tool '{tool_name}'")));
        }
        let id = JsonRpcId::Number(self.next_request_id);
        self.next_request_id += 1;
        Ok(JsonRpcRequest::new(
            id,
            "tools/call",
            Some(json!({
                "name": tool_name,
                "arguments": arguments,
            })),
        ))
    }

    /// Checks capability and approval policy, then dispatches a `tools/call` request over `transport`.
    pub fn invoke_tool<T: OutOfProcessTransport>(
        &mut self,
        transport: &mut T,
        tool_name: &str,
        arguments: Value,
        capabilities: &CapabilityHandle,
    ) -> Result<Value, TransportError> {
        match self.evaluate_authorization(tool_name, capabilities)? {
            CapabilityEffect::Deny => {
                return Err(TransportError::PermissionDenied(format!(
                    "MCP tool '{tool_name}' denied by capability policy"
                )));
            }
            CapabilityEffect::RequireApproval => {
                return Err(TransportError::ApprovalRequired(format!(
                    "MCP tool '{tool_name}' requires explicit approval before execution"
                )));
            }
            CapabilityEffect::Allow => {}
        }

        let request = self.build_tools_call_request(tool_name, arguments)?;
        let response = transport.send_request(request)?;
        response.into_result().map_err(|err| {
            TransportError::Protocol(format!("MCP error {}: {}", err.code, err.message))
        })
    }
}
