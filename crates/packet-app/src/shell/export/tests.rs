use super::*;
use gpui::{KeyUpEvent, Keystroke, VisualTestContext};
use gpui_component::Root;
use std::path::Path;

fn enter(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("enter");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
}

fn workspace<'a>(
    cx: &'a mut gpui::TestAppContext,
    db: &Path,
    duplicate: bool,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_keys(cx);
        crate::workspace::bind_keys(cx);
    });
    let mut page = None;
    let (mut store, mut library) = Store::open(db).unwrap();
    let root = Entry::new("Orders", None, Kind::Collection);
    let saved = Entry::new(
        "Find order",
        Some(root.id),
        Kind::Request(Request::new(Method::Get, "https://example.org/saved".into()).into()),
    );
    library.entries.extend([
        Entry::new("Other", None, Kind::Collection),
        root.clone(),
        saved.clone(),
    ]);
    if duplicate {
        library.upsert(Entry::new(
            "Duplicate",
            Some(root.id),
            Kind::Request(Request::new(Method::Get, "https://example.org/saved".into()).into()),
        ));
    }
    store.save(&library).unwrap();
    let (_, cx) = cx.add_window_view(|w, cx| {
        let shell = cx.new(|cx| {
            let mut s = Shell::empty(false, cx);
            s.store = Some(store);
            s.library = library;
            s.open(&saved, w, cx);
            s.reveal(root.id, w, cx);
            s
        });
        page = Some(shell.clone());
        Root::new(shell, w, cx)
    });
    (page.unwrap(), cx)
}

fn palette(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    });
    cx.simulate_input("export");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
}

#[track_caller]
fn choose(cx: &mut VisualTestContext, path: Option<&Path>) {
    cx.simulate_keystrokes(keys::SEND);
    cx.run_until_parked();
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| path.map(Path::to_owned));
    cx.run_until_parked();
}

#[gpui::test]
fn cancel_or_retry_save_as_without_losing_the_preview(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("existing.json");
    std::fs::write(&path, "original").unwrap();
    let (page, cx) = workspace(cx, &temp.path().join("db"), false);
    cx.simulate_keystrokes("shift-f10 down down down down enter");
    cx.run_until_parked();
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab tab tab");
    enter(cx);
    #[cfg(debug_assertions)]
    assert!(cx.debug_bounds("file-preview").is_some());
    choose(cx, None);
    choose(cx, Some(&temp.path().join("missing/new.json")));
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    #[cfg(debug_assertions)]
    assert!(cx.debug_bounds("file-preview").is_some());
    choose(cx, Some(&path));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
    cx.simulate_keystrokes("escape");
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
    choose(cx, Some(&path));
    cx.simulate_keystrokes("tab");
    enter(cx);
    cx.update(|w, cx| {
        assert!(!w.has_active_dialog(cx));
        let shell = page.read(cx);
        assert_eq!(shell.exported.as_ref(), Some(&path));
        assert!(shell.client.get().is_none());
        let expected = Collection::new(&shell.library, shell.library.entries[1].id)
            .unwrap()
            .render(Target::Postman { active_only: false }, &HashSet::new())
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), expected.text.as_bytes());
    });
}

#[gpui::test]
fn unsaved_edits_require_an_explicit_save(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("db");
    let (page, cx) = workspace(cx, &db, false);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-l"
    } else {
        "ctrl-l"
    });
    cx.simulate_input("https://example.org/edited");
    palette(cx);
    cx.simulate_keystrokes(keys::SEND);
    assert!(!cx.did_prompt_for_new_path());
    enter(cx);
    let first = temp.path().join("first.yaml");
    choose(cx, Some(&first));
    let file = std::fs::read_to_string(&first).unwrap();
    assert!(file.contains("/saved") && !file.contains("/edited"));
    cx.update(|_, cx| assert!(page.read(cx).drafts[0].dirty(cx)));
    palette(cx);
    cx.simulate_keystrokes("tab");
    enter(cx);
    let updated = temp.path().join("updated.yaml");
    choose(cx, Some(&updated));
    assert!(
        std::fs::read_to_string(updated)
            .unwrap()
            .contains("/edited")
    );
    assert!(
        Store::open(&db).unwrap().1.entries[2]
            .request()
            .unwrap()
            .url
            .ends_with("/edited")
    );
    cx.update(|_, cx| {
        assert!(!page.read(cx).drafts[0].dirty(cx));
        assert!(page.read(cx).client.get().is_none());
    });
}

#[gpui::test]
fn failed_workspace_save_keeps_edits_and_allows_saved_export(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("db");
    let (page, cx) = workspace(cx, &db, false);
    let (mut other, mut library) = Store::open(&db).unwrap();
    library.upsert(Entry::new("Concurrent edit", None, Kind::Collection));
    other.save(&library).unwrap();
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-l"
    } else {
        "ctrl-l"
    });
    cx.simulate_input("https://example.org/unsaved");
    palette(cx);
    cx.simulate_keystrokes("tab");
    enter(cx);
    cx.update(|w, cx| {
        assert!(w.has_active_dialog(cx));
        assert!(page.read(cx).drafts[0].dirty(cx));
    });
    assert_eq!(Store::open(&db).unwrap().1, library);
    enter(cx);
    let output = temp.path().join("saved.yaml");
    choose(cx, Some(&output));
    let file = std::fs::read_to_string(output).unwrap();
    assert!(file.contains("/saved") && !file.contains("/unsaved"));
    cx.update(|_, cx| assert!(page.read(cx).drafts[0].dirty(cx)));
}

#[gpui::test]
fn conflicts_block_save_until_one_request_is_unchecked(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let (_page, cx) = workspace(cx, &temp.path().join("db"), true);
    palette(cx);
    cx.simulate_keystrokes(keys::SEND);
    assert!(!cx.did_prompt_for_new_path());
    cx.simulate_keystrokes("shift-tab");
    enter(cx);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let path = temp.path().join("chosen.yaml");
    choose(cx, Some(&path));
    assert_eq!(packet_services::import::load(&path).unwrap().requests, 1);
}
