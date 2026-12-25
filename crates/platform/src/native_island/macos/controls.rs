//! macOS AppKit host registry for all 6 unified `.native()` controls (ADR-0041):
//! `NSTextField`/`NSSecureTextField`, numeric `NSTextField`, `NSTextView`, `NSDatePicker`,
//! `NSPopUpButton`, and `NSSwitch`.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::c_void;

use ironside_core::native_control::{KeyboardKind, NativeControlEvent, NativeControlKind};
use ironside_core::types::WidgetId;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSControlStateValueOn, NSView};
use objc2_foundation::{NSCalendar, NSCalendarUnit};

use super::super::{NativeControlState, NativeIslandError};
use super::control_views::{
    HostedAppKitView, LiveControlEntry, create_appkit_view, to_ns_rect, update_control_props,
};
use super::model::logical_to_cocoa_rect;

/// Manages real AppKit subviews for unified `.native()` controls attached to a parent `NSView`.
pub(super) struct AppKitControlRegistry {
    parent_view_ptr: *mut c_void,
    content_height: f32,
    controls: HashMap<WidgetId, LiveControlEntry>,
}

impl AppKitControlRegistry {
    pub(super) unsafe fn new(parent_view_ptr: *mut c_void, content_height: f32) -> Self {
        Self {
            parent_view_ptr,
            content_height: content_height.max(0.0),
            controls: HashMap::new(),
        }
    }

    pub(super) fn set_content_height(&mut self, height: f32) {
        self.content_height = height.max(0.0);
    }

    pub(super) fn upsert(&mut self, state: &NativeControlState) -> Result<(), NativeIslandError> {
        let mtm = self.main_thread_marker()?;
        if self.parent_view_ptr.is_null() {
            return Err(NativeIslandError::PlatformCallFailed {
                op: "appkit_control_registry",
                detail: "parent NSView pointer is null".into(),
            });
        }
        let kind_tag = state.descriptor.kind.discriminant_name();
        let cocoa_rect = to_ns_rect(logical_to_cocoa_rect(state.frame, self.content_height));

        let needs_recreate = self.controls.get(&state.id).is_some_and(|e| {
            e.kind_tag != kind_tag
                || matches!(
                    (&e.view, &state.descriptor.kind),
                    (
                        HostedAppKitView::TextField { is_password, .. },
                        NativeControlKind::TextInput { keyboard, .. }
                    ) if *is_password != (*keyboard == KeyboardKind::Password)
                )
        });
        if needs_recreate {
            self.destroy(state.id);
        }

        if let Some(entry) = self.controls.get_mut(&state.id) {
            let ns_view = entry.view.as_ns_view();
            ns_view.setFrame(cocoa_rect);
            ns_view.setHidden(!state.visible);
            update_control_props(entry, state);
            return Ok(());
        }

        let created = create_appkit_view(mtm, cocoa_rect, &state.descriptor.kind);
        let ns_view = created.as_ns_view();
        ns_view.setHidden(!state.visible);
        let parent = self.parent_view()?;
        parent.addSubview(ns_view);
        self.controls.insert(
            state.id,
            LiveControlEntry {
                kind_tag,
                view: created,
                revision: state.descriptor.sync_revision,
            },
        );
        Ok(())
    }

    pub(super) fn destroy(&mut self, id: WidgetId) {
        if let Some(entry) = self.controls.remove(&id) {
            entry.view.as_ns_view().removeFromSuperview();
        }
    }

