//! Floating bottom pill navigation bar and tactile pill button component for Daypulse.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ironside_core::component::{
    BuildContext, Component, Event, EventPropagation, PointerButton, PointerEventKind, WidgetNode,
};
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Color, FlexAlign, FlexDirection, FlexLayout, FontWeight, LayoutMode, Style,
};
use ironside_engine::runtime::schedule_unowned_timer;
use ironside_reactivity::Signal;

use super::model::{DaypulseState, DaypulseTab};

thread_local! {
    static ANIM_PUMP_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// Starts a deduplicated recursive 120Hz (8ms) Sans-I/O timer pump owned by the runtime (not any
/// transient child button widget) so rebuilding buttons or cards never cancels active spring motion.
pub(super) fn pump_animations(sig: Signal<DaypulseState>) {
    if ANIM_PUMP_PENDING.with(|f| f.replace(true)) {
        return;
    }
    let scheduled = schedule_unowned_timer(Duration::from_millis(8), move || {
        ANIM_PUMP_PENDING.with(|f| f.set(false));
        let mut keep_going = false;
        sig.update(|s| {
            s.step_animations(8);
            keep_going = s.has_active_animation();
        });
        if keep_going {
            pump_animations(sig);
        }
    });
    if scheduled.is_none() {
        ANIM_PUMP_PENDING.with(|f| f.set(false));
    }
}

pub(super) struct TapPill {
    label: String,
    bg: Color,
    fg: Color,
    on_tap: Rc<dyn Fn()>,
}

impl TapPill {
    pub(super) fn node(
        label: impl Into<String>,
        bg: Color,
        fg: Color,
        on_tap: impl Fn() + 'static,
    ) -> WidgetNode {
        WidgetNode::component(Self {
            label: label.into(),
            bg,
            fg,
            on_tap: Rc::new(on_tap),
        })
    }
}

impl Component for TapPill {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let on_tap = Rc::clone(&self.on_tap);
        ctx.on_event(move |ev: &Event| {
            if matches!(
                ev,
                Event::Pointer(p)
                    if p.kind == PointerEventKind::Down && p.button == PointerButton::Left
            ) {
                on_tap();
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });
        WidgetNode::container(vec![WidgetNode::text(self.label.clone()).with_style(
            Style {
                color: Some(self.fg),
                font_size: Some(13.0),
                font_weight: Some(FontWeight::Bold),
                ..Style::empty()
            },
        )])
        .with_style(Style {
            background_color: Some(self.bg),
            corner_radius: Some(18.0),
            padding: Some(Insets::new(8.0, 14.0, 8.0, 14.0)),
            flex_shrink: Some(0.0),
            ..Style::empty()
        })
    }
}

pub(super) fn tap_pill(
    label: &str,
    bg: Color,
    fg: Color,
    on_tap: impl Fn() + 'static,
) -> WidgetNode {
    TapPill::node(label, bg, fg, on_tap)
}

pub(super) fn build_floating_bottom_bar(
    state: &DaypulseState,
    card_muted: Color,
    ink: Color,
    pill_bg: Color,
    pill_fg: Color,
    sig: Signal<DaypulseState>,
) -> WidgetNode {
    let s1 = sig.clone();
    let s2 = sig.clone();
    let s3 = sig.clone();
    let s4 = sig;
    WidgetNode::container(vec![
        tap_pill(
            "Today",
            if state.active_tab == DaypulseTab::Today {
                pill_bg
            } else {
                card_muted
            },
            if state.active_tab == DaypulseTab::Today {
                pill_fg
            } else {
                ink
            },
            move || {
                s1.update(|s| s.switch_tab(DaypulseTab::Today));
                pump_animations(s1.clone());
            },
        ),
        tap_pill("+", pill_bg, pill_fg, move || {
            s2.update(DaypulseState::toggle_log_sheet);
            pump_animations(s2.clone());
        }),
        tap_pill(
            "My shelf",
            if state.active_tab == DaypulseTab::MyShelf {
                pill_bg
            } else {
                card_muted
            },
            if state.active_tab == DaypulseTab::MyShelf {
                pill_fg
            } else {
                ink
            },
            move || {
                s3.update(|s| s.switch_tab(DaypulseTab::MyShelf));
                pump_animations(s3.clone());
            },
        ),
        tap_pill(
            "10k",
            if state.active_tab == DaypulseTab::History {
                pill_bg
            } else {
                card_muted
            },
            if state.active_tab == DaypulseTab::History {
                pill_fg
            } else {
                ink
            },
            move || {
                s4.update(|s| s.switch_tab(DaypulseTab::History));
                pump_animations(s4.clone());
            },
        ),
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            gap: 8.0,
            main_align: FlexAlign::SpaceBetween,
            cross_align: FlexAlign::Center,
        })),
        background_color: Some(if ink.r < 128 {
            Color::rgb(255, 255, 255)
        } else {
            Color::rgb(28, 34, 46)
        }),
        border: Some(ironside_core::style::Border {
            width: 1.0,
            color: if ink.r < 128 {
                Color::rgba(17, 17, 17, 28)
            } else {
                Color::rgba(255, 255, 255, 34)
            },
            style: ironside_core::style::BorderStyle::Solid,
        }),
        corner_radius: Some(30.0),
        padding: Some(Insets::new(8.0, 12.0, 8.0, 12.0)),
        width_percent: Some(100.0),
        flex_shrink: Some(0.0),
        ..Style::empty()
    })
}
