//! Headless `AgentKernel` implementation for the Daypulse flagship app (Ticket 06).

use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, ActorKind, ActorSelector,
    CapabilityPolicy, CapabilityRule,
};
use ironside_core::semantic::{
    ActionBinding, SemanticKey, SemanticNodeDraft, SemanticRole, SemanticState, SemanticTree,
    SemanticTreeBuilder, SemanticTreeError,
};
use ironside_kernel::{KernelApp, KernelAppMetadata, KernelConfig};
use serde_json::{Value, json};

use super::model::{DaypulseState, DaypulseTab, HobbyCategory};

const SCHEMA_DRAFT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

fn object_schema(properties: Value, required: &[&str]) -> Value {
    let mut obj = json!({
        "$schema": SCHEMA_DRAFT_2020_12,
        "type": "object",
        "additionalProperties": false,
    });
    if let Some(map) = obj.as_object_mut() {
        if !properties.as_object().is_none_or(serde_json::Map::is_empty) {
            map.insert("properties".into(), properties);
        }
        if !required.is_empty() {
            map.insert("required".into(), json!(required));
        }
    }
    obj
}

fn draft(key: &str, role: SemanticRole) -> Result<SemanticNodeDraft, SemanticTreeError> {
    let key = SemanticKey::new(key).map_err(SemanticTreeError::InvalidKey)?;
    Ok(SemanticNodeDraft::new(key, role))
}

/// Default governance policy for Daypulse:
/// - Humans/system actors allowed by default.
/// - Agents may read & log sessions (`ActionRisk::Write`).
/// - Exporting the full archive (`daypulse.export_archive`) is `Destructive` and requires approval.
pub fn daypulse_default_kernel_config() -> KernelConfig {
    let agent = ActorSelector::Kind {
        kind: ActorKind::Agent,
    };
    let policy = CapabilityPolicy::human_and_system_default()
        .with_rule(
            CapabilityRule::allow(agent.clone())
                .with_action_pattern("daypulse.*")
                .with_max_risk(ActionRisk::Write),
        )
        .with_rule(
            CapabilityRule::require_approval(agent)
                .with_action_pattern("daypulse.export_archive")
                .with_max_risk(ActionRisk::Destructive),
        );
    KernelConfig::default().with_policy(policy)
}

/// Headless deterministic `KernelApp` shared by desktop, iOS, Terminal TUI, and MCP `2026-07-28`.
pub struct DaypulseKernelApp {
    state: DaypulseState,
    clock_ms: u64,
}

impl Default for DaypulseKernelApp {
    fn default() -> Self {
        Self::with_sample_data()
    }
}

impl DaypulseKernelApp {
    pub fn with_sample_data() -> Self {
        Self {
            state: DaypulseState::with_sample_data(),
            clock_ms: 0,
        }
    }

    pub fn state(&self) -> &DaypulseState {
        &self.state
    }
}

impl KernelApp for DaypulseKernelApp {
    fn metadata(&self) -> KernelAppMetadata {
        KernelAppMetadata::new(
            "ironside.daypulse",
            "Ironside Daypulse",
            env!("CARGO_PKG_VERSION"),
        )
    }

    fn actions(&self) -> Vec<ActionDescriptor> {
        vec![
            ActionDescriptor::new(
                "daypulse.switch_tab",
                "Switch Tab",
                "Switch active Daypulse view tab",
                ActionRisk::Write,
                object_schema(
                    json!({ "tab": { "type": "string", "enum": ["today", "my_shelf", "weekly_recap", "history"] } }),
                    &["tab"],
                ),
            ),
            ActionDescriptor::new(
                "daypulse.select_day",
                "Select Day",
                "Select day index (0..=6) in the 7-day log ring",
                ActionRisk::Write,
                object_schema(
                    json!({ "day": { "type": "integer", "minimum": 0, "maximum": 6 } }),
                    &["day"],
                ),
            ),
            ActionDescriptor::new(
                "daypulse.select_shelf_card",
                "Select Shelf Card",
                "Select active Coverflow shelf card index (0..=4)",
                ActionRisk::Write,
                object_schema(
                    json!({ "index": { "type": "integer", "minimum": 0, "maximum": 4 } }),
                    &["index"],
                ),
            ),
            ActionDescriptor::new(
                "daypulse.log_session",
                "Log Session",
                "Log a new focus or hobby session and trigger FLIP recap reorder",
                ActionRisk::Write,
                object_schema(
                    json!({
                        "category": { "type": "string" },
                        "title": { "type": "string" },
                        "notes": { "type": "string" },
                        "duration_min": { "type": "integer", "minimum": 5, "maximum": 480 }
                    }),
                    &["category", "title", "duration_min"],
                ),
            ),
            ActionDescriptor::new(
                "daypulse.search_history",
                "Search History",
                "Filter the 10,000+ virtualized activity archive",
                ActionRisk::Write,
                object_schema(json!({ "query": { "type": "string" } }), &["query"]),
            ),
            ActionDescriptor::new(
                "daypulse.scroll_history",
                "Scroll History",
                "Scroll windowed virtual history archive to an item index",
                ActionRisk::Write,
                object_schema(
                    json!({ "index": { "type": "integer", "minimum": 0 } }),
                    &["index"],
                ),
            ),
            ActionDescriptor::new(
                "daypulse.export_archive",
                "Export Archive",
                "Export full activity archive (approval gated for agents)",
                ActionRisk::Destructive,
                object_schema(json!({}), &[]),
            ),
        ]
    }

