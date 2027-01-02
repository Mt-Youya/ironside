//! Capability-scoped inter-plugin event bus with per-plugin delivery inboxes.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A single event message delivered to a subscriber's inbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventMessage {
    /// Host-assigned monotonic event sequence number.
    pub sequence: u64,
    /// Publishing plugin identifier.
    pub publisher: String,
    /// Dot-separated event topic (e.g. `"editor.saved"`).
    pub topic: String,
    /// JSON event payload.
    pub payload: Value,
}

/// Errors returned by [`ScopedEventBus`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventBusError {
    /// Plugin identifier was empty or whitespace.
    EmptyPluginId,
    /// Topic string was empty, contained whitespace, or used invalid wildcards.
    InvalidTopic { topic: String, reason: String },
    /// Caller lacked the required `event.subscribe.<topic>` or `event.publish.<topic>` capability.
    PermissionDenied {
        plugin_id: String,
        required_capability: String,
    },
}

impl fmt::Display for EventBusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPluginId => write!(f, "plugin id must not be empty"),
            Self::InvalidTopic { topic, reason } => {
                write!(f, "invalid event topic '{topic}': {reason}")
            }
            Self::PermissionDenied {
                plugin_id,
                required_capability,
            } => write!(
                f,
                "plugin '{plugin_id}' lacks required capability '{required_capability}'"
            ),
        }
    }
}

impl std::error::Error for EventBusError {}

fn validate_topic(topic: &str) -> Result<(), EventBusError> {
    if topic.trim().is_empty() {
        return Err(EventBusError::InvalidTopic {
            topic: topic.to_string(),
            reason: "topic must not be empty".to_string(),
        });
    }
    if topic.chars().any(char::is_whitespace) {
        return Err(EventBusError::InvalidTopic {
            topic: topic.to_string(),
            reason: "topic must not contain whitespace".to_string(),
        });
    }
    if topic.contains('*') {
        return Err(EventBusError::InvalidTopic {
            topic: topic.to_string(),
            reason: "concrete topic must not contain '*' wildcard".to_string(),
        });
    }
    if topic.split('.').any(str::is_empty) {
        return Err(EventBusError::InvalidTopic {
            topic: topic.to_string(),
            reason: "topic segments must not be empty".to_string(),
        });
    }
    Ok(())
}

/// Checks whether `granted_caps` authorizes `action` (`"subscribe"` or `"publish"`) on `topic`.
///
/// Supported capability forms:
/// - Exact match: `event.<action>.<topic>`
/// - Action wildcard: `event.<action>.*`
/// - Segment prefix wildcard: `event.<action>.<prefix>.*`
/// - Global event wildcard: `event.*` or `*`
#[must_use]
pub fn has_topic_capability(granted_caps: &[String], action: &str, topic: &str) -> bool {
    let exact = format!("event.{action}.{topic}");
    let action_wildcard = format!("event.{action}.*");
    let action_prefix = format!("event.{action}.");

    granted_caps.iter().any(|cap| {
        let cap = cap.trim();
        if cap == "*" || cap == "event.*" || cap == exact || cap == action_wildcard {
            return true;
        }
        if let Some(pattern) = cap.strip_prefix(&action_prefix)
            && let Some(prefix) = pattern.strip_suffix(".*")
        {
            return topic == prefix
                || topic
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('.'));
        }
        false
    })
}

/// Capability-enforced pub/sub event bus with isolated per-plugin inboxes.
#[derive(Debug, Clone, Default)]
pub struct ScopedEventBus {
    next_sequence: u64,
    subscriptions: BTreeMap<String, BTreeSet<String>>,
    inboxes: BTreeMap<String, VecDeque<EventMessage>>,
}

