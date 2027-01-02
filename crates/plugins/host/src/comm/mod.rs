//! Inter-plugin communication: OSGi-style service registry and capability-scoped event bus.

mod events;
mod services;
#[cfg(test)]
mod tests;

pub use events::{EventBusError, EventMessage, ScopedEventBus, has_topic_capability};
pub use services::{ServiceId, ServiceRecord, ServiceRegistry, ServiceRegistryError};
