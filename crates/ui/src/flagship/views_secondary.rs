//! Secondary views for Daypulse: interactive 120Hz `My shelf` Coverflow carousel,
//! `Weekly recap`, and 10k `History`.

use ironside_core::component::{
    BuildContext, Component, Event, EventPropagation, PointerButton, PointerEventKind, WidgetNode,
};
use ironside_core::geometry::{Insets, Transform};
use ironside_core::style::{
    Color, FlexAlign, FlexDirection, FlexLayout, FontWeight, LayoutMode, Overflow, Position,
    StackAlign, StackLayout, Style,
};
use ironside_engine::runtime::{release_pointer_capture, request_pointer_capture};
use ironside_reactivity::Signal;

use super::chrome::{pump_animations, tap_pill};
use super::model::{DaypulseState, HobbyCategory};

struct InteractiveShelfDeck {
    sig: Signal<DaypulseState>,
}

impl Component for InteractiveShelfDeck {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let drag_start_x = ctx.use_state("shelf_drag_x", || Signal::new(None::<f32>));
        let last_x = ctx.use_state("shelf_last_x", || Signal::new(0.0_f32));
        let last_dx = ctx.use_state("shelf_last_dx", || Signal::new(0.0_f32));

        let deck_id = ctx.widget_id();
        let sig = self.sig.clone();
        ctx.on_event(move |ev: &Event| match ev {
            Event::Pointer(p)
                if p.kind == PointerEventKind::Down && p.button == PointerButton::Left =>
            {
                request_pointer_capture(p.pointer_id, deck_id);
                drag_start_x.set(Some(p.position.0));
                last_x.set(p.position.0);
                last_dx.set(0.0);
                EventPropagation::Stop
            }
            Event::Pointer(p) if p.kind == PointerEventKind::Move => {
                if drag_start_x.get().is_some() {
                    let dx = p.position.0 - last_x.get();
                    last_x.set(p.position.0);
                    last_dx.set(dx);
                    sig.update(|s| {
                        let now = s.anim_clock_ms;
                        s.shelf_carousel.drag_by(dx, 240.0, now);
                    });
                    return EventPropagation::Stop;
                }
                EventPropagation::Continue
            }
            Event::Pointer(p)
                if matches!(p.kind, PointerEventKind::Up | PointerEventKind::Cancel) =>
            {
                if drag_start_x.get().is_some() {
                    release_pointer_capture(p.pointer_id);
                    drag_start_x.set(None);
                    let velocity = (last_dx.get() * 60.0).clamp(-1200.0, 1200.0);
                    sig.update(|s| {
                        let now = s.anim_clock_ms;
                        s.shelf_carousel.release(velocity, 240.0, now);
                    });
                    pump_animations(sig.clone());
                    return EventPropagation::Stop;
                }
                EventPropagation::Continue
            }
            _ => EventPropagation::Continue,
        });

        let state = self.sig.get();
        let mut ordered: Vec<(usize, i32)> = (0..HobbyCategory::ALL.len())
            .map(|idx| (idx, state.shelf_carousel.card_pose(idx).z_order))
            .collect();
        ordered.sort_by_key(|&(_, z)| z);

