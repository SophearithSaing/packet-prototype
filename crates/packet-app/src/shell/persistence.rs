use super::*;
use packet_core::Credentials;
use packet_services::credentials::Vault;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Close {
    Tab(Id),
    Window,
}

impl Shell {
    pub(super) fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Loading;
        cx.notify();
        let load = cx.background_spawn(async { Store::load() });
        cx.spawn_in(window, async move |shell, cx| {
            let result = load.await;
            let _ = shell.update_in(cx, |shell, window, cx| shell.loaded(result, window, cx));
        })
        .detach();
    }

    fn loaded(
        &mut self,
        result: Result<(Store, Library), &'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.welcome.focus(window, cx);
        match result {
            Ok((store, mut library)) => {
                if keys::validate(&library.preferences, cx).is_err() {
                    library.preferences.send_key = None;
                    library.preferences.review_key = None;
                    self.error = Some("Saved shortcuts conflict on this device. Using defaults.");
                }
                keys::apply(&library.preferences, cx);
                if !library.preferences.restore_tabs {
                    library.tabs.clear();
                    library.active = None;
                }
                self.journal = Some(store.history.clone());
                self.phase = Phase::Ready;
                self.store = Some(store);
                self.library = library;
                self.explorer.visible = window.viewport_size().width >= px(1180.)
                    && self
                        .library
                        .entries
                        .iter()
                        .any(|e| e.kind == Kind::Collection);
                // Restoring tabs in strip order is not a sequence of user visits.
                self.saved_recent.clone_from(&self.library.recent);
                for id in self.library.tabs.clone() {
                    self.reopen(id, window, cx);
                }
                if let Some(id) = self.library.active {
                    self.reopen(id, window, cx);
                }
                self.library.recent.clone_from(&self.saved_recent);
            }
            Err(error) => self.phase = Phase::Failed(error),
        }
        cx.notify();
    }

    // Only publish a new tree after the transaction commits. Keep a single
    // writer, moving the connection to the background for each transaction.
    pub(super) fn write(
        &mut self,
        next: Library,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<(), &'static str>, &mut Window, &mut Context<Self>)
        + 'static,
    ) {
        self.write_with_secrets(next, vec![], window, cx, done);
    }

    pub(super) fn write_with_secrets(
        &mut self,
        next: Library,
        writes: Vec<(Id, Id, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<(), &'static str>, &mut Window, &mut Context<Self>)
        + 'static,
    ) {
        let Some(mut store) = self.store.take() else {
            cx.defer_in(window, move |shell, window, cx| {
                done(shell, Err("Workspace busy. Try again."), window, cx)
            });
            return;
        };
        self.phase = Phase::Saving;
        let target_change = self.library.environment() != next.environment();
        let mut updating = Vec::new();
        for draft in &self.drafts {
            let auth_changes = self
                .library
                .collection(draft.parent)
                .is_some_and(|collection| {
                    self.library.collection_auth.get(&collection.id)
                        != next.collection_auth.get(&collection.id)
                });
            if target_change || (auth_changes && draft.editor.read(cx).inherits_auth()) {
                draft
                    .editor
                    .update(cx, |editor, cx| editor.set_target_pending(true, window, cx));
                updating.push(draft.editor.downgrade());
            }
        }
        self.error = None;
        cx.notify();
        let save = cx.background_spawn(async move {
            // All keys are fresh. Publish their references together or keep the old ones.
            let result = writes
                .iter()
                .try_for_each(|(scope, key, text)| Vault.write(Some(*scope), *key, text))
                .and_then(|()| store.save(&next));
            if result.is_err() {
                for (scope, key, _) in writes {
                    Vault.discard(scope, key);
                }
            }
            (store, next, result)
        });
        cx.spawn_in(window, async move |shell, cx| {
            let (store, next, result) = save.await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                shell.store = Some(store);
                shell.phase = Phase::Ready;
                for editor in updating {
                    let _ = editor.update(cx, |editor, cx| {
                        editor.set_target_pending(false, window, cx)
                    });
                }
                if result.is_ok() {
                    shell.captures.invalidate_changes(&shell.library, &next);
                    for old in &shell.library.environments {
                        if !next.environments.iter().any(|e| e.id == old.id)
                            && let Ok(mut jars) = shell.jars.lock()
                        {
                            jars.clear(old.id);
                        }
                    }
                    for draft in &shell.drafts {
                        draft.editor.update(cx, |editor, cx| {
                            editor.configure(&shell.library, &next, draft.parent, &shell.jars, cx)
                        });
                    }
                    shell.saved_recent.clone_from(&next.recent);
                    shell.library = next;
                }
                done(shell, result, window, cx);
                shell.flush_captures(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn save_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.demo && self.phase == Phase::Ready && !self.drafts.is_empty() {
            self.commit(None, true, window, cx);
        }
    }

    pub fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.run.is_some() {
            if !window.has_active_dialog(cx) {
                self.leave_results(true, window, cx);
            }
            return;
        }
        if self.phase == Phase::Saving {
            return;
        }
        if self.demo || matches!(self.phase, Phase::Loading | Phase::Failed(_)) {
            window.remove_window();
        } else if !window.has_active_dialog(cx) {
            self.close(Close::Window, window, cx);
        }
    }

    pub(super) fn close(&mut self, target: Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo || self.prompting || self.phase != Phase::Ready {
            return;
        }
        let dirty = self.drafts.iter().any(|draft| {
            (target == Close::Window || target == Close::Tab(draft.id)) && draft.dirty(cx)
        });
        if !dirty {
            self.commit(Some(target), false, window, cx);
            return;
        }
        let message = match target {
            Close::Window => "Save all edited requests before closing Packet?".to_owned(),
            Close::Tab(id) => {
                let Some(draft) = self.drafts.iter().find(|d| d.id == id) else {
                    return;
                };
                format!("Save changes to “{}”?", draft.name)
            }
        };
        self.prompting = true;
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &message,
            Some("Discard loses unsaved edits. Responses are kept only in open tabs."),
            &["Cancel", "Discard", "Save"],
            cx,
        );
        cx.spawn_in(window, async move |shell, cx| {
            let answer = answer.await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                shell.prompting = false;
                if let Ok(choice @ (1 | 2)) = answer {
                    shell.commit(Some(target), choice == 2, window, cx);
                }
            });
        })
        .detach();
    }

    fn commit(
        &mut self,
        close: Option<Close>,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.library.clone();
        next.tabs.clear();
        let mut revisions = Vec::new();
        let mut saved = Vec::new();
        let active = self.drafts.get(self.active).map(|d| d.id);
        for draft in &self.drafts {
            let editor = draft.editor.read(cx);
            let id = draft.id;
            let targeted = match close {
                Some(Close::Window) => true,
                Some(Close::Tab(tab)) => tab == id,
                None => active == Some(id),
            };
            if targeted {
                revisions.push((id, editor.revision));
                if save {
                    next.upsert(Entry {
                        id,
                        parent: draft.parent,
                        name: draft.name.to_string(),
                        kind: Kind::Request(editor.snapshot(cx).into()),
                    });
                    next.remember(id);
                    saved.push((id, editor.revision));
                }
            }
            if next.get(id).is_some() && close != Some(Close::Tab(id)) {
                next.tabs.push(id);
            }
        }
        next.active = active
            .filter(|id| next.tabs.contains(id))
            .or_else(|| next.tabs.last().copied());
        if let Some(id) = active.filter(|id| next.get(*id).is_some()) {
            next.remember(id);
        }
        let unchanged = next.recent == self.saved_recent && next == self.library;
        if !save && (unchanged || self.error.is_some()) {
            self.finish_close(close, window, cx);
            return;
        }
        self.write(next, window, cx, move |shell, result, window, cx| {
            if let Err(error) = result {
                shell.error = Some(error);
                return;
            }
            for (id, rev) in saved {
                if let Some(draft) = shell.drafts.iter_mut().find(|d| d.id == id) {
                    draft.saved = Some(rev);
                }
            }
            // A save acknowledges the snapshot, never edits made during I/O.
            if revisions.iter().all(|&(id, rev)| {
                shell
                    .drafts
                    .iter()
                    .any(|d| d.id == id && d.editor.read(cx).revision == rev)
            }) {
                shell.finish_close(close, window, cx);
            }
        });
    }

    fn finish_close(&mut self, close: Option<Close>, window: &mut Window, cx: &mut Context<Self>) {
        match close {
            Some(Close::Window) => window.remove_window(),
            Some(Close::Tab(id)) => {
                let Some(index) = self.drafts.iter().position(|draft| draft.id == id) else {
                    return;
                };
                self.drafts.remove(index);
                if self
                    .last_run
                    .as_ref()
                    .is_some_and(|run| run.request_id == id)
                {
                    self.last_run = None;
                }
                if self.drafts.is_empty() {
                    self.active = 0;
                    self.welcome.focus(window, cx);
                } else {
                    let active = self.active - usize::from(index < self.active);
                    self.select(active.min(self.drafts.len() - 1), window, cx);
                }
                cx.notify();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_component::Root;

    #[gpui::test]
    fn vim_preference_and_write_command_keep_save_and_send_separate(cx: &mut TestAppContext) {
        use gpui::Focusable;
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        let (mut db, mut library) = Store::open(&path).unwrap();
        let entry = Entry::new(
            "Orders",
            None,
            Kind::Request(Request::new(Method::Post, "http://localhost".into()).into()),
        );
        library.active = Some(entry.id);
        library.tabs.push(entry.id);
        library.upsert(entry);
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        library.preferences.send_key = Some(format!("{primary}-8"));
        library.preferences.review_key = Some(format!("{primary}-9"));
        db.save(&library).unwrap();
        let mut page = None;
        let (_, cx) = cx.add_window_view(|w, cx| {
            let shell = cx.new(|cx| {
                let mut shell = Shell::empty(false, cx);
                shell.loaded(Store::open(&path), w, cx);
                shell
            });
            page = Some(shell.clone());
            Root::new(shell, w, cx)
        });
        let page = page.unwrap();
        let saved = || Store::open(&path).unwrap().1;
        let body = cx.update(|w, cx| {
            w.activate_window();
            page.read(cx).drafts[0].editor.read(cx).payloads[0]
                .body
                .clone()
        });
        cx.simulate_keystrokes("alt-1");
        cx.simulate_input("123");
        cx.simulate_keystrokes(&format!("{primary}-k"));
        cx.simulate_input("enable vim");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(saved().preferences.vim);
        assert!(
            saved().entries[0].request().unwrap().cases[0]
                .body
                .is_empty()
        );
        cx.update(|w, cx| {
            assert!(body.focus_handle(cx).is_focused(w));
            assert_eq!(body.read(cx).value().as_ref(), "123");
        });
        cx.simulate_keystrokes("0 d f6 shift-f6 l");
        cx.update(|w, cx| {
            assert!(body.focus_handle(cx).is_focused(w));
            assert_eq!(body.read(cx).value().as_ref(), "123");
            assert_eq!(body.read(cx).cursor(), 1);
        });
        cx.simulate_keystrokes(&format!(": {primary}-8 {primary}-9 w enter"));
        cx.run_until_parked();
        assert_eq!(saved().entries[0].request().unwrap().cases[0].body, "123");
        cx.update(|w, cx| {
            assert!(!w.has_active_dialog(cx));
            assert!(page.read(cx).client.get().is_none());
        });
        cx.simulate_keystrokes(&format!("d {primary}-/"));
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        cx.simulate_keystrokes("escape escape l");
        cx.update(|_, cx| assert_eq!(body.read(cx).value().as_ref(), "123"));
        for overlay in ["k", "p"] {
            cx.simulate_keystrokes(&format!("/ x {primary}-{overlay}"));
            cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
            cx.simulate_keystrokes("d d escape");
            cx.update(|w, cx| {
                assert!(body.focus_handle(cx).is_focused(w));
                assert_eq!(body.read(cx).value().as_ref(), "123");
            });
        }
        let toggle = |cx: &mut gpui::VisualTestContext| {
            cx.simulate_keystrokes(&format!("{primary}-, tab tab tab space"));
            cx.simulate_event(gpui::KeyUpEvent {
                keystroke: gpui::Keystroke::parse("space").unwrap(),
            });
            assert!(saved().preferences.vim);
        };
        toggle(cx);
        cx.simulate_keystrokes("escape tab enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        cx.update(|w, cx| {
            assert!(body.focus_handle(cx).is_focused(w));
            assert!(page.read(cx).library.preferences.vim);
        });
        toggle(cx);
        cx.simulate_keystrokes(&format!("{primary}-s"));
        cx.run_until_parked();
        assert!(!saved().preferences.vim);
        cx.simulate_input("dd");
        cx.update(|w, cx| {
            assert!(body.focus_handle(cx).is_focused(w));
            assert_eq!(body.read(cx).value().as_ref(), "12dd3");
            assert!(page.read(cx).client.get().is_none());
        });
    }

    #[gpui::test]
    fn settings_rebind_and_restore_without_dispatch(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        let (mut db, mut library) = Store::open(&path).unwrap();
        let entry = Entry::new(
            "Orders",
            None,
            Kind::Request(Request::new(Method::Get, "http://localhost".into()).into()),
        );
        library.active = Some(entry.id);
        library.tabs.push(entry.id);
        library.upsert(entry);
        db.save(&library).unwrap();
        let mut page = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let shell = cx.new(|cx| {
                let mut s = Shell::empty(false, cx);
                s.loaded(Store::open(&path), window, cx);
                s
            });
            page = Some(shell.clone());
            Root::new(shell, window, cx)
        });
        let shell = page.unwrap();
        let key = |key: &str| {
            format!(
                "{}-{key}",
                if cfg!(target_os = "macos") {
                    "cmd"
                } else {
                    "ctrl"
                }
            )
        };
        cx.update(|_, cx| {
            assert!(
                keys::shortcuts(cx)
                    .iter()
                    .any(|(label, _)| label == "Settings")
            );
            for conflict in ["s", "n", "c", "q", "shift-enter"] {
                let prefs = packet_core::Preferences {
                    send_key: Some(key(conflict)),
                    ..Default::default()
                };
                assert!(keys::validate(&prefs, cx).is_err());
            }
            assert_eq!(shell.read(cx).drafts.len(), 1);
        });
        cx.simulate_keystrokes(&key(","));
        cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
        cx.simulate_keystrokes("right tab right tab tab tab enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        cx.simulate_keystrokes(&key("n"));
        cx.simulate_keystrokes(&key("8"));
        // Simulate a different process winning the write. Retry without
        // re-entering the settings once the connection has been refreshed.
        db.save(&library).unwrap();
        cx.simulate_keystrokes(&key("s"));
        cx.run_until_parked();
        cx.update(|w, cx| {
            assert!(w.has_active_dialog(cx));
            assert_eq!(shell.read(cx).library.preferences, library.preferences);
            shell.update(cx, |s, _| s.store = Some(Store::open(&path).unwrap().0));
        });
        cx.simulate_keystrokes(&key("s"));
        cx.run_until_parked();
        let saved = Store::open(&path).unwrap().1;
        assert_eq!(saved.preferences.send_key, Some(key("8")));
        assert!(!saved.preferences.restore_tabs);
        assert_eq!(saved.preferences.font_size, 15);
        cx.update(|window, cx| {
            assert!(!window.has_active_dialog(cx));
            assert_eq!(
                keys::hint(&crate::workspace::SendRequest, cx),
                keys::display(&key("8"), cx)
            );
        });
        cx.simulate_keystrokes(keys::SEND);
        cx.simulate_keystrokes(&key("/"));
        cx.simulate_input("send");
        cx.simulate_keystrokes("escape escape");
        cx.run_until_parked();
        cx.update(|w, cx| {
            assert!(!w.has_active_dialog(cx));
            assert!(shell.read(cx).client.get().is_none());
            cx.new(|cx| {
                let mut s = Shell::empty(false, cx);
                s.loaded(Store::open(&path), w, cx);
                assert!(s.drafts.is_empty() && s.client.get().is_none());
                assert_eq!(s.library.entries.len(), 1);
                s
            });
        });
    }

    #[gpui::test]
    fn environment_selection_is_explicit(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
        });
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("workspace");
        let mut page = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let shell = cx.new(|cx| {
                let mut shell = Shell::empty(false, cx);
                shell.loaded(Store::open(&path), window, cx);
                shell
            });
            page = Some(shell.clone());
            Root::new(shell, window, cx)
        });
        let shell = page.unwrap();
        let manage = if cfg!(target_os = "macos") {
            "cmd-shift-e"
        } else {
            "ctrl-shift-e"
        };
        let save = if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        };
        cx.simulate_keystrokes(manage);
        cx.simulate_input("Development");
        cx.simulate_keystrokes("alt-a alt-v");
        cx.simulate_input("host");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("http://localhost");
        cx.simulate_keystrokes("alt-n");
        cx.simulate_input("Staging");
        cx.simulate_keystrokes(save);
        cx.run_until_parked();
        let saved = Store::open(&path).unwrap().1;
        assert_eq!(saved.environments.len(), 2);
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-e enter"
        } else {
            "ctrl-e enter"
        });
        cx.simulate_keystrokes("down down down enter");
        cx.run_until_parked();
        assert_eq!(
            Store::open(&path).unwrap().1.environment().unwrap().name,
            "Staging"
        );
        assert_eq!(saved.environment().unwrap().name, "Development");
        assert_eq!(saved.environment().unwrap().variables[0].name, "host");
        assert_eq!(
            saved.environment().unwrap().variables[0].value,
            packet_core::Value::Text("http://localhost".into())
        );
        cx.update(|_, cx| assert!(shell.read(cx).client.get().is_none()));
    }

    #[gpui::test]
    fn create_nested_requests_and_rename_without_sending(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("workspace");
        let mut page = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let shell = cx.new(|cx| {
                let mut shell = Shell::empty(false, cx);
                shell.loaded(Store::open(&path), window, cx);
                shell
            });
            page = Some(shell.clone());
            Root::new(shell, window, cx)
        });
        let shell = page.unwrap();
        let key = |key: &str| {
            format!(
                "{}-{key}",
                if cfg!(target_os = "macos") {
                    "cmd"
                } else {
                    "ctrl"
                }
            )
        };
        for (shortcut, name) in [
            ("shift-n", "Store"),
            ("alt-n", "Orders"),
            ("alt-n", "Today"),
            ("n", "Preview"),
        ] {
            cx.simulate_keystrokes(&key(shortcut));
            cx.simulate_input(name);
            cx.simulate_keystrokes(&key("enter"));
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(shell.read(cx).library.entries.last().unwrap().name, name)
            });
        }
        let library = Store::open(&path).unwrap().1;
        for pair in library.entries.windows(2) {
            assert_eq!(pair[1].parent, Some(pair[0].id));
        }
        cx.simulate_keystrokes(&key("b"));
        cx.simulate_keystrokes(&key("b"));
        cx.simulate_keystrokes("f2");
        cx.simulate_input("Quote");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let page = shell.read(cx);
            assert_eq!(page.drafts[0].name.as_ref(), "Quote");
            assert_eq!(page.library.entries[3].name, "Quote");
            assert_eq!(page.library.entries[3].id, library.entries[3].id);
            assert!(page.client.get().is_none());
        });
        cx.simulate_keystrokes("left left");
        cx.update(|_, cx| assert_eq!(shell.read(cx).rows().len(), 3));
        cx.simulate_keystrokes("right down enter");
        cx.update(|_, cx| assert_eq!(shell.read(cx).drafts.len(), 1));
        cx.simulate_keystrokes(&key("e"));
        cx.simulate_keystrokes(&key("l"));
        cx.simulate_input("http://localhost");
        cx.update(|_, cx| {
            assert_eq!(
                shell.read(cx).drafts[0].editor.read(cx).address(cx),
                "http://localhost"
            )
        });
    }

    #[gpui::test]
    fn save_close_discard_and_restore_without_dispatch(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("workspace");
        let mut page = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let shell = cx.new(|cx| {
                let mut shell = Shell::empty(false, cx);
                shell.loaded(Store::open(&path), window, cx);
                shell
            });
            page = Some(shell.clone());
            Root::new(shell, window, cx)
        });
        let shell = page.unwrap();
        let key = |key: &str| {
            format!(
                "{}-{key}",
                if cfg!(target_os = "macos") {
                    "cmd"
                } else {
                    "ctrl"
                }
            )
        };
        cx.simulate_keystrokes(&key("n"));
        cx.simulate_input("Orders");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("http://127.0.0.1:1/");
        cx.simulate_keystrokes("alt-1");
        cx.simulate_input("123");
        cx.simulate_keystrokes(&key("d"));
        cx.simulate_input("4");
        cx.simulate_keystrokes(&key("s"));
        cx.run_until_parked();
        let saved = Store::open(&path).unwrap().1;
        let request = saved.entries[0].request().unwrap();
        assert_eq!(request.cases.len(), 2);
        assert_eq!(request.selected, request.cases[1].id);
        assert_eq!(request.url, "http://127.0.0.1:1/");
        cx.simulate_input("5");
        cx.simulate_keystrokes(&key("w"));
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(shell.read(cx).drafts[0].dirty(cx)));
        cx.simulate_keystrokes(&key("w"));
        cx.simulate_prompt_answer("Discard");
        cx.run_until_parked();
        assert!(Store::open(&path).unwrap().1.tabs.is_empty());
        cx.simulate_keystrokes(&key("shift-t"));
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                assert_eq!(&shell.drafts[0].editor.read(cx).snapshot(cx), request);
                let mut restored = Shell::empty(false, cx);
                restored.loaded(Ok((shell.store.take().unwrap(), saved.clone())), window, cx);
                assert_eq!(&restored.drafts[0].editor.read(cx).snapshot(cx), request);
                assert!(restored.client.get().is_none() && shell.client.get().is_none());
            });
        });
    }
}
