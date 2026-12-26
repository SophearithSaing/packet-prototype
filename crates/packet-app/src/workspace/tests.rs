use gpui::{EntityInputHandler, TestAppContext, VisualTestContext, point};
use gpui_component::Root;

use super::*;

fn setup(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    open_editor(cx, true)
}

pub(super) fn open_editor(
    cx: &mut TestAppContext,
    demo: bool,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_keys(cx);
    });
    let mut editor = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| {
            Workspace::restore(
                demo,
                &Request::new(Method::Post, String::new()),
                SharedClient::default(),
                window,
                cx,
            )
        });
        editor = Some(workspace.clone());
        Root::new(workspace, window, cx)
    });
    (editor.unwrap(), cx)
}

const SEND: &str = if cfg!(target_os = "macos") {
    "cmd-enter"
} else {
    "ctrl-enter"
};

#[gpui::test]
fn keyboard_send_rejects_remote_hosts_and_invalid_json(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    cx.update(|window, cx| {
        let url = workspace.read(cx).url.clone();
        url.update(cx, |url, cx| {
            url.set_value("http://example.com", window, cx)
        });
    });
    cx.simulate_keystrokes(SEND);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert!(view.payloads[0].notice.unwrap().contains("localhost"));
        assert!(view.client.get().is_none());
    });
    cx.simulate_keystrokes("alt-1");
    cx.simulate_input("x");
    cx.simulate_keystrokes(SEND);
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert_eq!(view.payloads[0].body.read(cx).value().as_ref(), "x");
        assert!(view.payloads[0].error.is_some());
        assert_eq!(view.next_run, 1);
    });
}

#[gpui::test]
fn unresolved_references_follow_the_environment_without_dispatch(cx: &mut TestAppContext) {
    use packet_core::{Environment, Library, Value, Variable};
    let (workspace, cx) = open_editor(cx, false);
    cx.simulate_input("{{host}}/?q={{key}}");
    cx.update(|_, cx| {
        workspace.update(cx, |view, cx| {
            assert!(view.reference_error.is_some());
            let mut env = Environment::new("Local");
            env.variables.push(Variable {
                name: "host".into(),
                value: Value::Text("http://localhost".into()),
            });
            let mut library = Library {
                active_environment: Some(env.id),
                environments: vec![env],
                ..Default::default()
            };
            let jars = SharedJars::default();
            view.configure(&Library::default(), &library, None, &jars, cx);
            assert_eq!(
                view.reference_error,
                Some("Missing variable in this environment.")
            );
            let old = library.clone();
            library.environments[0].variables.push(Variable {
                name: "key".into(),
                value: Value::Secret(Id::new_v4()),
            });
            view.configure(&old, &library, None, &jars, cx);
            assert!(view.reference_error.is_none());
            assert_eq!(view.next_run, 0);
            assert!(view.client.get().is_none());
        })
    });
}

#[gpui::test]
fn keyboard_can_add_rows_to_empty_sections(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    let add = |cx: &mut VisualTestContext, shortcut| {
        cx.simulate_keystrokes(shortcut);
        cx.simulate_keystrokes("enter");
        // GPUI activates a focused div on key release.
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
    };
    cx.simulate_input("http://localhost");
    add(cx, "alt-q");
    cx.simulate_input("x");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("1");
    add(cx, "alt-r");
    cx.simulate_input("X-Region");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("west");
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert_eq!(view.address(cx), "http://localhost?x=1");
        assert_eq!(
            view.fields.headers,
            [packet_core::Field::new("X-Region", "west")]
        );
        assert_eq!(view.next_run, 0);
    });
}

#[gpui::test]
fn query_editor_round_trips_repeated_keys_and_reverts_cell(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    cx.simulate_input("http://localhost?x=1&x=2");
    cx.simulate_keystrokes("alt-q enter");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("a&b");
    cx.update(|_, cx| {
        assert_eq!(
            workspace.read(cx).snapshot(cx).url,
            "http://localhost?x=a%26b&x=2"
        )
    });
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        assert_eq!(
            workspace.read(cx).snapshot(cx).url,
            "http://localhost?x=1&x=2"
        )
    });
    cx.simulate_keystrokes("alt-d");
    cx.update(|_, cx| assert_eq!(workspace.read(cx).fields.params.len(), 2));
}

#[gpui::test]
fn selecting_auth_never_dispatches_and_retains_payload(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    cx.simulate_keystrokes("alt-a down down");
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert_eq!(view.fields.auth.scheme, packet_core::Scheme::Bearer);
        assert_eq!(view.next_run, 0);
        assert!(view.payloads[1].response.as_ref().unwrap().previous);
    });
    cx.simulate_keystrokes("alt-d");
    cx.update(|window, cx| {
        assert!(
            workspace.read(cx).payloads[1]
                .body
                .focus_handle(cx)
                .is_focused(window)
        )
    });
}