        let cards: Vec<WidgetNode> = ordered
            .into_iter()
            .map(|(idx, _)| {
                let cat = HobbyCategory::ALL[idx];
                let pose = state.shelf_carousel.card_pose(idx);
                let count = state.sessions.iter().filter(|s| s.category == cat).count();
                let mins: u32 = state
                    .sessions
                    .iter()
                    .filter(|s| s.category == cat)
                    .map(|s| s.duration_min)
                    .sum();
                let tx = pose.offset_x_ratio * 245.0;
                let ty = (1.0 - pose.scale) * 85.0;
                let card_w = (236.0 * pose.scale).round();
                let card_h = (224.0 * pose.scale).round();

                WidgetNode::container(vec![
                    WidgetNode::text(format!("{} ↗", cat.volume_label())).with_style(Style {
                        color: Some(cat.text_on_accent()),
                        font_size: Some(12.0),
                        font_weight: Some(FontWeight::Bold),
                        ..Style::empty()
                    }),
                    WidgetNode::text(cat.label()).with_style(Style {
                        color: Some(cat.text_on_accent()),
                        font_size: Some(30.0),
                        font_weight: Some(FontWeight::Bold),
                        ..Style::empty()
                    }),
                    WidgetNode::container(vec![
                        WidgetNode::text(state.format_session_count(count)).with_style(Style {
                            color: Some(cat.text_on_accent()),
                            font_size: Some(13.0),
                            font_weight: Some(FontWeight::Medium),
                            min_width: Some(88.0),
                            flex_shrink: Some(0.0),
                            ..Style::empty()
                        }),
                        WidgetNode::text(DaypulseState::format_duration(mins)).with_style(Style {
                            color: Some(cat.text_on_accent()),
                            font_size: Some(13.0),
                            font_weight: Some(FontWeight::Bold),
                            flex_shrink: Some(0.0),
                            ..Style::empty()
                        }),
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
                    }),
                ])
                .with_style(Style {
                    layout: Some(LayoutMode::Flex(FlexLayout {
                        direction: FlexDirection::Column,
                        main_align: FlexAlign::SpaceBetween,
                        gap: 10.0,
                        ..FlexLayout::default()
                    })),
                    background_color: Some(cat.accent_color()),
                    corner_radius: Some(24.0),
                    padding: Some(Insets::all(20.0)),
                    width: Some(card_w),
                    min_width: Some(card_w),
                    height: Some(card_h),
                    flex_shrink: Some(0.0),
                    opacity: Some(pose.opacity),
                    transform: Some(Transform::translate(tx, ty)),
                    position: Some(Position::Relative),
                    ..Style::empty()
                })
            })
            .collect();

        WidgetNode::container(cards).with_style(Style {
            layout: Some(LayoutMode::Stack(StackLayout {
                align: StackAlign::Center,
            })),
            width_percent: Some(100.0),
            height: Some(244.0),
            overflow: Some(Overflow::Clip),
            flex_shrink: Some(0.0),
            ..Style::empty()
        })
    }
}

pub(super) fn build_shelf_carousel(
    state: &DaypulseState,
    ink: Color,
    sub_ink: Color,
    card_muted: Color,
    pill_bg: Color,
    sig: Signal<DaypulseState>,
) -> WidgetNode {
    let active_idx = state.shelf_carousel.active_index();
    let active_cat = HobbyCategory::ALL[active_idx];

    let prev_sig = sig.clone();
    let next_sig = sig.clone();
    let mut dots = vec![tap_pill("<", card_muted, ink, move || {
        prev_sig.update(|s| {
            let next = s.shelf_carousel.active_index().saturating_sub(1);
            s.select_shelf(next);
        });
        pump_animations(prev_sig.clone());
    })];
    for idx in 0..HobbyCategory::ALL.len() {
        let w = state.shelf_carousel.pagination_dot_width(idx);
        let proximity =
            (1.0 - (idx as f32 - state.shelf_carousel.position()).abs()).clamp(0.0, 1.0);
        dots.push(WidgetNode::container(Vec::new()).with_style(Style {
            background_color: Some(if proximity > 0.5 { pill_bg } else { sub_ink }),
            corner_radius: Some(4.0),
            width: Some(w),
            height: Some(6.0),
            ..Style::empty()
        }));
    }
    dots.push(tap_pill(">", card_muted, ink, move || {
        next_sig.update(|s| {
            let next = (s.shelf_carousel.active_index() + 1).min(HobbyCategory::ALL.len() - 1);
            s.select_shelf(next);
        });
        pump_animations(next_sig.clone());
    }));

    let pager = WidgetNode::container(dots).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Row,
            gap: 8.0,
            main_align: FlexAlign::Center,
            cross_align: FlexAlign::Center,
        })),
        ..Style::empty()
    });

    let mut collection_rows = vec![WidgetNode::text("In this collection").with_style(Style {
        color: Some(ink),
        font_size: Some(16.0),
        font_weight: Some(FontWeight::Bold),
        ..Style::empty()
    })];
    for entry in state.sessions.iter().filter(|s| s.category == active_cat) {
        collection_rows.push(
            WidgetNode::container(vec![
                WidgetNode::text(entry.title.clone()).with_style(Style {
                    color: Some(ink),
                    font_size: Some(14.0),
                    font_weight: Some(FontWeight::Bold),
                    ..Style::empty()
                }),
                WidgetNode::text(DaypulseState::format_duration(entry.duration_min)).with_style(
                    Style {
                        color: Some(sub_ink),
                        font_size: Some(13.0),
                        ..Style::empty()
                    },
                ),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    main_align: FlexAlign::SpaceBetween,
                    cross_align: FlexAlign::Center,
                    ..FlexLayout::default()
                })),
                background_color: Some(card_muted),
                corner_radius: Some(14.0),
                padding: Some(Insets::new(12.0, 14.0, 12.0, 14.0)),
                width_percent: Some(100.0),
                flex_shrink: Some(0.0),
                ..Style::empty()
            }),
        );
    }

    WidgetNode::container(vec![
        WidgetNode::text("My shelf").with_style(Style {
            color: Some(ink),
            font_size: Some(26.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
        WidgetNode::component(InteractiveShelfDeck { sig }),
        pager,
        WidgetNode::container(collection_rows).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 8.0,
                cross_align: FlexAlign::Stretch,
                ..FlexLayout::default()
            })),
            width_percent: Some(100.0),
            ..Style::empty()
        }),
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 14.0,
            ..FlexLayout::default()
        })),
        flex_shrink: Some(0.0),
        ..Style::empty()
    })
}

