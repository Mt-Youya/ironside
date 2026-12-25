//! Domain model for the Daypulse flagship tactile tracker & Agent collaboration app (Ticket 06).

use ironside_core::i18n::{LocaleId, PluralCategory};
use ironside_core::style::Color;
use ironside_core::text::TextEditorModel;
use ironside_engine::runtime::{
    AnimatedReorderState, CoverflowCarouselState, SheetTransitionState, SpringConfig, SpringState,
};
use ironside_widget::controls::{ScrollAnchor, VariableHeightIndex, WindowedSemanticsSnapshot};

/// High-saturation editorial category palette inspired by tactile iOS journal cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HobbyCategory {
    Reading,
    Movies,
    Music,
    Photos,
    Gaming,
}

impl HobbyCategory {
    pub const ALL: [Self; 5] = [
        Self::Movies,
        Self::Reading,
        Self::Music,
        Self::Photos,
        Self::Gaming,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Reading => "reading",
            Self::Movies => "movies",
            Self::Music => "music",
            Self::Photos => "photos",
            Self::Gaming => "gaming",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Reading => "Reading",
            Self::Movies => "Movies",
            Self::Music => "Music",
            Self::Photos => "Photos",
            Self::Gaming => "Gaming",
        }
    }

    pub const fn volume_label(self) -> &'static str {
        match self {
            Self::Movies => "VOL. 01",
            Self::Reading => "VOL. 02",
            Self::Music => "VOL. 03",
            Self::Photos => "VOL. 04",
            Self::Gaming => "VOL. 05",
        }
    }

    pub const fn accent_color(self) -> Color {
        match self {
            Self::Reading => Color::rgb(248, 214, 99), // Warm butter yellow #F8D663
            Self::Movies => Color::rgb(59, 91, 219),   // Cobalt royal blue #3B5BDB
            Self::Music => Color::rgb(247, 187, 211),  // Soft pastel pink #F7BBD3
            Self::Photos => Color::rgb(46, 111, 109),  // Deep teal emerald #2E6F6D
            Self::Gaming => Color::rgb(91, 75, 231),   // Indigo violet #5B4BE7
        }
    }

    pub const fn text_on_accent(self) -> Color {
        match self {
            Self::Reading | Self::Music => Color::rgb(17, 17, 17),
            Self::Movies | Self::Photos | Self::Gaming => Color::rgb(255, 255, 255),
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "reading" => Some(Self::Reading),
            "movies" => Some(Self::Movies),
            "music" => Some(Self::Music),
            "photos" => Some(Self::Photos),
            "gaming" => Some(Self::Gaming),
            _ => None,
        }
    }
}

/// Primary navigation tabs matching the floating bottom bar & desktop rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DaypulseTab {
    #[default]
    Today,
    MyShelf,
    WeeklyRecap,
    History,
}

impl DaypulseTab {
    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "today" => Some(Self::Today),
            "shelf" | "my_shelf" | "myshelf" => Some(Self::MyShelf),
            "recap" | "weekly_recap" => Some(Self::WeeklyRecap),
            "history" | "search" => Some(Self::History),
            _ => None,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::MyShelf => "my_shelf",
            Self::WeeklyRecap => "weekly_recap",
            Self::History => "history",
        }
    }
}

/// Single logged hobby/focus session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEntry {
    pub id: u64,
    pub category: HobbyCategory,
    pub title: String,
    pub notes: String,
    pub duration_min: u32,
    /// Day of week index `0..=6` (`Mon`..=`Sun`).
    pub day_index: usize,
}

/// Complete reactive state for the Daypulse flagship app.
#[derive(Debug, Clone)]
pub struct DaypulseState {
    pub active_tab: DaypulseTab,
    pub selected_day: usize,
    pub weekly_goal_min: u32,
    pub sessions: Vec<SessionEntry>,
    pub next_session_id: u64,
    /// Virtualized 10,000+ variable-height history archive metadata.
    pub history_total_count: usize,
    pub history_index: VariableHeightIndex,
    pub history_scroll_y: f32,
    pub search_query: String,
    /// Composer sheet fields.
    pub draft_category: HobbyCategory,
    pub draft_title: String,
    pub draft_notes: TextEditorModel,
    pub draft_duration_min: u32,
    /// 120Hz motion state machines.
    pub anim_clock_ms: u64,
    pub shelf_carousel: CoverflowCarouselState,
    pub recap_reorder: AnimatedReorderState,
    pub log_sheet: SheetTransitionState,
    pub tab_enter: SpringState,
    pub goal_progress: SpringState,
    /// Async background sync progress (`0..=100`) & locale.
    pub sync_progress_pct: u8,
    pub locale: String,
}

impl Default for DaypulseState {
    fn default() -> Self {
        Self::with_sample_data()
    }
}

