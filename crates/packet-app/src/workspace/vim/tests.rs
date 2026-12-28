use super::*;
use crate::workspace::tests::open_editor;
use gpui::{TestAppContext, VisualTestContext};

fn start<'a>(
    cx: &'a mut TestAppContext,
    text: &str,
) -> (
    Entity<Workspace>,
    Entity<EditorState>,
    &'a mut VisualTestContext,
) {
    let (view, cx) = open_editor(cx, false);
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-1");
    let editor = cx.update(|w, cx| {
        view.update(cx, |v, cx| {
            let e = v.payloads[0].body.clone();
            e.update(cx, |e, cx| e.set_value(text.to_owned(), w, cx));
            v.preferences.vim = true;
            cx.notify();
            e
        })
    });
    cx.run_until_parked();
    (view, editor, cx)
}

fn check(cx: &mut VisualTestContext, editor: &Entity<EditorState>, text: &str) {
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(editor.read(cx).value().as_ref(), text));
}

#[gpui::test]
fn only_one_cursor_is_painted_when_switching_modes(cx: &mut TestAppContext) {
    let (view, _, cx) = start(cx, "");
    let caret = rgb(0xe5319b).into();
    cx.update(|_, cx| {
        gpui_component::Theme::update(cx, |theme| {
            theme.caret = caret;
            theme.cursor_blink = gpui_component::input::CursorBlink::steady();
        });
    });
    let cursors = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, _| {
            let quads = w.painted_quads();
            let count = |color| {
                quads
                    .iter()
                    .filter(|q| q.background.as_solid() == Some(color))
                    .count()
            };
            (count(gpui::rgba(0x007e7677).into()), count(caret))
        })
    };
    assert_eq!(cursors(cx), (1, 0), "Normal on an empty line");
    cx.simulate_keystrokes("i");
    assert_eq!(cursors(cx), (0, 1), "Insert");
    cx.simulate_input("abc");
    cx.simulate_keystrokes("escape v h");
    assert_eq!(cursors(cx), (1, 0), "Visual");
    cx.simulate_keystrokes("escape");
    assert_eq!(cursors(cx), (1, 0), "Normal on a character");
    cx.simulate_keystrokes("/");
    assert_eq!(cursors(cx), (0, 1), "Search prompt");
    cx.simulate_keystrokes("escape");
    assert_eq!(cursors(cx), (1, 0), "Back in the editor");
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.preferences.vim = false;
            cx.notify();
        })
    });
    assert_eq!(cursors(cx), (0, 1), "Vim disabled");
}

#[gpui::test]
fn change_quote_is_one_undo_step_and_repeat_uses_the_next_object(cx: &mut TestAppContext) {
    let original = r#"["SAVE20","foo"]"#;
    let (view, e, cx) = start(cx, original);
    cx.simulate_keystrokes("2 l c i \"");
    check(cx, &e, r#"["","foo"]"#);
    cx.simulate_input("SAVE");
    cx.simulate_input("10");
    cx.simulate_keystrokes("escape");
    check(cx, &e, r#"["SAVE10","foo"]"#);
    cx.simulate_keystrokes("u");
    check(cx, &e, original);
    cx.simulate_keystrokes("ctrl-r");
    check(cx, &e, r#"["SAVE10","foo"]"#);
    cx.simulate_keystrokes("0 1 1 l .");
    check(cx, &e, r#"["SAVE10","SAVE10"]"#);
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert!(v.payloads[0].error.is_none());
        assert_eq!(v.next_run, 0);
    });
}

#[gpui::test]
fn visual_linewise_paste_undo_and_invalid_sequences(cx: &mut TestAppContext) {
    let (_, e, cx) = start(cx, "one\ntwo\n猫");
    cx.simulate_keystrokes("d z d escape g x y y p");
    check(cx, &e, "one\none\ntwo\n猫");
    cx.simulate_keystrokes("u g g shift-v j g escape d");
    check(cx, &e, "猫");
    cx.simulate_keystrokes("p");
    check(cx, &e, "猫\none\ntwo");
    cx.simulate_keystrokes("g g x");
    check(cx, &e, "\none\ntwo");
    cx.simulate_keystrokes("j l v h c");
    cx.simulate_input("é");
    cx.simulate_keystrokes("escape");
    check(cx, &e, "\née\ntwo");
    cx.simulate_keystrokes("u");
    check(cx, &e, "\none\ntwo");
}

#[gpui::test]
fn insert_keeps_indentation_and_newlines_in_the_same_undo_step(cx: &mut TestAppContext) {
    let (view, e, cx) = start(cx, "");
    cx.simulate_keystrokes("i tab");
    cx.simulate_input("é");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("猫");
    cx.simulate_keystrokes("escape");
    cx.update(|w, cx| {
        let text = e.read(cx).value();
        assert!(text.starts_with([' ', '\t']) && text.contains("é\n") && text.ends_with('猫'));
        assert!(e.focus_handle(cx).is_focused(w));
        assert_eq!(view.read(cx).next_run, 0);
    });
    cx.simulate_keystrokes("u");
    check(cx, &e, "");
}

#[gpui::test]
fn prompts_wrap_restore_focus_and_never_send(cx: &mut TestAppContext) {
    let (view, e, cx) = start(cx, "one\ntwo\none");
    cx.simulate_keystrokes("/");
    cx.simulate_input("one");
    cx.simulate_keystrokes(keys::SEND);
    cx.simulate_keystrokes(keys::REVIEW);
    cx.update(|_, cx| {
        assert!(
            view.read(cx)
                .current_vim()
                .unwrap()
                .read(cx)
                .prompt
                .is_some()
        )
    });
    cx.simulate_keystrokes("enter");
    cx.update(|w, cx| {
        assert!(e.focus_handle(cx).is_focused(w));
        assert_eq!(e.read(cx).cursor(), 8);
    });
    cx.simulate_keystrokes("n");
    cx.update(|_, cx| assert_eq!(e.read(cx).cursor(), 0));
    cx.simulate_keystrokes("shift-n ?");
    cx.simulate_input("two");
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert_eq!(e.read(cx).cursor(), 8));
    for (cmd, message) in [
        (":0", "Line out of range"),
        (":send", "Unknown Vim command"),
        ("/absent", "Pattern not found"),
    ] {
        cx.simulate_keystrokes(&cmd[..1]);
        cx.simulate_input(&cmd[1..]);
        cx.simulate_keystrokes("enter");
        cx.update(|_, cx| {
            assert_eq!(
                view.read(cx).current_vim().unwrap().read(cx).error,
                Some(message)
            )
        });
    }
    cx.simulate_keystrokes(":");
    cx.simulate_input("2");
    cx.simulate_keystrokes("enter enter");
    cx.update(|_, cx| {
        assert_eq!(e.read(cx).cursor(), 4);
        assert_eq!(view.read(cx).next_run, 0);
    });
    check(cx, &e, "one\ntwo\none");
}

#[gpui::test]
fn each_buffer_finishes_insertion_and_cancels_pending_operators_on_blur(cx: &mut TestAppContext) {
    let (view, e, cx) = start(cx, "123");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-d"
    } else {
        "ctrl-d"
    });
    cx.simulate_keystrokes("alt-1 l d alt-2");
    cx.update(|_, cx| {
        let v = view.read(cx);
        assert_eq!(v.active, 1);
        assert!(v.payloads[0].vim.read(cx).pending.is_empty());
    });
    cx.simulate_keystrokes("l i");
    cx.simulate_input("99");
    cx.simulate_keystrokes("alt-1 l");
    cx.update(|_, cx| {
        assert_eq!(e.read(cx).cursor(), 2);
        assert_eq!(
            view.read(cx).payloads[1].body.read(cx).value().as_ref(),
            "19923"
        );
    });
    check(cx, &e, "123");
    cx.simulate_keystrokes("alt-2 u");
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).payloads[1].body.read(cx).value().as_ref(),
            "123"
        )
    });
    cx.simulate_keystrokes("alt-a up tab tab tab tab tab tab tab a");
    cx.simulate_input("\"x\":1");
    cx.simulate_keystrokes("escape alt-d alt-a tab tab tab tab tab tab tab");
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).snapshot(cx).fields.auth.jwt.unwrap().claims,
            r#"{"x":1}"#
        )
    });
    cx.simulate_keystrokes("u");
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx).snapshot(cx).fields.auth.jwt.unwrap().claims,
            "{}"
        )
    });
    check(cx, &e, "123");
}

