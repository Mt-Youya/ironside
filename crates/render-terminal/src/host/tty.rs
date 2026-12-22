use std::io::{self, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, Event as CrosstermEvent, KeyCode, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
    MouseButton, MouseEvent, MouseEventKind, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::{cursor, execute, terminal};
use ironside_core::component::Component;
use ironside_engine::runtime::{Key, Modifiers, PointerButton};

use crate::color::{ANSI_CURSOR_STYLE_RESET, TerminalColorMode};

use super::{
    TerminalApp, TerminalExitPolicy, TerminalHostConfig, TerminalInput, TerminalViewportMode,
};

const MAX_POLL_INTERVAL: Duration = Duration::from_millis(16);

/// Maps a `crossterm` event into [`TerminalInput`], returning `None` for unsupported events.
///
/// Accepts both [`KeyEventKind::Press`] and [`KeyEventKind::Repeat`] so held keys (such as
/// `Backspace` or arrow navigation) repeat naturally while still filtering Windows `Release` events.
pub fn map_crossterm_event(event: CrosstermEvent) -> Option<TerminalInput> {
    match event {
        CrosstermEvent::Key(key_event) => {
            if !matches!(key_event.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                return None;
            }
            let mut modifiers = Modifiers {
                shift: key_event.modifiers.contains(KeyModifiers::SHIFT),
                ctrl: key_event.modifiers.contains(KeyModifiers::CONTROL),
                alt: key_event.modifiers.contains(KeyModifiers::ALT),
                meta: key_event.modifiers.contains(KeyModifiers::SUPER),
            };
            let key = match key_event.code {
                KeyCode::Char(' ') => Key::Space,
                KeyCode::Char(c) => Key::Character(c.to_string()),
                KeyCode::Enter => Key::Enter,
                KeyCode::Esc => Key::Escape,
                KeyCode::Backspace => Key::Backspace,
                KeyCode::Delete => Key::Delete,
                KeyCode::Home => Key::Home,
                KeyCode::End => Key::End,
                KeyCode::PageUp => Key::PageUp,
                KeyCode::PageDown => Key::PageDown,
                KeyCode::Insert => Key::Insert,
                KeyCode::F(n) => Key::F(n),
                KeyCode::Tab => Key::Tab,
                KeyCode::BackTab => {
                    modifiers.shift = true;
                    Key::Tab
                }
                KeyCode::Up => Key::ArrowUp,
                KeyCode::Down => Key::ArrowDown,
                KeyCode::Left => Key::ArrowLeft,
                KeyCode::Right => Key::ArrowRight,
                _ => return None,
            };
            Some(TerminalInput::Key { key, modifiers })
        }
        CrosstermEvent::Mouse(MouseEvent {
            kind, column, row, ..
        }) => match kind {
            MouseEventKind::Down(btn) => Some(TerminalInput::Click {
                col: column,
                row,
                button: map_mouse_btn(btn),
            }),
            MouseEventKind::Up(btn) => Some(TerminalInput::PointerUp {
                col: column,
                row,
                button: map_mouse_btn(btn),
            }),
            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                Some(TerminalInput::PointerMove { col: column, row })
            }
            MouseEventKind::ScrollUp => Some(TerminalInput::Scroll {
                col: column,
                row,
                delta_y: -1,
            }),
            MouseEventKind::ScrollDown => Some(TerminalInput::Scroll {
                col: column,
                row,
                delta_y: 1,
            }),
            _ => None,
        },
        CrosstermEvent::Paste(text) => Some(TerminalInput::Paste(text)),
        CrosstermEvent::Resize(cols, rows) => Some(TerminalInput::Resize { cols, rows }),
        _ => None,
    }
}

fn map_mouse_btn(btn: MouseButton) -> PointerButton {
    match btn {
        MouseButton::Left => PointerButton::Left,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Right => PointerButton::Right,
    }
}

struct TtyGuard {
    config: TerminalHostConfig,
    kitty_enabled: bool,
    origin_row: u16,
    viewport_rows: u16,
}