    fn execute(&mut self, request: &ActionRequest) -> Result<Value, ActionError> {
        self.clock_ms = self.clock_ms.saturating_add(16);
        match request.action.as_str() {
            "daypulse.switch_tab" => {
                let tab_str = request
                    .params
                    .get("tab")
                    .and_then(Value::as_str)
                    .ok_or_else(|| ActionError::InvalidParams {
                        reason: "missing string `tab`".into(),
                    })?;
                let tab =
                    DaypulseTab::from_slug(tab_str).ok_or_else(|| ActionError::InvalidParams {
                        reason: format!("unknown tab `{tab_str}`"),
                    })?;
                self.state.active_tab = tab;
                Ok(json!({ "active_tab": tab.slug() }))
            }
            "daypulse.select_day" => {
                let day = request
                    .params
                    .get("day")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| ActionError::InvalidParams {
                        reason: "missing integer `day`".into(),
                    })? as usize;
                self.state.selected_day = day.min(6);
                Ok(json!({ "selected_day": self.state.selected_day }))
            }
            "daypulse.select_shelf_card" => {
                let idx = request
                    .params
                    .get("index")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| ActionError::InvalidParams {
                        reason: "missing integer `index`".into(),
                    })? as usize;
                self.state.shelf_carousel.select(idx, self.clock_ms);
                Ok(json!({ "active_card": self.state.shelf_carousel.active_index() }))
            }
            "daypulse.log_session" => {
                let cat_str = request
                    .params
                    .get("category")
                    .and_then(Value::as_str)
                    .unwrap_or("reading");
                let category = HobbyCategory::from_slug(cat_str).unwrap_or(HobbyCategory::Reading);
                let title = request
                    .params
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let notes = request
                    .params
                    .get("notes")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let duration_min = request
                    .params
                    .get("duration_min")
                    .and_then(Value::as_u64)
                    .unwrap_or(30) as u32;
                let id =
                    self.state
                        .log_session(category, title, notes, duration_min, self.clock_ms);
                Ok(json!({
                    "session_id": id,
                    "total_week_minutes": self.state.total_week_minutes(),
                    "weekly_goal_percent": self.state.weekly_goal_percent(),
                    "awards_unlocked": self.state.awards_unlocked(),
                }))
            }
            "daypulse.search_history" => {
                let query = request
                    .params
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                self.state.search_query = query;
                Ok(json!({ "query": self.state.search_query }))
            }
            "daypulse.scroll_history" => {
                let idx = request
                    .params
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                let next_y = self.state.history_index.apply_scroll_action(
                    ironside_widget::controls::VirtualScrollAction::ScrollToIndex(idx),
                    self.state.history_scroll_y,
                    520.0,
                );
                self.state.history_scroll_y = next_y;
                let win = self.state.history_window_semantics(520.0);
                Ok(json!({
                    "scroll_y": next_y,
                    "visible_start": win.visible_start,
                    "visible_end": win.visible_end,
                }))
            }
            "daypulse.export_archive" => {
                self.state.sync_progress_pct = 100;
                Ok(json!({
                    "exported_sessions": self.state.sessions.len(),
                    "archive_total": self.state.history_total_count,
                }))
            }
            other => Err(ActionError::UnknownAction {
                action: other.to_string(),
            }),
        }
    }

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
        let mut b = SemanticTreeBuilder::new();
        let root = b.set_root(draft("daypulse", SemanticRole::Document)?.with_label("Daypulse"))?;

        let total = DaypulseState::format_duration(self.state.total_week_minutes());
        let pct = self.state.weekly_goal_percent();
        let awards = self.state.awards_unlocked();

        let header = b.add_child(root, draft("daypulse/header", SemanticRole::Header)?)?;
        b.add_child(
            header,
            draft("daypulse/header/summary", SemanticRole::Status)?
                .with_label(format!(
                    "THIS WEEK · {total} · {pct}% of 8h · {awards}/4 awards"
                ))
                .with_value(self.state.total_week_minutes().to_string()),
        )?;

        let nav = b.add_child(root, draft("daypulse/nav", SemanticRole::Nav)?)?;
        for (slug, label) in [
            ("today", "Today"),
            ("my_shelf", "My shelf"),
            ("weekly_recap", "Weekly recap"),
            ("history", "History"),
        ] {
            let st = SemanticState {
                selected: self.state.active_tab.slug() == slug,
                ..SemanticState::default()
            };
            b.add_child(
                nav,
                draft(&format!("daypulse/nav/{slug}"), SemanticRole::Button)?
                    .with_label(label)
                    .with_state(st)
                    .with_action(
                        ActionBinding::new("daypulse.switch_tab")
                            .with_default_params(json!({ "tab": slug })),
                    ),
            )?;
        }

        // Windowed virtualized archive (never materializes all 10,000+ rows into SemanticTree)
        let win = self.state.history_window_semantics(520.0);
        let list = b.add_child(
            root,
            draft("daypulse/history", SemanticRole::List)?
                .with_label(format!(
                    "Archive ({} total, window {}..{})",
                    win.total_count, win.visible_start, win.visible_end
                ))
                .with_value(format!(
                    "{}:{}..{}",
                    win.total_count, win.visible_start, win.visible_end
                )),
        )?;

        for session in self.state.sessions.iter().take(10) {
            b.add_child(
                list,
                draft(
                    &format!("daypulse/session/{}", session.id),
                    SemanticRole::ListItem,
                )?
                .with_label(format!(
                    "{} · {} · {}",
                    session.title,
                    session.category.label(),
                    DaypulseState::format_duration(session.duration_min)
                )),
            )?;
        }

        b.add_child(
            root,
            draft("daypulse/export", SemanticRole::Button)?
                .with_label("Export Archive")
                .with_action(ActionBinding::new("daypulse.export_archive")),
        )?;

        b.build()
    }
}
