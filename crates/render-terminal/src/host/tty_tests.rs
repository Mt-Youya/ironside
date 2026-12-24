use super::tty::{is_ctrl_c, is_escape, write_diff_frame};
use super::{TerminalApp, TerminalHostConfig, TerminalInput};
use crate::color::{ANSI_BSU, ANSI_ESU, TerminalColorMode};
use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_engine::runtime::{Key, Modifiers};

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
