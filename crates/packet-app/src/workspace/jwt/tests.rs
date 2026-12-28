use super::*;
use crate::workspace::tests::open_editor;
use gpui::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use gpui_component::WindowExt;
use packet_core::{Check, Environment, Library};

struct Keys;
impl Credentials for Keys {
    fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
        Ok("test-only-3QpV4K9J4iCzXw762rHDBvgg".into())
    }
    fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
        unreachable!()
    }
}

fn enter(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("enter");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
}
fn replace(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input(text);
    cx.run_until_parked();
}

#[gpui::test]
fn claims_have_their_own_keyboard_editor_and_expiration(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    cx.simulate_keystrokes("alt-d");
    cx.simulate_input(r#"{"body":1}"#);
    cx.simulate_keystrokes("alt-a up");
    cx.update(|_, cx| {
        let v = workspace.read(cx);
        assert_eq!(v.fields.auth.scheme, Scheme::Jwt);
        assert_eq!(v.fields.auth.jwt.as_ref().unwrap().minutes, Some(15));
    });
    cx.simulate_keystrokes("tab tab tab tab tab");
    enter(cx);
    cx.update(|_, cx| {
        assert!(
            workspace
                .read(cx)
                .fields
                .auth
                .jwt
                .as_ref()
                .unwrap()
                .secret_base64
        )
    });
    cx.simulate_keystrokes("tab");
    enter(cx); // Format focuses the claims editor
    cx.update(|w, cx| {
        assert!(
            workspace
                .read(cx)
                .jwt
                .as_ref()
                .unwrap()
                .claims
                .focus_handle(cx)
                .is_focused(w)
        )
    });
    replace(cx, r#"{"sub":"{{id}}","exp":1000}"#);
    cx.update(|w, cx| {
        workspace.update(cx, |v, cx| {
            assert!(v.jwt.as_ref().unwrap().manual);
            v.format_claims(w, cx);
        })
    });
    cx.simulate_keystrokes("escape");
    cx.update(|w, cx| {
        let v = workspace.read(cx);
        assert!(
            !v.jwt
                .as_ref()
                .unwrap()
                .claims
                .focus_handle(cx)
                .is_focused(w)
        );
        let req = v.snapshot(cx);
        assert_eq!(req.cases[0].body, r#"{"body":1}"#);
        assert!(req.fields.auth.jwt.unwrap().claims.contains('\n'));
        assert_eq!(v.next_run, 0);
    });
    cx.simulate_keystrokes("alt-d alt-a");
    cx.update(|_, cx| assert!(workspace.read(cx).jwt.as_ref().unwrap().manual));
}

#[gpui::test]
fn keyboard_changes_the_algorithm_and_rejects_short_direct_secrets(cx: &mut TestAppContext) {
    let (workspace, cx) = open_editor(cx, false);
    cx.simulate_keystrokes("alt-a up tab");
    enter(cx);
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let v = workspace.read(cx);
        assert_eq!(
            v.fields.auth.jwt.as_ref().unwrap().algorithm,
            JwtAlgorithm::HS384
        );
    });
    cx.simulate_keystrokes("alt-a tab tab tab tab");
    enter(cx);
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    cx.simulate_input("short");
    enter(cx);
    cx.update(|w, cx| {
        assert!(w.has_active_dialog(cx));
        let view = workspace.read(cx);
        assert_eq!(view.fields.auth.credential, Credential::Missing);
        assert!(view.jwt.as_ref().unwrap().token.is_none());
        assert_eq!(view.next_run, 0);
    });
    cx.simulate_keystrokes("escape");
    cx.update(|w, cx| assert!(!w.has_active_dialog(cx)));
}

#[gpui::test]
fn preview_copy_reveal_and_invalidation_are_local(cx: &mut TestAppContext) {
    let clock = cx.executor();
    let (workspace, cx) = open_editor(cx, false);
    cx.simulate_keystrokes("alt-a up");
    let env = Environment::new("Staging");
    let library = Library {
        active_environment: Some(env.id),
        environments: vec![env.clone()],
        ..Default::default()
    };
    cx.update(|_, cx| {
        workspace.update(cx, |v, cx| {
            v.configure(&library, &library, None, &Default::default(), cx);
            v.fields.auth.credential = Credential::Stored([(env.id, Id::new_v4())].into());
            v.preview_with(Keys, cx);
        })
    });
    clock.advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let panel = workspace.read(cx).jwt.as_ref().unwrap();
        assert!(panel.token.is_some() && panel.reveal.is_none());
    });
    cx.simulate_keystrokes("tab tab tab tab tab tab tab");
    cx.update(|w, cx| {
        assert!(
            workspace
                .read(cx)
                .jwt
                .as_ref()
                .unwrap()
                .claims
                .focus_handle(cx)
                .is_focused(w)
        )
    });
    cx.simulate_keystrokes("escape tab tab");
    enter(cx);
    cx.update(|_, cx| assert!(workspace.read(cx).jwt.as_ref().unwrap().reveal.is_some()));
    cx.simulate_keystrokes("tab");
    enter(cx);
    let text = cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(text.starts_with("eyJ") && text.split('.').count() == 3);
    clock.advance_clock(Duration::from_secs(11));
    cx.run_until_parked();
    cx.update(|w, cx| {
        workspace.update(cx, |v, cx| {
            let panel = v.jwt.as_ref().unwrap();
            assert!(panel.reveal.is_none());
            assert_eq!(panel.token.as_deref(), Some(text.as_str()));
            assert!(
                !serde_json::to_string(&v.snapshot(cx))
                    .unwrap()
                    .contains(&text)
            );
            panel.claims.focus_handle(cx).focus(w, cx);
        })
    });
    replace(cx, "{\n\"sub\":}");
    cx.update(|_, cx| {
        let p = workspace.read(cx).jwt.as_ref().unwrap();
        assert!(p.syntax.as_ref().unwrap().contains("Ln 2, Col"));
        assert!(p.token.is_none() && !p.copied);
    });
    replace(cx, "{}");
    cx.update(|_, cx| workspace.update(cx, |v, cx| v.preview_with(Keys, cx)));
    clock.advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    cx.update(|_, cx| {
        workspace.update(cx, |v, cx| {
            assert!(v.jwt.as_ref().unwrap().token.is_some());
            v.reveal_jwt(cx);
            v.configure(&library, &Library::default(), None, &Default::default(), cx);
            let p = v.jwt.as_ref().unwrap();
            assert!(p.token.is_none() && p.reveal.is_none());
            assert!(v.client.get().is_none());
            assert_eq!(v.next_run, 0);
        })
    });
}
