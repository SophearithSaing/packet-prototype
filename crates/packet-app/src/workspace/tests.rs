use gpui::{EntityInputHandler, TestAppContext, VisualTestContext, point};
use gpui_component::Root;

use super::*;

fn setup(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_keys(cx);
    });
    let mut editor = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(true, window, cx));
        editor = Some(workspace.clone());
        Root::new(workspace, window, cx)
    });
    (editor.unwrap(), cx)
}

#[gpui::test]
fn duplicate_copies_text_without_sharing_history_or_results(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    cx.simulate_keystrokes("alt-2");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-d"
    } else {
        "ctrl-d"
    });
    cx.update(|window, cx| {
        let view = workspace.read(cx);
        assert_eq!(view.active, 3);
        let copy = &view.payloads[3];
        assert_ne!(copy.body, view.payloads[1].body);
        assert_eq!(
            copy.body.read(cx).value(),
            view.payloads[1].body.read(cx).value()
        );
        assert!(copy.response.is_none());
        assert!(copy.body.focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
fn composition_and_clipboard_preserve_unicode(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    cx.simulate_keystrokes("alt-1");
    cx.update(|window, cx| {
        let body = workspace.read(cx).payloads[0].body.clone();
        body.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.replace_and_mark_text_in_range(None, "ka", Some(2..2), window, cx);
            assert_eq!(input.marked_text_range(window, cx), Some(0..2));
            input.replace_text_in_range(None, "か📦", window, cx);
            assert_eq!(input.value().as_ref(), "か📦");
            assert_eq!(input.marked_text_range(window, cx), None);
            input.select_all(window, cx);
        });
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    });
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "か📦");
}

#[gpui::test]
fn edits_selection_and_undo_belong_to_one_payload(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    cx.simulate_keystrokes("alt-2");
    let (body, original) = cx.update(|_, cx| {
        let body = workspace.read(cx).payloads[1].body.clone();
        let text = body.read(cx).value();
        (body, text)
    });
    cx.simulate_input("x");
    cx.simulate_keystrokes("shift-left");
    let (edited, selection) = cx.update(|_, cx| {
        let editor = body.read(cx);
        assert_ne!(editor.value(), original);
        assert_eq!(editor.selected_range().len(), 1);
        (editor.value(), editor.selected_range())
    });
    cx.simulate_keystrokes("alt-1");
    cx.update(|_, cx| {
        let workspace = workspace.read(cx);
        assert_eq!(workspace.active, 0);
        assert!(workspace.payloads[0].response.is_none());
        assert!(workspace.payloads[1].response.as_ref().unwrap().previous);
    });
    cx.simulate_input("y");
    cx.simulate_keystrokes("alt-2");
    cx.update(|_, cx| {
        assert_eq!(body.read(cx).value(), edited);
        assert_eq!(body.read(cx).selected_range(), selection);
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    cx.update(|_, cx| assert_eq!(body.read(cx).value(), original));
}

#[gpui::test]
fn scrolling_a_large_read_only_response_keeps_request_editable(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    let large = "12345\n".repeat(20_000);
    let response = cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            let case = &mut workspace.payloads[1];
            case.set_response("200 OK".into(), 12, large.clone(), window, cx);
            cx.notify();
            case.response.as_ref().unwrap().body.clone()
        })
    });
    cx.run_until_parked();
    cx.update(|window, cx| response.focus_handle(cx).focus(window, cx));
    cx.simulate_input("x");
    cx.update(|_, cx| {
        assert_eq!(response.read(cx).value().as_ref(), large);
        response.update(cx, |state, cx| {
            state.set_scroll_offset(point(px(0.), px(-5000.)), cx)
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-2");
    cx.simulate_input("z");
    cx.update(|_, cx| {
        let body = workspace.read(cx).payloads[1].body.read(cx);
        assert!(body.value().contains('z'));
        assert_eq!(body.scroll_offset().y, px(0.));
        assert!(response.read(cx).scroll_offset().y < px(-1000.));
    });
}