#[gpui::test]
fn long_text_bodies_keep_independent_scroll_and_form_fields_type_normally(cx: &mut TestAppContext) {
    let text = "word\n".repeat(2000);
    let (view, e, cx) = start(cx, &text);
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.payloads[0].set_format(Format::Text, cx);
            cx.notify();
        })
    });
    cx.simulate_keystrokes("5 0 0 j");
    cx.run_until_parked();
    let offset = cx.update(|_, cx| {
        assert_eq!(e.read(cx).cursor(), 2500);
        let y = e.read(cx).scroll_offset().y;
        assert!(y < px(-1000.));
        y
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-d"
    } else {
        "ctrl-d"
    });
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            assert_eq!(v.payloads[1].body.read(cx).scroll_offset().y, px(0.));
            v.payloads[1].set_format(Format::Form, cx);
            cx.notify();
        })
    });
    cx.simulate_input("dd");
    cx.simulate_keystrokes("alt-1");
    cx.update(|_, cx| {
        assert_eq!(e.read(cx).cursor(), 2500);
        assert_eq!(e.read(cx).scroll_offset().y, offset);
        assert!(
            view.read(cx).payloads[1]
                .body
                .read(cx)
                .value()
                .starts_with("dd")
        );
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-l"
    } else {
        "ctrl-l"
    });
    cx.simulate_input("dd");
    cx.update(|_, cx| assert_eq!(view.read(cx).address(cx), "dd"));
    check(cx, &e, &text);
}

#[gpui::test]
fn opening_a_line_and_repeating_preserves_native_history(cx: &mut TestAppContext) {
    let (_, e, cx) = start(cx, "one\ntwo");
    cx.simulate_keystrokes("o");
    cx.simulate_input("line");
    cx.simulate_keystrokes("escape .");
    check(cx, &e, "one\nline\nline\ntwo");
    cx.simulate_keystrokes("2 u");
    check(cx, &e, "one\ntwo");
    cx.simulate_keystrokes("2 d d");
    check(cx, &e, "");
    cx.simulate_keystrokes("u");
    check(cx, &e, "one\ntwo");
}

#[gpui::test]
fn repeat_includes_native_backspace_across_the_insert_point(cx: &mut TestAppContext) {
    let (_, e, cx) = start(cx, "猫a 犬b");
    cx.simulate_keystrokes("l i backspace");
    cx.simulate_input("é");
    cx.simulate_keystrokes("escape 4 l .");
    check(cx, &e, "éa éb");
    cx.simulate_keystrokes("u");
    check(cx, &e, "éa 犬b");
}