impl TtyGuard {
    fn enter(config: TerminalHostConfig) -> io::Result<(Self, u16, u16)> {
        terminal::enable_raw_mode()?;
        let (term_cols, term_rows) = terminal::size().inspect_err(|_| {
            let _ = terminal::disable_raw_mode();
        })?;

        let mut stdout = io::stdout();
        let (origin_row, viewport_rows) = match config.viewport {
            TerminalViewportMode::AlternateScreen => {
                if let Err(err) = execute!(
                    stdout,
                    terminal::EnterAlternateScreen,
                    terminal::Clear(terminal::ClearType::All),
                    cursor::Hide
                ) {
                    let _ = terminal::disable_raw_mode();
                    return Err(err);
                }
                (0, term_rows)
            }
            TerminalViewportMode::Inline { height } => {
                let h = height.clamp(1, term_rows.max(1));
                let cur_row = cursor::position().map(|(_, r)| r).unwrap_or(0);
                // Reserve `h` lines in place so existing scrollback stays intact.
                let needed_scroll = (cur_row.saturating_add(h)).saturating_sub(term_rows);
                if needed_scroll > 0 {
                    let _ = execute!(stdout, terminal::ScrollUp(needed_scroll));
                }
                let origin = cur_row.saturating_sub(needed_scroll);
                if let Err(err) = execute!(stdout, cursor::Hide) {
                    let _ = terminal::disable_raw_mode();
                    return Err(err);
                }
                (origin, h)
            }
        };

        if config.mouse_capture {
            let _ = execute!(stdout, event::EnableMouseCapture);
        }
        if config.bracketed_paste {
            let _ = execute!(stdout, event::EnableBracketedPaste);
        }

        let kitty_enabled = if config.kitty_keyboard {
            execute!(
                stdout,
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
            )
            .is_ok()
        } else {
            false
        };

        Ok((
            Self {
                config,
                kitty_enabled,
                origin_row,
                viewport_rows,
            },
            term_cols,
            viewport_rows,
        ))
    }
}

impl Drop for TtyGuard {
    fn drop(&mut self) {
        let mut stdout = io::stdout();
        let _ = stdout.write_all(ANSI_CURSOR_STYLE_RESET.as_bytes());
        if self.kitty_enabled {
            let _ = execute!(stdout, PopKeyboardEnhancementFlags);
        }
        if self.config.bracketed_paste {
            let _ = execute!(stdout, event::DisableBracketedPaste);
        }
        if self.config.mouse_capture {
            let _ = execute!(stdout, event::DisableMouseCapture);
        }
        match self.config.viewport {
            TerminalViewportMode::AlternateScreen => {
                let _ = execute!(stdout, cursor::Show, terminal::LeaveAlternateScreen);
            }
            TerminalViewportMode::Inline { .. } => {
                let end_row = self.origin_row.saturating_add(self.viewport_rows);
                let _ = execute!(stdout, cursor::MoveTo(0, end_row), cursor::Show);
                let _ = stdout.write_all(b"\r\n");
            }
        }
        let _ = stdout.flush();
        let _ = terminal::disable_raw_mode();
    }
}

/// Interactive TTY host backed by `crossterm` with differential ANSI flushes, DEC Mode 2026
/// synchronized output, hardware cursor positioning, runtime clock ticking, and inline viewports.
pub struct TerminalHost;

impl TerminalHost {
    /// Runs an interactive terminal loop with [`TerminalHostConfig::default`].
    pub fn run<C: Component>(root: C) -> io::Result<()> {
        Self::run_with_config(root, TerminalHostConfig::default())
    }

    /// Runs an interactive terminal loop with custom [`TerminalHostConfig`].
    pub fn run_with_config<C: Component>(root: C, config: TerminalHostConfig) -> io::Result<()> {
        let (_tx, rx) = mpsc::channel::<()>();
        Self::run_with_wakeup_and_config(root, rx, || false, config)
    }