impl DaypulseState {
    pub fn with_sample_data() -> Self {
        let sessions = vec![
            SessionEntry {
                id: 1,
                category: HobbyCategory::Reading,
                title: "Piranesi".to_string(),
                notes: "Chapter 4 — labyrinth tides & statues".to_string(),
                duration_min: 45,
                day_index: 6,
            },
            SessionEntry {
                id: 2,
                category: HobbyCategory::Reading,
                title: "The Midnight Library".to_string(),
                notes: "Evening reading before sleep".to_string(),
                duration_min: 30,
                day_index: 6,
            },
            SessionEntry {
                id: 3,
                category: HobbyCategory::Music,
                title: "In Rainbows".to_string(),
                notes: "Vinyl spin — Weird Fishes / Reckoner".to_string(),
                duration_min: 60,
                day_index: 6,
            },
            SessionEntry {
                id: 4,
                category: HobbyCategory::Movies,
                title: "Past Lives".to_string(),
                notes: "A24 theatrical rewatch".to_string(),
                duration_min: 105,
                day_index: 5,
            },
            SessionEntry {
                id: 5,
                category: HobbyCategory::Movies,
                title: "Perfect Days".to_string(),
                notes: "Tokyo light & cassettes".to_string(),
                duration_min: 85,
                day_index: 0,
            },
            SessionEntry {
                id: 6,
                category: HobbyCategory::Photos,
                title: "Golden Hour Street Walk".to_string(),
                notes: "35mm prime downtown".to_string(),
                duration_min: 95,
                day_index: 2,
            },
            SessionEntry {
                id: 7,
                category: HobbyCategory::Gaming,
                title: "Hades II Run".to_string(),
                notes: "Cleared Surface route".to_string(),
                duration_min: 95,
                day_index: 4,
            },
        ];

        let history_total_count = 10_000;
        let mut history_index = VariableHeightIndex::new(history_total_count, 58.0);
        for i in 0..64 {
            history_index.set_measured_height(i, if i % 3 == 0 { 84.0 } else { 58.0 });
        }

        let mut state = Self {
            active_tab: DaypulseTab::Today,
            selected_day: 6,
            weekly_goal_min: 480, // 8h
            sessions,
            next_session_id: 8,
            history_total_count,
            history_index,
            history_scroll_y: 0.0,
            search_query: String::new(),
            draft_category: HobbyCategory::Reading,
            draft_title: String::new(),
            draft_notes: TextEditorModel::new(),
            draft_duration_min: 45,
            anim_clock_ms: 0,
            shelf_carousel: CoverflowCarouselState::new(HobbyCategory::ALL.len()),
            recap_reorder: AnimatedReorderState::new(),
            log_sheet: SheetTransitionState::new(),
            tab_enter: SpringState::settled(1.0, SpringConfig::snappy()),
            goal_progress: SpringState::settled(100.0, SpringConfig::gentle()),
            sync_progress_pct: 100,
            locale: "en-US".to_string(),
        };
        state.sync_recap_reorder(0);
        let init_pct = state.weekly_goal_percent().min(100) as f32;
        state.goal_progress = SpringState::settled(init_pct, SpringConfig::gentle());
        state
    }

    pub fn has_active_animation(&self) -> bool {
        self.shelf_carousel
            .next_deadline_ms(self.anim_clock_ms)
            .is_some()
            || self.recap_reorder.is_animating()
            || self
                .log_sheet
                .next_deadline_ms(self.anim_clock_ms)
                .is_some()
            || !self.tab_enter.is_settled()
            || !self.goal_progress.is_settled()
    }

    pub fn step_animations(&mut self, dt_ms: u64) -> bool {
        self.anim_clock_ms = self.anim_clock_ms.saturating_add(dt_ms.max(1));
        let now = self.anim_clock_ms;
        let a = self.shelf_carousel.step(now);
        let b = self.recap_reorder.step(now);
        let c = self.log_sheet.step(now);
        let d = self.tab_enter.step(now);
        let e = self.goal_progress.step(now);
        a || b || c || d || e
    }

    pub fn switch_tab(&mut self, tab: DaypulseTab) {
        if self.active_tab == tab {
            return;
        }
        self.active_tab = tab;
        self.tab_enter.snap(0.0, self.anim_clock_ms);
        self.tab_enter.set_target(1.0, self.anim_clock_ms);
    }

    pub fn toggle_log_sheet(&mut self) {
        let now = self.anim_clock_ms;
        if self.log_sheet.is_open() {
            self.log_sheet.dismiss(now);
        } else {
            self.log_sheet.open(now);
        }
    }

    pub fn select_shelf(&mut self, index: usize) {
        let now = self.anim_clock_ms;
        self.shelf_carousel.select(index, now);
    }

    pub fn total_week_minutes(&self) -> u32 {
        self.sessions.iter().map(|s| s.duration_min).sum()
    }

    pub fn weekly_goal_percent(&self) -> u32 {
        if self.weekly_goal_min == 0 {
            return 100;
        }
        ((u64::from(self.total_week_minutes()) * 100) / u64::from(self.weekly_goal_min)) as u32
    }