impl ScopedEventBus {
    /// Creates an empty scoped event bus.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribes `plugin_id` to `topic` if `granted_caps` allows `event.subscribe.<topic>`.
    pub fn subscribe(
        &mut self,
        plugin_id: impl Into<String>,
        topic: impl Into<String>,
        granted_caps: &[String],
    ) -> Result<(), EventBusError> {
        let plugin_id = plugin_id.into();
        if plugin_id.trim().is_empty() {
            return Err(EventBusError::EmptyPluginId);
        }
        let topic = topic.into();
        validate_topic(&topic)?;

        if !has_topic_capability(granted_caps, "subscribe", &topic) {
            return Err(EventBusError::PermissionDenied {
                plugin_id,
                required_capability: format!("event.subscribe.{topic}"),
            });
        }

        self.subscriptions
            .entry(topic)
            .or_default()
            .insert(plugin_id);
        Ok(())
    }

    /// Removes `plugin_id` from a single `topic` subscription.
    pub fn unsubscribe(&mut self, plugin_id: &str, topic: &str) -> bool {
        let Some(subscribers) = self.subscriptions.get_mut(topic) else {
            return false;
        };
        let removed = subscribers.remove(plugin_id);
        if subscribers.is_empty() {
            self.subscriptions.remove(topic);
        }
        removed
    }

    /// Publishes `payload` on `topic` if `granted_caps` allows `event.publish.<topic>`.
    ///
    /// Returns the number of subscriber inboxes that received the message.
    pub fn publish(
        &mut self,
        publisher: impl Into<String>,
        topic: impl Into<String>,
        payload: Value,
        granted_caps: &[String],
    ) -> Result<usize, EventBusError> {
        let publisher = publisher.into();
        if publisher.trim().is_empty() {
            return Err(EventBusError::EmptyPluginId);
        }
        let topic = topic.into();
        validate_topic(&topic)?;

        if !has_topic_capability(granted_caps, "publish", &topic) {
            return Err(EventBusError::PermissionDenied {
                plugin_id: publisher,
                required_capability: format!("event.publish.{topic}"),
            });
        }

        self.next_sequence += 1;
        let sequence = self.next_sequence;
        let Some(subscribers) = self.subscriptions.get(&topic) else {
            return Ok(0);
        };

        let mut delivered = 0;
        for subscriber in subscribers {
            self.inboxes
                .entry(subscriber.clone())
                .or_default()
                .push_back(EventMessage {
                    sequence,
                    publisher: publisher.clone(),
                    topic: topic.clone(),
                    payload: payload.clone(),
                });
            delivered += 1;
        }
        Ok(delivered)
    }

    /// Drains all queued events for `plugin_id` in FIFO delivery order.
    pub fn drain_inbox(&mut self, plugin_id: &str) -> Vec<EventMessage> {
        self.inboxes
            .remove(plugin_id)
            .map(|queue| queue.into_iter().collect())
            .unwrap_or_default()
    }

    /// Returns the number of pending messages in `plugin_id`'s inbox without draining.
    #[must_use]
    pub fn peek_inbox_len(&self, plugin_id: &str) -> usize {
        self.inboxes.get(plugin_id).map_or(0, VecDeque::len)
    }

    /// Returns all currently subscribed plugin IDs for `topic` in sorted order.
    #[must_use]
    pub fn subscribers_for(&self, topic: &str) -> Vec<String> {
        self.subscriptions
            .get(topic)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Removes all subscriptions and pending inbox messages for `plugin_id` on plugin unload.
    ///
    /// Returns the number of topic subscriptions removed.
    pub fn unsubscribe_all_for_plugin(&mut self, plugin_id: &str) -> usize {
        self.inboxes.remove(plugin_id);
        let mut removed_count = 0;
        let mut empty_topics = Vec::new();

        for (topic, subscribers) in &mut self.subscriptions {
            if subscribers.remove(plugin_id) {
                removed_count += 1;
            }
            if subscribers.is_empty() {
                empty_topics.push(topic.clone());
            }
        }
        for topic in empty_topics {
            self.subscriptions.remove(&topic);
        }
        removed_count
    }
}