#[gpui::test]
fn switching_environments_preserves_each_result_and_marks_only_changed_targets(
    cx: &mut TestAppContext,
) {
    use packet_core::{Environment, Library};
    let (workspace, cx) = open_editor(cx, false);
    let a = Environment::new("A");
    let b = Environment::new("B");
    let mut current = Library {
        active_environment: Some(a.id),
        environments: vec![a.clone(), b.clone()],
        ..Default::default()
    };
    let jars = SharedJars::default();
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            let reply = |text: &str| packet_services::Reply {
                captures: Default::default(),
                status: "200 OK".into(),
                elapsed_ms: 1,
                media_type: "text/plain".into(),
                data: text.as_bytes().to_vec(),
                headers: vec![],
            };
            view.configure(&current, &current, None, &jars, cx);
            view.payloads[0].set_response(reply("A"), false, window, cx);
            let mut other = current.clone();
            other.active_environment = Some(b.id);
            view.set_target_pending(true, window, cx);
            view.send(window, cx);
            assert_eq!(view.next_run, 0);
            view.set_target_pending(false, window, cx);
            view.configure(&current, &other, None, &jars, cx);
            assert!(view.payloads[0].response.is_none());
            view.payloads[0].set_response(reply("B"), false, window, cx);
            let mut edited = other.clone();
            edited.environments[0].production = true;
            view.configure(&other, &edited, None, &jars, cx);
            assert!(!view.payloads[0].response.as_ref().unwrap().previous);
            current.environments = edited.environments.clone();
            view.configure(&edited, &current, None, &jars, cx);
            let response = view.payloads[0].response.as_ref().unwrap();
            assert!(response.previous);
            assert_eq!(response.body.read(cx).value().as_ref(), "A");
            view.configure(&current, &edited, None, &jars, cx);
            let response = view.payloads[0].response.as_ref().unwrap();
            assert!(!response.previous);
            assert_eq!(response.body.read(cx).value().as_ref(), "B");
        })
    });
}

#[gpui::test]
fn editing_a_reviewed_request_invalidates_approval(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    cx.simulate_input("https://example.invalid");
    cx.simulate_keystrokes(SEND);
    cx.run_until_parked();
    cx.update(|window, cx| {
        workspace.read(cx).url.clone().update(cx, |url, cx| {
            url.replace_all("https://changed.invalid", window, cx)
        });
    });
    cx.simulate_prompt_answer("Send");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert!(view.client.get().is_none());
        assert_eq!(
            view.payloads[0].notice,
            Some("Inputs changed. Review and send again.")
        );
    });
}

#[gpui::test]
fn cancelling_production_confirmation_does_not_start_http(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    cx.update(|_, cx| {
        workspace.update(cx, |view, _| {
            let mut env = packet_core::Environment::new("Live");
            env.production = true;
            view.environment = Some(env);
        })
    });
    cx.simulate_input("http://localhost:8080");
    cx.simulate_keystrokes(SEND);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert!(view.client.get().is_none());
        assert_eq!(view.payloads[0].notice, Some("Cancelled before sending."));
    });
}

#[gpui::test]
fn rename_rejects_duplicates_and_keeps_the_same_case(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    cx.simulate_keystrokes("alt-2 f2");
    cx.simulate_input("Standard");
    cx.simulate_keystrokes("enter");
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert!(view.rename.is_some());
        assert_eq!(view.payloads[1].name.as_ref(), "With coupon");
    });
    cx.simulate_keystrokes("escape f2");
    cx.simulate_input("Partner");
    cx.simulate_keystrokes("enter");
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert!(view.rename.is_none());
        assert_eq!(view.payloads[1].name.as_ref(), "Partner");
        assert!(view.payloads[1].response.is_some());
    });
}

#[gpui::test]
fn text_format_follows_a_case_and_its_duplicate(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    cx.simulate_keystrokes("alt-1");
    cx.simulate_input("invalid");
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            assert!(view.payloads[0].error.is_some());
            view.payloads[0].set_format(Format::Text, cx);
            view.add(true, window, cx);
            let copy = view.payloads[1].id;
            view.move_case(-1, window, cx);
            assert_eq!(view.payloads[0].id, copy);
            assert_eq!(view.payloads[0].format, Format::Text);
            assert!(view.payloads[0].error.is_none());
            view.delete_case(window, cx);
        })
    });
    cx.simulate_prompt_answer("Delete");
    cx.run_until_parked();
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            view.delete_case(window, cx);
            assert_eq!(view.payloads.len(), 1);
            assert_eq!(view.payloads[0].name.as_ref(), "Standard");
        })
    });
}

#[gpui::test]
fn offline_example_never_dispatches(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    cx.simulate_keystrokes(SEND);
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert!(view.client.get().is_none());
        assert!(view.payloads[1].notice.is_none());
    });
}

