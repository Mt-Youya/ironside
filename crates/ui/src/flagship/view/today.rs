//! Today tab sections for [`super::DaypulseApp`]: hero summary card, daily ring strip, and
//! session rows.

use ironside_core::component::{
    BuildContext, Component, Event, EventPropagation, PointerButton, PointerEventKind, WidgetNode,
};
use ironside_core::geometry::Insets;
use ironside_core::style::{
    Border, BorderStyle, Color, FlexAlign, FlexDirection, FlexLayout, FontWeight, LayoutMode,
    Overflow, Style,
};
use ironside_reactivity::Signal;

use super::super::chrome::tap_pill;
use super::super::model::{DaypulseState, DaypulseTab};

const DAYS: [(&str, &str); 7] = [
    ("Mon", "14"),
    ("Tue", "15"),
    ("Wed", "16"),
    ("Thu", "17"),
    ("Fri", "18"),
    ("Sat", "19"),
    ("Sun", "20"),
];

pub(super) fn build_hero_summary_card(
    state: &DaypulseState,
    sig: Signal<DaypulseState>,
) -> WidgetNode {
    let total = DaypulseState::format_duration(state.total_week_minutes());
    let pct = state.weekly_goal_percent();
    let awards = state.awards_unlocked();
    let fill_w = (state.goal_progress.value.clamp(0.0, 100.0) * 2.8).max(24.0);

    let recap_btn = tap_pill(
        "Recap ↗",
        Color::rgb(255, 255, 255),
        Color::rgb(17, 17, 17),
        move || {
            sig.update(|s| s.switch_tab(DaypulseTab::WeeklyRecap));
        },
    );

    let top_row = WidgetNode::container(vec![
        WidgetNode::text("● daypulse").with_style(Style {
            color: Some(Color::rgb(17, 17, 17)),
            font_size: Some(20.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
        recap_btn,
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

    let goal_track =
        WidgetNode::container(vec![WidgetNode::container(Vec::new()).with_style(Style {
            background_color: Some(Color::rgb(17, 17, 17)),
            corner_radius: Some(6.0),
            height: Some(10.0),
            width: Some(fill_w),
            ..Style::empty()
        })])
        .with_style(Style {
            background_color: Some(Color::rgba(17, 17, 17, 45)),
            corner_radius: Some(6.0),
            height: Some(10.0),
            width_percent: Some(100.0),
            overflow: Some(Overflow::Clip),
            flex_shrink: Some(0.0),
            ..Style::empty()
        });

    WidgetNode::container(vec![
        top_row,
        WidgetNode::text("THIS WEEK").with_style(Style {
            color: Some(Color::rgba(17, 17, 17, 160)),
            font_size: Some(11.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
        WidgetNode::text(total).with_style(Style {
            color: Some(Color::rgb(17, 17, 17)),
            font_size: Some(36.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
        WidgetNode::container(vec![
            WidgetNode::text(format!("✓ {awards}/4 awards")).with_style(Style {
                color: Some(Color::rgb(17, 17, 17)),
                font_size: Some(13.0),
                font_weight: Some(FontWeight::Medium),
                min_width: Some(140.0),
                flex_shrink: Some(0.0),
                ..Style::empty()
            }),
            WidgetNode::text(format!("{pct}% of 8h")).with_style(Style {
                color: Some(Color::rgba(17, 17, 17, 185)),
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
            min_height: Some(20.0),
            flex_shrink: Some(0.0),
            ..Style::empty()
        }),
        goal_track,
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 10.0,
            ..FlexLayout::default()
        })),
        background_color: Some(Color::rgb(248, 214, 99)),
        corner_radius: Some(24.0),
        padding: Some(Insets::all(18.0)),
        flex_shrink: Some(0.0),
        ..Style::empty()
    })
}

struct DayRingCell {
    idx: usize,
    weekday: &'static str,
    date_num: &'static str,
    selected: bool,
    has_logs: bool,
    ink: Color,
    sub_ink: Color,
    card_muted: Color,
    sig: Signal<DaypulseState>,
}

impl Component for DayRingCell {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        let click_sig = self.sig.clone();
        let idx = self.idx;
        ctx.on_event(move |ev: &Event| {
            if matches!(
                ev,
                Event::Pointer(p)
                    if p.kind == PointerEventKind::Down && p.button == PointerButton::Left
            ) {
                click_sig.update(|s| s.selected_day = idx);
                EventPropagation::Stop
            } else {
                EventPropagation::Continue
            }
        });

        let ring_color = if self.selected {
            Color::rgb(17, 17, 17)
        } else if self.has_logs {
            Color::rgb(235, 118, 62)
        } else {
            Color::rgba(150, 150, 155, 90)
        };
        let circle_bg = if self.selected {
            Color::rgb(17, 17, 17)
        } else {
            self.card_muted
        };
        let circle_fg = if self.selected {
            Color::rgb(255, 255, 255)
        } else {
            self.ink
        };

        WidgetNode::container(vec![
            WidgetNode::text(self.weekday).with_style(Style {
                color: Some(self.sub_ink),
                font_size: Some(11.0),
                ..Style::empty()
            }),
            WidgetNode::container(vec![WidgetNode::text(self.date_num).with_style(Style {
                color: Some(circle_fg),
                font_size: Some(12.0),
                font_weight: Some(FontWeight::Bold),
                ..Style::empty()
            })])
            .with_style(Style {
                background_color: Some(circle_bg),
                border: Some(Border {
                    width: 2.0,
                    color: ring_color,
                    style: BorderStyle::Solid,
                }),
                corner_radius: Some(16.0),
                width: Some(32.0),
                height: Some(32.0),
                layout: Some(LayoutMode::Flex(FlexLayout {
                    main_align: FlexAlign::Center,
                    cross_align: FlexAlign::Center,
                    ..FlexLayout::default()
                })),
                ..Style::empty()
            }),
        ])
        .with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 4.0,
                cross_align: FlexAlign::Center,
                ..FlexLayout::default()
            })),
            flex_grow: Some(1.0),
            ..Style::empty()
        })
    }
}

pub(super) fn build_daily_log_strip(
    state: &DaypulseState,
    ink: Color,
    sub_ink: Color,
    card_muted: Color,
    sig: Signal<DaypulseState>,
) -> WidgetNode {
    let day_nodes: Vec<WidgetNode> = DAYS
        .iter()
        .enumerate()
        .map(|(idx, (weekday, date_num))| {
            WidgetNode::component(DayRingCell {
                idx,
                weekday,
                date_num,
                selected: state.selected_day == idx,
                has_logs: state.day_minutes(idx) > 0,
                ink,
                sub_ink,
                card_muted,
                sig: sig.clone(),
            })
        })
        .collect();

    WidgetNode::container(vec![
        WidgetNode::text("Daily log").with_style(Style {
            color: Some(ink),
            font_size: Some(18.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
        WidgetNode::container(day_nodes).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                gap: 4.0,
                ..FlexLayout::default()
            })),
            ..Style::empty()
        }),
    ])
    .with_style(Style {
        layout: Some(LayoutMode::Flex(FlexLayout {
            direction: FlexDirection::Column,
            gap: 8.0,
            ..FlexLayout::default()
        })),
        flex_shrink: Some(0.0),
        ..Style::empty()
    })
}

pub(super) fn build_today_sessions(
    state: &DaypulseState,
    ink: Color,
    sub_ink: Color,
    card_muted: Color,
) -> WidgetNode {
    let day_mins = state.day_minutes(state.selected_day);
    let mut rows = vec![
        WidgetNode::text(format!(
            "Today · {} logged",
            DaypulseState::format_duration(day_mins)
        ))
        .with_style(Style {
            color: Some(ink),
            font_size: Some(16.0),
            font_weight: Some(FontWeight::Bold),
            ..Style::empty()
        }),
    ];

    for entry in state
        .sessions
        .iter()
        .filter(|s| s.day_index == state.selected_day)
        .take(8)
    {
        rows.push(
            WidgetNode::container(vec![
                WidgetNode::container(Vec::new()).with_style(Style {
                    background_color: Some(entry.category.accent_color()),
                    corner_radius: Some(12.0),
                    width: Some(36.0),
                    height: Some(36.0),
                    flex_shrink: Some(0.0),
                    ..Style::empty()
                }),
                WidgetNode::container(vec![
                    WidgetNode::text(entry.title.clone()).with_style(Style {
                        color: Some(ink),
                        font_size: Some(15.0),
                        font_weight: Some(FontWeight::Bold),
                        ..Style::empty()
                    }),
                    WidgetNode::text(format!("{} · {}", entry.category.label(), entry.notes))
                        .with_style(Style {
                            color: Some(sub_ink),
                            font_size: Some(12.0),
                            ..Style::empty()
                        }),
                ])
                .with_style(Style::empty().flex_col().gap(2.0).flex_grow(1.0)),
                WidgetNode::text(DaypulseState::format_duration(entry.duration_min)).with_style(
                    Style {
                        color: Some(ink),
                        font_size: Some(14.0),
                        font_weight: Some(FontWeight::Bold),
                        ..Style::empty()
                    },
                ),
            ])
            .with_style(Style {
                layout: Some(LayoutMode::Flex(FlexLayout {
                    direction: FlexDirection::Row,
                    gap: 12.0,
                    main_align: FlexAlign::SpaceBetween,
                    cross_align: FlexAlign::Center,
                })),
                background_color: Some(card_muted),
                corner_radius: Some(16.0),
                padding: Some(Insets::new(12.0, 14.0, 12.0, 14.0)),
                width_percent: Some(100.0),
                flex_shrink: Some(0.0),
                ..Style::empty()
            }),
        );
    }

    WidgetNode::container(rows).with_style(
        Style::empty()
            .flex_col()
            .gap(10.0)
            .flex_shrink(0.0)
            .width_percent(100.0),
    )
}