pub(super) fn build_weekly_recap(
    state: &DaypulseState,
    ink: Color,
    sub_ink: Color,
    card_muted: Color,
) -> WidgetNode {
    let mut rows = vec![
        WidgetNode::text("Time by hobby (FLIP Ranked)").with_style(Style {
            color: Some(ink),
            font_size: Some(20.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
    ];
    let ranked = state.category_totals_ranked();
    let max_m = ranked.first().map_or(1, |r| r.1.max(1));
    for (cat, mins, count) in ranked {
        let bar_w = ((f32::from(mins as u16) / f32::from(max_m as u16)) * 260.0).clamp(24.0, 260.0);
        rows.push(
            WidgetNode::container(vec![
                WidgetNode::text(format!(
                    "{} · {} ({})",
                    cat.label(),
                    DaypulseState::format_duration(mins),
                    state.format_session_count(count)
                ))
                .with_style(Style {
                    color: Some(ink),
                    font_size: Some(14.0),
                    font_weight: Some(FontWeight::Bold),
                    ..Style::empty()
                }),
                WidgetNode::container(Vec::new()).with_style(Style {
                    background_color: Some(cat.accent_color()),
                    corner_radius: Some(4.0),
                    height: Some(8.0),
                    width: Some(bar_w),
                    ..Style::empty()
                }),
                WidgetNode::text(format!("{} volume", cat.volume_label())).with_style(Style {
                    color: Some(sub_ink),
                    font_size: Some(11.0),
                    ..Style::empty()
                }),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Column,
                    gap: 6.0,
                    ..FlexLayout::default()
                })),
                background_color: Some(card_muted),
                corner_radius: Some(14.0),
                padding: Some(Insets::all(12.0)),
                flex_shrink: Some(0.0),
                ..Style::empty()
            }),
        );
    }
    WidgetNode::container(rows).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 10.0,
            ..FlexLayout::default()
        })),
        flex_shrink: Some(0.0),
        ..Style::empty()
    })
}

pub(super) fn build_history_archive(
    state: &DaypulseState,
    ink: Color,
    sub_ink: Color,
    card_muted: Color,
) -> WidgetNode {
    let win = state.history_window_semantics(520.0);
    let mut rows = vec![
        WidgetNode::text(format!(
            "Activity log · {} items (window {}..{})",
            win.total_count, win.visible_start, win.visible_end
        ))
        .with_style(Style {
            color: Some(ink),
            font_size: Some(18.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
    ];
    for idx in win.visible_start..win.visible_end.min(win.visible_start + 8) {
        let cat = HobbyCategory::ALL[idx % HobbyCategory::ALL.len()];
        rows.push(
            WidgetNode::container(vec![
                WidgetNode::text(format!(
                    "#{} · {} session · {}m",
                    idx + 1,
                    cat.label(),
                    15 + (idx % 4) * 15
                ))
                .with_style(Style {
                    color: Some(sub_ink),
                    font_size: Some(13.0),
                    ..Style::empty()
                }),
            ])
            .with_style(Style {
                background_color: Some(card_muted),
                corner_radius: Some(12.0),
                padding: Some(Insets::all(10.0)),
                flex_shrink: Some(0.0),
                ..Style::empty()
            }),
        );
    }
    WidgetNode::container(rows).with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 8.0,
            ..FlexLayout::default()
        })),
        flex_shrink: Some(0.0),
        ..Style::empty()
    })
}
