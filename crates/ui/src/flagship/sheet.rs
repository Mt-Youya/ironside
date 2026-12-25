//! Elastic log-session composer sheet combining GPU-drawn hobby chips with real `.native()`
//! controls (`TextInput`, `NumberInput`, `DatePicker`, `Switch`) per ADR-0041.

use ironside_core::component::{
    BuildContext, Component, Event, EventPropagation, PointerButton, PointerEventKind, WidgetNode,
};
use ironside_core::geometry::{Insets, Transform};
use ironside_core::native_control::{KeyboardKind, ReturnKeyKind};
use ironside_core::semantic::SemanticKey;
use ironside_core::style::{
    Color, FlexAlign, FlexDirection, FlexLayout, FlexWrap, FontWeight, LayoutMode, Style,
};
use ironside_core::text::TextEditor;
use ironside_reactivity::Signal;
use ironside_widget::{DatePicker, NumberInput, SimpleDate, Switch, TextInput};

use super::chrome::{pump_animations, tap_pill};
use super::model::{DaypulseState, HobbyCategory};

struct NativeSessionForm {
    sig: Signal<DaypulseState>,
    ink: Color,
    card_muted: Color,
    pill_bg: Color,
    pill_fg: Color,
}

impl Component for NativeSessionForm {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let initial = self.sig.get();
        let title_ed = ctx.use_state("daypulse_native_title", || {
            let mut ed = TextEditor::new();
            ed.text = initial.draft_title.clone();
            ed.cursor_position = ed.text.len();
            Signal::new(ed)
        });
        let duration_sig = ctx.use_state("daypulse_native_duration", || {
            Signal::new(f64::from(initial.draft_duration_min))
        });
        let date_sig = ctx.use_state("daypulse_native_date", || {
            Signal::new(SimpleDate::new(2026, 12, 25))
        });
        let remind_sig = ctx.use_state("daypulse_native_remind", || Signal::new(true));

        let sig_for_title = self.sig.clone();
        let sig_for_submit = self.sig.clone();
        let title_input = TextInput::new(title_ed.clone())
            .placeholder("Session title...")
            .width(325.0)
            .height(42.0)
            .keyboard_kind(KeyboardKind::Default)
            .return_key(ReturnKeyKind::Done)
            .semantic_key(SemanticKey::new("daypulse/sheet/title").expect("valid key"))
            .label("Session title")
            .on_change(move |val| {
                sig_for_title.update(|s| s.draft_title = val.to_string());
            })
            .on_submit(move |val| {
                sig_for_submit.update(|s| {
                    let cat = s.draft_category;
                    let dur = s.draft_duration_min;
                    s.log_session(
                        cat,
                        val.to_string(),
                        "Logged via native input".into(),
                        dur,
                        0,
                    );
                });
            })
            .native();

        let sig_for_dur = self.sig.clone();
        let duration_input = NumberInput::new(duration_sig.clone(), 5.0, 240.0)
            .step(5.0)
            .precision(0)
            .semantic_key(SemanticKey::new("daypulse/sheet/duration").expect("valid key"))
            .label("Minutes")
            .on_change(move |val| {
                sig_for_dur.update(|s| s.draft_duration_min = val.round().clamp(5.0, 240.0) as u32);
            })
            .native();

        let date_picker = DatePicker::new(date_sig)
            .width(126.0)
            .semantic_key(SemanticKey::new("daypulse/sheet/date").expect("valid key"))
            .label("Date")
            .native();

        let remind_switch = Switch::new("Remind", remind_sig)
            .semantic_key(SemanticKey::new("daypulse/sheet/remind").expect("valid key"))
            .native();

        let mut cat_chips = Vec::new();
        for cat in HobbyCategory::ALL {
            let cat_sig = self.sig.clone();
            let active = initial.draft_category == cat;
            cat_chips.push(tap_pill(
                cat.label(),
                if active {
                    self.pill_bg
                } else {
                    self.card_muted
                },
                if active { self.pill_fg } else { self.ink },
                move || cat_sig.update(|s| s.draft_category = cat),
            ));
        }

        let mut duration_chips = Vec::new();
        for mins in [15_u32, 30, 45, 60] {
            let chip_sig = self.sig.clone();
            let dur_mirror = duration_sig.clone();
            let active = initial.draft_duration_min == mins;
            duration_chips.push(tap_pill(
                &format!("{mins}m"),
                if active {
                    self.pill_bg
                } else {
                    self.card_muted
                },
                if active { self.pill_fg } else { self.ink },
                move || {
                    dur_mirror.set(f64::from(mins));
                    chip_sig.update(|s| s.draft_duration_min = mins);
                },
            ));
        }

        let save_sig = self.sig.clone();
        let reset_ed = title_ed;
        let save_btn = tap_pill("✓ Log session", self.pill_bg, self.pill_fg, move || {
            save_sig.update(|s| {
                let title = s.draft_title.clone();
                let cat = s.draft_category;
                let dur = s.draft_duration_min;
                s.log_session(cat, title, "Logged on device".into(), dur, 0);
            });
            reset_ed.update(|ed| {
                ed.text.clear();
                ed.cursor_position = 0;
                ed.selection_start = 0;
                ed.selection_end = 0;
            });
        });

        let close_sig = self.sig.clone();
        let close_btn = tap_pill("×", self.card_muted, self.ink, move || {
            close_sig.update(DaypulseState::toggle_log_sheet);
            pump_animations(close_sig.clone());
        });