    /// Runs the interactive terminal loop while polling `wakeup_rx` for external state updates.
    pub fn run_with_wakeup<C, F>(
        root: C,
        wakeup_rx: mpsc::Receiver<()>,
        on_external_wake: F,
    ) -> io::Result<()>
    where
        C: Component,
        F: FnMut() -> bool,
    {
        Self::run_with_wakeup_and_config(
            root,
            wakeup_rx,
            on_external_wake,
            TerminalHostConfig::default(),
        )
    }

    /// Runs the interactive terminal loop with external wakeups and explicit [`TerminalHostConfig`].
    pub fn run_with_wakeup_and_config<C, F>(
        root: C,
        wakeup_rx: mpsc::Receiver<()>,
        mut on_external_wake: F,
        config: TerminalHostConfig,
    ) -> io::Result<()>
    where
        C: Component,
        F: FnMut() -> bool,
    {
        let (mut guard, cols, rows) = TtyGuard::enter(config)?;
        let mut app = TerminalApp::new(root, cols, rows, TerminalColorMode::detect_from_env());
        app.focus_next();

        let started_at = Instant::now();
        let mut stdout = io::stdout();
        write_diff_frame(&mut stdout, &mut app, guard.origin_row, config)?;

        loop {
            let mut woke = false;
            while wakeup_rx.try_recv().is_ok() {
                woke = true;
            }
            if woke && on_external_wake() && app.flush_frame() {
                write_diff_frame(&mut stdout, &mut app, guard.origin_row, config)?;
            }

            if app.advance_time(started_at.elapsed()) {
                write_diff_frame(&mut stdout, &mut app, guard.origin_row, config)?;
            }

            let poll_timeout = compute_poll_timeout(&app, started_at.elapsed());
            if !event::poll(poll_timeout)? {
                continue;
            }
            let raw_event = event::read()?;
            let Some(raw_input) = map_crossterm_event(raw_event) else {
                continue;
            };
            let input = translate_input_for_viewport(raw_input, &mut guard, config.viewport);

            if is_ctrl_c(&input) {
                break;
            }
            if is_escape(&input) && config.exit_policy == TerminalExitPolicy::CtrlCOrEsc {
                break;
            }

            let was_resize = matches!(input, TerminalInput::Resize { .. });
            let is_esc = is_escape(&input);
            let outcome = app.handle_input_with_outcome(input);

            if is_esc
                && config.exit_policy == TerminalExitPolicy::CtrlCOrUnhandledEsc
                && !outcome.handled
            {
                break;
            }

            if was_resize && config.viewport == TerminalViewportMode::AlternateScreen {
                let _ = execute!(stdout, terminal::Clear(terminal::ClearType::All));
                app.renderer_mut().invalidate_diff();
            }
            if outcome.rendered {
                write_diff_frame(&mut stdout, &mut app, guard.origin_row, config)?;
            }
        }

        Ok(())
    }
}

fn translate_input_for_viewport(
    input: TerminalInput,
    guard: &mut TtyGuard,
    viewport: TerminalViewportMode,
) -> TerminalInput {
    match (viewport, input) {
        (TerminalViewportMode::Inline { height }, TerminalInput::Resize { cols, rows }) => {
            let clamped = height.clamp(1, rows.max(1));
            guard.origin_row = guard.origin_row.min(rows.saturating_sub(clamped));
            guard.viewport_rows = clamped;
            TerminalInput::Resize {
                cols,
                rows: clamped,
            }
        }
        (TerminalViewportMode::Inline { .. }, TerminalInput::Click { col, row, button }) => {
            TerminalInput::Click {
                col,
                row: row.saturating_sub(guard.origin_row),
                button,
            }
        }
        (TerminalViewportMode::Inline { .. }, TerminalInput::PointerUp { col, row, button }) => {
            TerminalInput::PointerUp {
                col,
                row: row.saturating_sub(guard.origin_row),
                button,
            }
        }
        (TerminalViewportMode::Inline { .. }, TerminalInput::PointerMove { col, row }) => {
            TerminalInput::PointerMove {
                col,
                row: row.saturating_sub(guard.origin_row),
            }
        }
        (TerminalViewportMode::Inline { .. }, TerminalInput::Scroll { col, row, delta_y }) => {
            TerminalInput::Scroll {
                col,
                row: row.saturating_sub(guard.origin_row),
                delta_y,
            }
        }
        (_, other) => other,
    }
}