#[gpui::test]
fn local_post_returns_to_the_original_case(cx: &mut TestAppContext) {
    // GPUI tests use a single-threaded scheduler. Deliver the response from it
    // and exercise the real sockets separately in packet-services.
    let (tx, rx) = async_channel::bounded(1);
    let (workspace, cx) = open_editor(cx, false);
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            view.add(false, window, cx);
            view.start(async move { rx.recv().await.unwrap() }, window, cx);
        });
    });
    cx.run_until_parked();
    cx.simulate_input("123");
    cx.simulate_keystrokes(SEND);
    cx.simulate_keystrokes(SEND);
    cx.update(|_, cx| assert_eq!(workspace.read(cx).next_run, 1));
    cx.simulate_input("4");
    cx.simulate_keystrokes("alt-1");
    tx.try_send(Ok(packet_services::Reply {
        captures: Default::default(),
        status: "200 OK".into(),
        media_type: "application/json".into(),
        elapsed_ms: 1,
        data: b"true".to_vec(),
        headers: vec![],
    }))
    .unwrap();
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert_eq!(view.active, 0);
        assert!(view.payloads[0].response.is_none());
        let response = view.payloads[1].response.as_ref().unwrap();
        assert!(response.previous);
        assert_eq!(response.body.read(cx).value().as_ref(), "true");
    });
}

#[gpui::test]
fn cancelling_drops_the_response_future(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    let (tx, rx) = async_channel::bounded(1);
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            view.start(async move { rx.recv().await.unwrap() }, window, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| workspace.update(cx, |view, cx| view.cancel(cx)));
    cx.run_until_parked();
    assert!(tx.is_closed());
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
fn navigate_payload_strip_without_editing(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    cx.simulate_keystrokes("alt-1 escape end left");
    cx.update(|window, cx| {
        let view = workspace.read(cx);
        assert_eq!(view.active, 1);
        assert!(view.tab_focus.is_focused(window));
    });
    cx.simulate_keystrokes("home enter");
    cx.update(|window, cx| {
        let view = workspace.read(cx);
        assert_eq!(view.active, 0);
        assert!(view.payloads[0].body.focus_handle(cx).is_focused(window));
        assert_eq!(view.revision, 0);
    });
}

#[gpui::test]
fn inspect_and_copy_original_without_sending_or_editing(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    let raw = "{\"total\":12}\r\n";
    cx.update(|window, cx| {
        workspace.update(cx, |view, cx| {
            view.payloads[1].set_response(
                packet_services::Reply {
                    captures: Default::default(),
                    status: "422 Unprocessable Entity".into(),
                    elapsed_ms: 12,
                    media_type: "application/json".into(),
                    data: raw.as_bytes().to_vec(),
                    headers: vec![
                        ("set-cookie".into(), "session=secret; Path=/".into()),
                        ("x-id".into(), "123".into()),
                    ],
                },
                false,
                window,
                cx,
            );
            cx.notify();
        });
    });
    let visible = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace.read(cx).payloads[1]
                .response
                .as_ref()
                .unwrap()
                .body
                .read(cx)
                .value()
                .to_string()
        })
    };
    assert!(visible(cx).contains("\n  \"total\": 12"));
    let copy = if cfg!(target_os = "macos") {
        "cmd-shift-c"
    } else {
        "ctrl-shift-c"
    };
    cx.simulate_keystrokes(copy);
    assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), raw);
    cx.simulate_keystrokes("alt-h");
    assert!(visible(cx).contains("x-id: 123"));
    assert!(!visible(cx).contains("secret"));
    cx.simulate_keystrokes("alt-c");
    assert_eq!(visible(cx), "session=••••");
    cx.simulate_keystrokes(copy);
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().unwrap(),
        "session=••••"
    );
    cx.simulate_keystrokes("alt-b alt-p alt-w alt-x");
    assert_eq!(visible(cx).trim_end(), raw.trim_end());
    cx.simulate_keystrokes("alt-f");
    cx.update(|_, cx| {
        let view = workspace.read(cx);
        assert!(view.expanded);
        assert!(
            view.payloads[1]
                .response
                .as_ref()
                .unwrap()
                .body
                .read(cx)
                .search_activation_revision()
                > 0
        );
        assert_eq!(view.revision, 0);
        assert_eq!(view.next_run, 0);
    });
}

#[gpui::test]
fn scrolling_a_large_read_only_response_keeps_request_editable(cx: &mut TestAppContext) {
    let (workspace, cx) = setup(cx);
    let large = "12345\n".repeat(20_000);
    let response = cx.update(|window, cx| {
        workspace.update(cx, |workspace, cx| {
            let case = &mut workspace.payloads[1];
            case.set_response(
                packet_services::Reply {
                    captures: Default::default(),
                    status: "200 OK".into(),
                    elapsed_ms: 12,
                    media_type: "text/plain".into(),
                    data: large.as_bytes().to_vec(),
                    headers: vec![],
                },
                false,
                window,
                cx,
            );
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