    pub(super) fn drain_events(&mut self) -> Vec<NativeControlEvent> {
        let mut events = Vec::new();
        let mut ids: Vec<WidgetId> = self.controls.keys().copied().collect();
        ids.sort_by_key(|id| id.as_u64());

        for id in ids {
            let Some(entry) = self.controls.get_mut(&id) else {
                continue;
            };
            match &mut entry.view {
                HostedAppKitView::TextField {
                    view, last_value, ..
                } => {
                    let cur = view.stringValue().to_string();
                    if cur != *last_value {
                        *last_value = cur.clone();
                        entry.revision = entry.revision.saturating_add(1);
                        events.push(NativeControlEvent::TextChanged {
                            widget_id: id,
                            value: cur,
                            revision: entry.revision,
                        });
                    }
                }
                HostedAppKitView::NumberField {
                    view,
                    min,
                    max,
                    last_value,
                    ..
                } => {
                    if let Ok(parsed) = view.stringValue().to_string().trim().parse::<f64>()
                        && parsed.is_finite()
                    {
                        let clamped = parsed.clamp(*min, *max);
                        if (clamped - *last_value).abs() > 1e-6 {
                            *last_value = clamped;
                            entry.revision = entry.revision.saturating_add(1);
                            events.push(NativeControlEvent::NumberChanged {
                                widget_id: id,
                                value: clamped,
                                revision: entry.revision,
                            });
                        }
                    }
                }
                HostedAppKitView::TextArea { view, last_value } => {
                    let cur = view.string().to_string();
                    if cur != *last_value {
                        *last_value = cur.clone();
                        entry.revision = entry.revision.saturating_add(1);
                        events.push(NativeControlEvent::TextChanged {
                            widget_id: id,
                            value: cur,
                            revision: entry.revision,
                        });
                    }
                }
                HostedAppKitView::DatePicker { view, last_ymd } => {
                    let date = view.dateValue();
                    let cal = NSCalendar::currentCalendar();
                    let units = NSCalendarUnit::Year
                        .union(NSCalendarUnit::Month)
                        .union(NSCalendarUnit::Day);
                    let comps = cal.components_fromDate(units, &date);
                    let ymd = (
                        comps.year() as i32,
                        comps.month().clamp(1, 12) as u8,
                        comps.day().clamp(1, 31) as u8,
                    );
                    if ymd != *last_ymd {
                        *last_ymd = ymd;
                        entry.revision = entry.revision.saturating_add(1);
                        events.push(NativeControlEvent::DateChanged {
                            widget_id: id,
                            year: ymd.0,
                            month: ymd.1,
                            day: ymd.2,
                            revision: entry.revision,
                        });
                    }
                }
                HostedAppKitView::Select {
                    view,
                    options,
                    last_value,
                } => {
                    let idx = view.indexOfSelectedItem();
                    if idx >= 0
                        && let Some(opt) = options.get(idx as usize)
                        && opt.value != *last_value
                    {
                        *last_value = opt.value.clone();
                        entry.revision = entry.revision.saturating_add(1);
                        events.push(NativeControlEvent::SelectionChanged {
                            widget_id: id,
                            value: opt.value.clone(),
                            revision: entry.revision,
                        });
                    }
                }
                HostedAppKitView::Switch { view, last_checked } => {
                    let is_on = view.state() == NSControlStateValueOn;
                    if is_on != *last_checked {
                        *last_checked = is_on;
                        entry.revision = entry.revision.saturating_add(1);
                        events.push(NativeControlEvent::SwitchToggled {
                            widget_id: id,
                            checked: is_on,
                            revision: entry.revision,
                        });
                    }
                }
            }
        }
        events
    }

    fn main_thread_marker(&self) -> Result<MainThreadMarker, NativeIslandError> {
        MainThreadMarker::new().ok_or_else(|| NativeIslandError::PlatformCallFailed {
            op: "appkit_control_registry",
            detail: "AppKit native controls must run on the macOS main thread".into(),
        })
    }

    fn parent_view(&self) -> Result<&NSView, NativeIslandError> {
        if self.parent_view_ptr.is_null() {
            return Err(NativeIslandError::PlatformCallFailed {
                op: "appkit_control_registry",
                detail: "parent NSView pointer is null".into(),
            });
        }
        Ok(unsafe { &*(self.parent_view_ptr.cast::<NSView>()) })
    }
}