fn compute_poll_timeout(app: &TerminalApp, elapsed: Duration) -> Duration {
    match app.next_deadline() {
        Some(deadline) => deadline.saturating_sub(elapsed).min(MAX_POLL_INTERVAL),
        None => MAX_POLL_INTERVAL,
    }
}

fn is_ctrl_c(input: &TerminalInput) -> bool {
    matches!(
        input,
        TerminalInput::Key {
            key: Key::Character(ch),
            modifiers,
        } if modifiers.ctrl && ch.eq_ignore_ascii_case("c")
    )
}

fn is_escape(input: &TerminalInput) -> bool {
    matches!(
        input,
        TerminalInput::Key {
            key: Key::Escape,
            ..
        }
    )
}

fn write_diff_frame(
    out: &mut impl Write,
    app: &mut TerminalApp,
    origin_row: u16,
    config: TerminalHostConfig,
) -> io::Result<()> {
    let payload = if config.hardware_cursor {
        app.flush_ansi_diff_at_origin(origin_row, config.synchronized_output)
    } else {
        let mut s = app.flush_ansi_diff_at_origin(origin_row, config.synchronized_output);
        if app.cursor().is_some() {
            s.push_str("\x1b[?25l");
        }
        s
    };
    if payload.is_empty() {
        return Ok(());
    }
    out.write_all(payload.as_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{ANSI_BSU, ANSI_ESU};
    use ironside_core::component::{BuildContext, Component, WidgetNode};

    struct BlankApp;
    impl Component for BlankApp {
        fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
            WidgetNode::text("Hi")
        }
    }

    #[test]
    fn exit_key_predicates_distinguish_ctrl_c_and_escape() {
        let esc = TerminalInput::Key {
            key: Key::Escape,
            modifiers: Modifiers::default(),
        };
        let ctrl_c = TerminalInput::Key {
            key: Key::Character("c".into()),
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        };
        let ctrl_shift_c = TerminalInput::Key {
            key: Key::Character("C".into()),
            modifiers: Modifiers {
                ctrl: true,
                shift: true,
                ..Modifiers::default()
            },
        };
        let plain_c = TerminalInput::Key {
            key: Key::Character("c".into()),
            modifiers: Modifiers::default(),
        };

        assert!(is_escape(&esc));
        assert!(!is_ctrl_c(&esc));
        assert!(is_ctrl_c(&ctrl_c));
        assert!(is_ctrl_c(&ctrl_shift_c));
        assert!(!is_ctrl_c(&plain_c));
        assert!(!is_escape(&plain_c));
    }

    #[test]
    fn write_diff_frame_wraps_synchronized_output_and_skips_unchanged_frames() {
        let mut app = TerminalApp::new(BlankApp, 4, 2, TerminalColorMode::TrueColor);
        let cfg = TerminalHostConfig::default();

        let mut first = Vec::new();
        write_diff_frame(&mut first, &mut app, 0, cfg).unwrap();
        let first_str = String::from_utf8(first).unwrap();
        assert!(first_str.starts_with(ANSI_BSU));
        assert!(first_str.ends_with(ANSI_ESU));
        assert!(first_str.contains("\x1b[1;1H"));
        assert!(first_str.contains("Hi"));

        // Second flush with zero changes writes zero bytes.
        let mut second = Vec::new();
        write_diff_frame(&mut second, &mut app, 0, cfg).unwrap();
        assert!(second.is_empty());
    }
}
