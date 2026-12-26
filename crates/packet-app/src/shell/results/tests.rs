use super::*;
use gpui::{TestAppContext, VisualTestContext};
use gpui_component::Root;
use packet_core::{Environment, Value, Variable};

const REVIEW: &str = if cfg!(target_os = "macos") {
    "cmd-shift-enter"
} else {
    "ctrl-shift-enter"
};

fn setup(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::shell::bind_keys(cx);
        crate::workspace::bind_keys(cx);
    });
    let mut page = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| {
            let mut shell = Shell::empty(false, cx);
            for (i, port) in [8000, 8001, 8002, 8000].into_iter().enumerate() {
                let mut env = Environment::new(&format!("Target {i}"));
                env.production = i == 2;
                env.variables.push(Variable {
                    name: "host".into(),
                    value: Value::Text(format!("http://localhost:{port}")),
                });
                shell.library.environments.push(env);
            }
            shell.library.active_environment = Some(shell.library.environments[0].id);
            let request = Request::new(Method::Post, "{{host}}/orders".into());
            shell.open(
                &Entry::new("Orders", None, Kind::Request(request.into())),
                window,
                cx,
            );
            shell
        });
        page = Some(shell.clone());
        Root::new(shell, window, cx)
    });
    (page.unwrap(), cx)
}

fn enter(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
}

#[gpui::test]
fn review_and_default_cancel_never_start_http(cx: &mut TestAppContext) {
    let (shell, cx) = setup(cx);
    cx.simulate_keystrokes(REVIEW);
    cx.run_until_parked();
    cx.simulate_keystrokes("down down down space");
    enter(cx);
    cx.simulate_keystrokes(REVIEW);
    cx.update(|window, cx| assert!(window.has_active_dialog(cx)));
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    cx.simulate_keystrokes(REVIEW);
    cx.run_until_parked();
    cx.simulate_keystrokes("down space down space");
    enter(cx);
    cx.simulate_keystrokes(REVIEW);
    cx.simulate_keystrokes("tab tab tab tab");
    enter(cx);
    enter(cx);
    cx.update(|window, cx| assert!(window.has_active_dialog(cx)));
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        assert!(!window.has_active_dialog(cx));
        let shell = shell.read(cx);
        assert!(shell.run.is_none() && shell.client.get().is_none());
        assert_eq!(
            shell.library.active_environment,
            Some(shell.library.environments[0].id)
        );
    });
}

fn reply(status: &str, body: &str) -> Reply {
    Reply {
        captures: Default::default(),
        status: status.into(),
        elapsed_ms: 5,
        media_type: "application/json".into(),
        data: body.as_bytes().to_vec(),
        headers: vec![("set-cookie".into(), "sid=private".into())],
    }
}

#[gpui::test]
fn out_of_order_replies_and_cancellation_keep_independent_panes(cx: &mut TestAppContext) {
    let (shell, cx) = setup(cx);
    let mut senders = Vec::new();
    let (snapshot, ids) = cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            let editor = shell.drafts[0].editor.read(cx);
            let snapshot = Snapshot {
                request: editor.snapshot(cx),
                inherited: editor.inherited_auth(),
            };
            let jobs = [1, 0, 2].map(|index| {
                let env = &shell.library.environments[index];
                let target = Destination {
                    id: env.id,
                    name: env.name.clone(),
                    production: env.production,
                    origin: "http://localhost".into(),
                };
                let (tx, rx) = async_channel::bounded(1);
                senders.push(tx);
                (target, async move { rx.recv().await.unwrap() })
            });
            let ids = jobs.each_ref().map(|(d, _)| d.id);
            shell.watch(
                snapshot.clone(),
                window.focused(cx),
                jobs.into(),
                window,
                cx,
            );
            (snapshot, ids)
        })
    });
    cx.run_until_parked();
    senders[1]
        .try_send(Ok(reply(
            "422 Unprocessable Content",
            r#"{"error":"invalid"}"#,
        )))
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-2 alt-h");
    senders[0]
        .try_send(Ok(reply("200 OK", r#"{"z":1,"a":2}"#)))
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(window.has_active_dialog(cx)));
    enter(cx);
    cx.update(|_, cx| assert_eq!(shell.read(cx).run.as_ref().unwrap().pending(), 1));
    cx.simulate_keystrokes("alt-3 alt-escape alt-1 alt-x");
    cx.run_until_parked();
    assert!(senders[2].is_closed());
    cx.update(|_, cx| {
        let run = shell.read(cx).run.as_ref().unwrap();
        assert!(run.expanded);
        assert_eq!(run.ids(), ids);
        assert_eq!(
            run.summary(),
            "1 succeeded   ·   1 failed   ·   1 cancelled"
        );
        let Outcome::Reply(first) = &run.columns[0].outcome else {
            panic!()
        };
        let Outcome::Reply(second) = &run.columns[1].outcome else {
            panic!()
        };
        assert_eq!(
            first.body.read(cx).value().as_ref(),
            "{\n  \"z\": 1,\n  \"a\": 2\n}"
        );
        assert_eq!(
            second.body.read(cx).value().as_ref(),
            "set-cookie: sid=••••"
        );
        assert_eq!(second.reply.text(), Some(r#"{"error":"invalid"}"#));
    });
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(REVIEW);
    cx.run_until_parked();
    cx.update(|window, cx| assert!(window.has_active_dialog(cx)));
    cx.simulate_keystrokes("escape escape");
    cx.update(|_, cx| {
        let shell = shell.read(cx);
        assert!(shell.run.is_none());
        assert_eq!(shell.last_run.as_ref().unwrap().ids(), ids);
        assert_eq!(
            shell.drafts[0].editor.read(cx).snapshot(cx),
            snapshot.request
        );
        assert_eq!(shell.library.active_environment, Some(ids[1]));
    });
}
