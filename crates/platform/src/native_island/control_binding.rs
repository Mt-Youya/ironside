//! Unified 6-control Native Control Binding lifecycle, echo suppression, and overlay occlusion
//! coordination for [`super::NativeIslandManager`] (ADR-0041).

use std::collections::HashSet;

use ironside_core::geometry::Rect;
use ironside_core::native_control::{
    NativeControlDescriptor, NativeControlEvent, NativeControlKind,
};
use ironside_core::types::WidgetId;

use super::{NativeIslandError, NativeIslandManager, NativeViewHost, is_occluded};

/// Desired state for a unified `.native()` control island synchronized to the OS host.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeControlState {
    pub id: WidgetId,
    pub frame: Rect<f32>,
    pub visible: bool,
    pub descriptor: NativeControlDescriptor,
}

impl NativeControlState {
    pub fn new(id: WidgetId, frame: Rect<f32>, descriptor: NativeControlDescriptor) -> Self {
        Self {
            id,
            frame,
            visible: true,
            descriptor,
        }
    }

    pub fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct LiveNativeControl {
    pub(super) frame: Rect<f32>,
    pub(super) visible: bool,
    pub(super) descriptor: NativeControlDescriptor,
    pub(super) last_revision: u64,
}

impl<H: NativeViewHost> NativeIslandManager<H> {
    /// Reconciles all 6 unified `.native()` control types with automatic overlay occlusion
    /// protection and monotonic `sync_revision` echo suppression (ADR-0041).
    pub fn sync_controls(
        &mut self,
        desired: &[NativeControlState],
        has_modal_overlay: bool,
        non_modal_overlay_rects: &[Rect<f32>],
    ) -> Result<(), NativeIslandError> {
        let desired_ids: HashSet<WidgetId> = desired.iter().map(|s| s.id).collect();
        let mut removed: Vec<WidgetId> = self
            .live_controls
            .keys()
            .copied()
            .filter(|id| !desired_ids.contains(id))
            .collect();
        removed.sort_by_key(|id| id.as_u64());
        for id in removed {
            self.live_controls.remove(&id);
            if self.native_focused == Some(id) {
                self.native_focused = None;
            }
            self.host.destroy_native_control(id);
        }

        let mut first_err: Option<NativeIslandError> = None;
        for spec in desired {
            let occluded = is_occluded(spec.frame, has_modal_overlay, non_modal_overlay_rects);
            let effective_visible = spec.visible && !occluded;

            if self
                .live_controls
                .get(&spec.id)
                .is_some_and(|live| !live.descriptor.kind.same_class(&spec.descriptor.kind))
            {
                self.live_controls.remove(&spec.id);
                if self.native_focused == Some(spec.id) {
                    self.native_focused = None;
                }
                self.host.destroy_native_control(spec.id);
            }

            match self.live_controls.get_mut(&spec.id) {
                None => {
                    let rev = spec.descriptor.sync_revision.max(1);
                    let mut desc = spec.descriptor.clone();
                    desc.sync_revision = rev;
                    let effective = NativeControlState {
                        id: spec.id,
                        frame: spec.frame,
                        visible: effective_visible,
                        descriptor: desc.clone(),
                    };
                    match self.host.upsert_native_control(&effective) {
                        Ok(()) => {
                            self.live_controls.insert(
                                spec.id,
                                LiveNativeControl {
                                    frame: spec.frame,
                                    visible: effective_visible,
                                    descriptor: desc,
                                    last_revision: rev,
                                },
                            );
                        }
                        Err(err) => {
                            if first_err.is_none() {
                                first_err = Some(err);
                            }
                        }
                    }
                }
                Some(entry) => {
                    let becoming_hidden = entry.visible && !effective_visible;
                    let frame_changed = entry.frame != spec.frame;
                    let visible_changed = entry.visible != effective_visible;
                    let content_changed =
                        !descriptors_equivalent(&entry.descriptor, &spec.descriptor);

                    if !frame_changed && !visible_changed && !content_changed {
                        continue;
                    }

                    if becoming_hidden && self.native_focused == Some(spec.id) {
                        self.native_focused = None;
                        self.host.blur(spec.id);
                    }

                    let next_rev = if content_changed {
                        entry
                            .last_revision
                            .saturating_add(1)
                            .max(spec.descriptor.sync_revision)
                    } else {
                        entry.last_revision
                    };

                    let mut desc = spec.descriptor.clone();
                    desc.sync_revision = next_rev;
                    let effective = NativeControlState {
                        id: spec.id,
                        frame: spec.frame,
                        visible: effective_visible,
                        descriptor: desc.clone(),
                    };
                    match self.host.upsert_native_control(&effective) {
                        Ok(()) => {
                            entry.frame = spec.frame;
                            entry.visible = effective_visible;
                            entry.descriptor = desc;
                            entry.last_revision = next_rev;
                        }
                        Err(err) => {
                            if first_err.is_none() {
                                first_err = Some(err);
                            }
                        }
                    }
                }
            }
        }

        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    /// Drains inbound events from unified `.native()` controls, updates local mirrors for
    /// loop-free echo suppression, updates focus ownership, and returns events to dispatch to
    /// Rust widgets.
    pub fn process_control_events(&mut self) -> Vec<NativeControlEvent> {
        let events = self.host.drain_control_events();
        let mut out = Vec::with_capacity(events.len());
        for ev in events {
            match &ev {
                NativeControlEvent::Focused { widget_id } => {
                    if self.live_controls.contains_key(widget_id)
                        || self.live.contains_key(widget_id)
                        || self.live_custom.contains_key(widget_id)
                    {
                        self.native_focused = Some(*widget_id);
                    }
                }
                NativeControlEvent::Blurred { widget_id } => {
                    if self.native_focused == Some(*widget_id) {
                        self.native_focused = None;
                    }
                }
                NativeControlEvent::TextChanged {
                    widget_id,
                    value,
                    revision,
                } => {
                    if let Some(live) = self.live_controls.get_mut(widget_id) {
                        live.last_revision = live.last_revision.max(*revision);
                        match &mut live.descriptor.kind {
                            NativeControlKind::TextInput { value: v, .. }
                            | NativeControlKind::TextArea { value: v, .. } => {
                                *v = value.clone();
                            }
                            _ => {}
                        }
                    }
                }
                NativeControlEvent::NumberChanged {
                    widget_id,
                    value,
                    revision,
                } => {
                    if let Some(live) = self.live_controls.get_mut(widget_id) {
                        live.last_revision = live.last_revision.max(*revision);
                        if let NativeControlKind::NumberInput { value: v, .. } =
                            &mut live.descriptor.kind
                        {
                            *v = *value;
                        }
                    }
                }
                NativeControlEvent::DateChanged {
                    widget_id,
                    year,
                    month,
                    day,
                    revision,
                } => {
                    if let Some(live) = self.live_controls.get_mut(widget_id) {
                        live.last_revision = live.last_revision.max(*revision);
                        if let NativeControlKind::DatePicker {
                            year: y,
                            month: m,
                            day: d,
                            ..
                        } = &mut live.descriptor.kind
                        {
                            *y = *year;
                            *m = *month;
                            *d = *day;
                        }
                    }
                }
                NativeControlEvent::SelectionChanged {
                    widget_id,
                    value,
                    revision,
                } => {
                    if let Some(live) = self.live_controls.get_mut(widget_id) {
                        live.last_revision = live.last_revision.max(*revision);
                        if let NativeControlKind::Select { selected_value, .. } =
                            &mut live.descriptor.kind
                        {
                            *selected_value = value.clone();
                        }
                    }
                }
                NativeControlEvent::SwitchToggled {
                    widget_id,
                    checked,
                    revision,
                } => {
                    if let Some(live) = self.live_controls.get_mut(widget_id) {
                        live.last_revision = live.last_revision.max(*revision);
                        if let NativeControlKind::Switch { checked: c, .. } =
                            &mut live.descriptor.kind
                        {
                            *c = *checked;
                        }
                    }
                }
                NativeControlEvent::Submitted { .. } => {}
            }
            out.push(ev);
        }
        out
    }

    pub fn live_control_count(&self) -> usize {
        self.live_controls.len()
    }
}

fn descriptors_equivalent(a: &NativeControlDescriptor, b: &NativeControlDescriptor) -> bool {
    a.kind == b.kind
        && (a.corner_radius - b.corner_radius).abs() < 1e-3
        && a.accent_color == b.accent_color
        && a.is_dark == b.is_dark
}
