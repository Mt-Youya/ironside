//! Tactile editorial native UI component for Daypulse (Ticket 06).

mod today;

use ironside_core::component::{BuildContext, Component, Event, EventPropagation, WidgetNode};
use ironside_core::geometry::Insets;
use ironside_core::native_control::NativeControlEvent;
use ironside_core::style::{
    Color, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Overflow, Style,
};
use ironside_reactivity::Signal;

use super::chrome::{build_floating_bottom_bar, pump_animations};
use super::model::{DaypulseState, DaypulseTab};
use super::sheet::build_log_session_sheet;
use super::views_secondary::{build_history_archive, build_shelf_carousel, build_weekly_recap};
use today::{build_daily_log_strip, build_hero_summary_card, build_today_sessions};

/// Interactive tactile flagship component backed by reactive [`DaypulseState`].
pub struct DaypulseApp {
    state: Signal<DaypulseState>,
}

impl Default for DaypulseApp {
    fn default() -> Self {
        Self::new()
    }
}

impl DaypulseApp {
    pub fn new() -> Self {
        Self {
            state: Signal::new(DaypulseState::with_sample_data()),
        }
    }

    pub fn state_signal(&self) -> Signal<DaypulseState> {
        self.state.clone()
    }
}

impl Component for DaypulseApp {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let nav_sig = self.state.clone();
        ctx.on_event(move |ev: &Event| {
            if let Event::NativeControl(NativeControlEvent::SelectionChanged { value, .. }) = ev {
                let handled = match value.as_str() {
                    "tab:today" => {
                        nav_sig.update(|s| s.switch_tab(DaypulseTab::Today));
                        true
                    }
                    "tab:sheet" => {
                        nav_sig.update(DaypulseState::toggle_log_sheet);
                        true
                    }
                    "tab:shelf" => {
                        nav_sig.update(|s| s.switch_tab(DaypulseTab::MyShelf));
                        true
                    }
                    "tab:history" => {
                        nav_sig.update(|s| s.switch_tab(DaypulseTab::History));
                        true
                    }
                    _ => false,
                };
                if handled {
                    pump_animations(nav_sig.clone());
                    return EventPropagation::Stop;
                }
            }
            EventPropagation::Continue
        });

        let tokens = ironside_widget::current_theme_tokens();
        let is_dark = tokens.surface_canvas.r < 128;
        let (canvas_bg, card_muted, ink, sub_ink, pill_bg, pill_fg) = if is_dark {
            (
                Color::rgb(16, 20, 28),
                Color::rgb(28, 34, 46),
                Color::rgb(245, 247, 250),
                Color::rgb(156, 163, 175),
                Color::rgb(248, 214, 99),
                Color::rgb(17, 17, 17),
            )
        } else {
            (
                Color::rgb(255, 255, 255),
                Color::rgb(245, 245, 243),
                Color::rgb(17, 17, 17),
                Color::rgb(112, 112, 118),
                Color::rgb(17, 17, 17),
                Color::rgb(255, 255, 255),
            )
        };

        let snapshot = self.state.get();
        if snapshot.has_active_animation() {
            pump_animations(self.state.clone());
        }
        let mut content_children = Vec::new();
        match snapshot.active_tab {
            DaypulseTab::Today => {
                content_children.push(build_hero_summary_card(&snapshot, self.state.clone()));
                content_children.push(build_daily_log_strip(
                    &snapshot,
                    ink,
                    sub_ink,
                    card_muted,
                    self.state.clone(),
                ));
                content_children.push(build_today_sessions(&snapshot, ink, sub_ink, card_muted));
            }
            DaypulseTab::MyShelf => {
                content_children.push(build_shelf_carousel(
                    &snapshot,
                    ink,
                    sub_ink,
                    card_muted,
                    pill_bg,
                    self.state.clone(),
                ));
            }
            DaypulseTab::WeeklyRecap => {
                content_children.push(build_weekly_recap(&snapshot, ink, sub_ink, card_muted));
            }
            DaypulseTab::History => {
                content_children.push(build_history_archive(&snapshot, ink, sub_ink, card_muted));
            }
        }
        let sheet_open = snapshot.log_sheet.is_open() || snapshot.log_sheet.progress() > 0.02;

        let main_scroll = WidgetNode::container(content_children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 14.0,
                cross_align: FlexAlign::Stretch,
                ..FlexLayout::default()
            })),
            width_percent: Some(100.0),
            height_percent: Some(100.0),
            min_height: Some(0.0),
            padding: Some(Insets::new(10.0, 16.0, 132.0, 16.0)),
            overflow_x: Some(Overflow::Clip),
            overflow_y: Some(Overflow::Auto),
            ..Style::empty()
        });

        let bottom_bar = build_floating_bottom_bar(
            &snapshot,
            card_muted,
            ink,
            pill_bg,
            pill_fg,
            self.state.clone(),
        );

        let floating_dock = WidgetNode::container(vec![bottom_bar]).with_style(Style {
            position: Some(ironside_core::style::Position::Absolute),
            inset: Some(Insets::new(None, Some(16.0), Some(24.0), Some(16.0))),
            ..Style::empty()
        });

        let mut root_layers = vec![main_scroll];
        if sheet_open {
            let sheet_node = build_log_session_sheet(
                &snapshot,
                ink,
                sub_ink,
                card_muted,
                pill_bg,
                pill_fg,
                self.state.clone(),
            );
            root_layers.push(sheet_node);
        } else if ironside_core::viewport::current_target_platform().is_ios() {
            // iOS hosts the native Liquid Glass / UIVisualEffectView TabBar (`IronsideGlassTabBar`);
            // keep a zero-height Position::Absolute sentinel so edge-to-edge bottom bleed stays active.
            root_layers.push(WidgetNode::container(Vec::new()).with_style(Style {
                position: Some(ironside_core::style::Position::Absolute),
                inset: Some(Insets::new(None, Some(0.0), Some(0.0), Some(0.0))),
                height: Some(0.0),
                ..Style::empty()
            }));
        } else {
            root_layers.push(floating_dock);
        }

        WidgetNode::container(root_layers).with_style(Style {
            layout: Some(LayoutMode::Stack(ironside_core::style::StackLayout {
                align: ironside_core::style::StackAlign::TopStart,
            })),
            background_color: Some(canvas_bg),
            overflow: Some(Overflow::Clip),
            width_percent: Some(100.0),
            height_percent: Some(100.0),
            ..Style::empty()
        })
    }
}
