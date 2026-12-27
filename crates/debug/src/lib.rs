//! Zero-dependency Layer 1 debug event model, thread-local ring buffer, and zero-residue
//! instrumentation macros for Ironside (ADR-0019).
//!
//! **Stability Tier:** Tier 1 (1.0 stabilization priority — strict SemVer & >=1-minor deprecation window; see `docs/STABILITY.md`).

mod event;
mod macros;
mod pipeline;

#[cfg(test)]
mod tests;

pub use event::{
    DebugEvent, DebugEventKind, DebugLayer, DebugSeverity, DebugValue, LayerMask,
    layer_mask_from_env, parse_filter,
};
pub use pipeline::{
    DEFAULT_CAPACITY, DebugRingBuffer, DebugSink, DebugSpanGuard, begin_frame, buffered_count,
    clear_sinks, current_frame_id, current_trace_id, drain_events, dropped_count, enter_span,
    flush_to_sinks, is_layer_enabled, layer_mask, monotonic_micros, push_counter, push_debug_event,
    push_event, push_event_with_fields, register_sink, reset_dropped_count, set_layer_mask,
    set_ring_capacity, set_trace_id,
};

/// Compile-time flag indicating whether [`debug_event!`], [`debug_span!`], and [`debug_counter!`]
/// expand to live instrumentation.
pub const DEBUG_ENABLED: bool = cfg!(all(feature = "debug", debug_assertions));