    pub fn awards_unlocked(&self) -> u32 {
        let mut awards = 0;
        if self.total_week_minutes() >= 180 {
            awards += 1;
        }
        if self.total_week_minutes() >= self.weekly_goal_min {
            awards += 1;
        }
        let distinct_days = (0..7)
            .filter(|&d| self.sessions.iter().any(|s| s.day_index == d))
            .count();
        if distinct_days >= 3 {
            awards += 1;
        }
        let distinct_cats = HobbyCategory::ALL
            .iter()
            .filter(|&&c| self.sessions.iter().any(|s| s.category == c))
            .count();
        if distinct_cats >= 4 {
            awards += 1;
        }
        awards
    }

    pub fn day_minutes(&self, day_index: usize) -> u32 {
        self.sessions
            .iter()
            .filter(|s| s.day_index == day_index)
            .map(|s| s.duration_min)
            .sum()
    }

    pub fn category_totals_ranked(&self) -> Vec<(HobbyCategory, u32, usize)> {
        let mut totals: Vec<(HobbyCategory, u32, usize)> = HobbyCategory::ALL
            .iter()
            .map(|&cat| {
                let mins: u32 = self
                    .sessions
                    .iter()
                    .filter(|s| s.category == cat)
                    .map(|s| s.duration_min)
                    .sum();
                let count = self.sessions.iter().filter(|s| s.category == cat).count();
                (cat, mins, count)
            })
            .collect();
        totals.sort_by_key(|a| std::cmp::Reverse(a.1));
        totals
    }

    pub fn sync_recap_reorder(&mut self, now_ms: u64) {
        let ranked = self.category_totals_ranked();
        let targets: Vec<(&str, f32)> = ranked
            .iter()
            .enumerate()
            .map(|(idx, (cat, _, _))| (cat.slug(), idx as f32 * 56.0))
            .collect();
        self.recap_reorder.reconcile(&targets, now_ms);
    }

    /// Logs a new session, prepends to the virtualized archive with scroll anchoring, and triggers
    /// FLIP spring reordering in Weekly Recap.
    pub fn log_session(
        &mut self,
        category: HobbyCategory,
        title: String,
        notes: String,
        duration_min: u32,
        now_ms: u64,
    ) -> u64 {
        let id = self.next_session_id;
        self.next_session_id += 1;
        let clean_title = if title.trim().is_empty() {
            format!("{} Session", category.label())
        } else {
            title.trim().to_string()
        };
        let dur = duration_min.clamp(5, 480);

        // Preserve scroll anchor before prepending to virtualized history.
        let first_idx = self.history_index.index_at_offset(self.history_scroll_y);
        let anchor_key = format!("hist-{first_idx}");
        let anchor = ScrollAnchor::capture(
            anchor_key,
            self.history_index.offset_of(first_idx),
            self.history_scroll_y,
        );

        self.sessions.insert(
            0,
            SessionEntry {
                id,
                category,
                title: clean_title,
                notes,
                duration_min: dur,
                day_index: self.selected_day,
            },
        );
        self.history_total_count += 1;
        self.history_index = VariableHeightIndex::new(self.history_total_count, 58.0);
        self.history_scroll_y = anchor.reconcile_scroll_y(
            |_| Some(first_idx + 1),
            &self.history_index,
            520.0,
            self.history_scroll_y,
        );

        let now = now_ms.max(self.anim_clock_ms);
        self.anim_clock_ms = now;
        self.draft_title.clear();
        self.draft_notes = TextEditorModel::new();
        self.log_sheet.dismiss(now);
        self.sync_recap_reorder(now);
        let pct = self.weekly_goal_percent().min(100) as f32;
        self.goal_progress.set_target(pct, now);
        id
    }

    /// Returns windowed semantic metadata for the 10,000+ virtualized history list.
    pub fn history_window_semantics(&self, viewport_height: f32) -> WindowedSemanticsSnapshot {
        let range = self
            .history_index
            .visible_range(self.history_scroll_y, viewport_height, 2);
        WindowedSemanticsSnapshot::from_range(self.history_total_count, range)
    }

    /// Formats a session count label using Unicode CLDR plural rules for the active locale.
    pub fn format_session_count(&self, count: usize) -> String {
        if self.locale.starts_with("zh") {
            return format!("{count} 条记录");
        }
        match PluralCategory::for_locale(&LocaleId::new(&self.locale), count as i64) {
            PluralCategory::One => format!("{count} session"),
            _ => format!("{count} sessions"),
        }
    }

    pub fn format_duration(minutes: u32) -> String {
        let h = minutes / 60;
        let m = minutes % 60;
        match (h, m) {
            (0, m) => format!("{m}m"),
            (h, 0) => format!("{h}h"),
            (h, m) => format!("{h}h {m}m"),
        }
    }
}
