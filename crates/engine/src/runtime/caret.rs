//! Runtime-owned text caret blinking (CSS UI 4 `caret-animation: auto`).
//!
//! Like a browser user agent, the runtime, not each control, owns the caret's blink phase: the
//! caret is shown at once when focus arrives or the user types, then toggles every
//! [`CARET_BLINK_INTERVAL`] while the focused widget asks for a caret. The phase lives in a
//! signal that the focused widget's build reads, so a toggle rebuilds only that widget.

use std::cell::Cell;
use std::time::Duration;

use ironside_reactivity::Signal;

/// Half period of the caret blink: the caret is visible for one interval, hidden for the next.
///
/// Chromium and WebKit blink at 500 ms; Windows' default `GetCaretBlinkTime` is 530 ms.
pub const CARET_BLINK_INTERVAL: Duration = Duration::from_millis(500);

pub(crate) struct CaretBlink {
    visible: Signal<bool>,
    epoch: Cell<Duration>,
    restart_pending: Cell<bool>,
    active: Cell<bool>,
}

impl Default for CaretBlink {
    fn default() -> Self {
        Self {
            visible: Signal::new(true),
            epoch: Cell::new(Duration::ZERO),
            restart_pending: Cell::new(false),
            active: Cell::new(false),
        }
    }
}

impl CaretBlink {
    /// Current phase; call inside a tracked build so the widget rebuilds when it toggles.
    pub(crate) fn tracked_visible(&self) -> bool {
        self.visible.get()
    }

    /// Records that the focused widget draws a caret, which keeps the blink running.
    pub(crate) fn mark_active(&self) {
        self.active.set(true);
    }

    /// Shows the caret now and restarts the blink cycle from the next clock reading.
    ///
    /// `keep_active` is `false` on a focus change: the newly focused widget re-arms the blink by
    /// asking for a caret when it rebuilds.
    pub(crate) fn restart(&self, keep_active: bool) {
        self.restart_pending.set(true);
        if !keep_active {
            self.active.set(false);
        }
        if !self.visible.get() {
            self.visible.set(true);
        }
    }

    /// Updates the phase for `now`; returns `true` when it toggled.
    pub(crate) fn advance(&self, now: Duration) -> bool {
        if self.restart_pending.replace(false) {
            self.epoch.set(now);
        }
        let visible = !self.active.get() || phase(now.saturating_sub(self.epoch.get())) % 2 == 0;
        if visible == self.visible.get() {
            return false;
        }
        self.visible.set(visible);
        true
    }

    /// Next instant the phase toggles, or `None` while no focused widget draws a caret.
    pub(crate) fn next_deadline(&self, now: Duration) -> Option<Duration> {
        if !self.active.get() {
            return None;
        }
        if self.restart_pending.get() {
            return Some(now + CARET_BLINK_INTERVAL);
        }
        let epoch = self.epoch.get();
        let next = phase(now.saturating_sub(epoch)) + 1;
        Some(epoch + CARET_BLINK_INTERVAL * u32::try_from(next).unwrap_or(u32::MAX))
    }
}

fn phase(elapsed: Duration) -> u128 {
    elapsed.as_nanos() / CARET_BLINK_INTERVAL.as_nanos()
}