        let grab_handle =
            WidgetNode::container(vec![WidgetNode::container(Vec::new()).with_style(Style {
                background_color: Some(Color::rgba(255, 255, 255, 130)),
                corner_radius: Some(3.0),
                width: Some(38.0),
                height: Some(5.0),
                ..Style::empty()
            })])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    main_align: FlexAlign::Center,
                    cross_align: FlexAlign::Center,
                    ..FlexLayout::default()
                })),
                width_percent: Some(100.0),
                ..Style::empty()
            });

        let header_row = WidgetNode::container(vec![
            WidgetNode::text("New session").with_style(Style {
                color: Some(initial.draft_category.text_on_accent()),
                font_size: Some(20.0),
                font_weight: Some(FontWeight::Bold),
                ..Style::empty()
            }),
            close_btn,
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                main_align: FlexAlign::SpaceBetween,
                cross_align: FlexAlign::Center,
                ..FlexLayout::default()
            })),
            width_percent: Some(100.0),
            ..Style::empty()
        });

        let controls_row = WidgetNode::container(vec![
            WidgetNode::container(vec![
                WidgetNode::component(duration_input),
                WidgetNode::text("min").with_style(Style {
                    color: Some(initial.draft_category.text_on_accent()),
                    font_size: Some(13.0),
                    font_weight: Some(FontWeight::Bold),
                    ..Style::empty()
                }),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    gap: 6.0,
                    cross_align: FlexAlign::Center,
                    ..FlexLayout::default()
                })),
                ..Style::empty()
            }),
            WidgetNode::component(date_picker),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                gap: 10.0,
                main_align: FlexAlign::SpaceBetween,
                cross_align: FlexAlign::Center,
            })),
            width_percent: Some(100.0),
            ..Style::empty()
        });

        let footer_row = WidgetNode::container(vec![
            WidgetNode::container(vec![
                WidgetNode::text("Daily reminder").with_style(Style {
                    color: Some(initial.draft_category.text_on_accent()),
                    font_size: Some(13.0),
                    font_weight: Some(FontWeight::Bold),
                    ..Style::empty()
                }),
                WidgetNode::component(remind_switch),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    gap: 8.0,
                    cross_align: FlexAlign::Center,
                    ..FlexLayout::default()
                })),
                ..Style::empty()
            }),
            save_btn,
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                main_align: FlexAlign::SpaceBetween,
                cross_align: FlexAlign::Center,
                gap: 8.0,
            })),
            width_percent: Some(100.0),
            ..Style::empty()
        });

        let p = initial.log_sheet.progress().clamp(0.0, 1.0);
        let slide_y = (1.0 - p) * 460.0;
        let scrim_alpha = (p * 125.0).round() as u8;

        let card = WidgetNode::container(vec![
            grab_handle,
            header_row,
            WidgetNode::container(cat_chips).with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    gap: 6.0,
                    ..FlexLayout::default()
                })),
                flex_wrap: Some(FlexWrap::Wrap),
                ..Style::empty()
            }),
            WidgetNode::component(title_input),
            WidgetNode::container(duration_chips).with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    gap: 8.0,
                    ..FlexLayout::default()
                })),
                flex_wrap: Some(FlexWrap::Wrap),
                ..Style::empty()
            }),
            controls_row,
            footer_row,
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 12.0,
                ..FlexLayout::default()
            })),
            background_color: Some(initial.draft_category.accent_color()),
            corner_radius: Some(28.0),
            padding: Some(Insets::new(12.0, 20.0, 38.0, 20.0)),
            width_percent: Some(100.0),
            flex_shrink: Some(0.0),
            transform: Some(Transform::translate(0.0, slide_y)),
            ..Style::empty()
        });

        let dismiss_sig = self.sig.clone();
        let scrim_dismiss = WidgetNode::component(ScrimDismissBackdrop { sig: dismiss_sig });

        WidgetNode::container(vec![scrim_dismiss, card]).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                main_align: FlexAlign::End,
                cross_align: FlexAlign::Stretch,
                ..FlexLayout::default()
            })),
            background_color: Some(Color::rgba(0, 0, 0, scrim_alpha)),
            position: Some(ironside_core::style::Position::Absolute),
            inset: Some(Insets::new(Some(0.0), Some(0.0), Some(0.0), Some(0.0))),
            ..Style::empty()
        })
    }
}

struct ScrimDismissBackdrop {
    sig: Signal<DaypulseState>,
}

impl Component for ScrimDismissBackdrop {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let sig = self.sig.clone();
        ctx.on_event(move |ev: &Event| {
            if matches!(
                ev,
                Event::Pointer(p)
                    if p.kind == PointerEventKind::Down && p.button == PointerButton::Left
            ) {
                sig.update(|s| {
                    if s.log_sheet.is_open() {
                        s.toggle_log_sheet();
                    }
                });
                pump_animations(sig.clone());
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });
        WidgetNode::container(Vec::new()).with_style(Style {
            flex_grow: Some(1.0),
            width_percent: Some(100.0),
            ..Style::empty()
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_log_session_sheet(
    _state: &DaypulseState,
    ink: Color,
    _sub_ink: Color,
    card_muted: Color,
    pill_bg: Color,
    pill_fg: Color,
    sig: Signal<DaypulseState>,
) -> WidgetNode {
    WidgetNode::component(NativeSessionForm {
        sig,
        ink,
        card_muted,
        pill_bg,
        pill_fg,
    })
}
