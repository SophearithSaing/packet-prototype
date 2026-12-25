use super::*;
use crate::workspace::DuplicatePayload;
use gpui::{Action, Focusable, Keystroke, Subscription};
use gpui_component::input::InputEvent;

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Review,
    New,
    Duplicate,
    Switch,
    Search,
    Environments,
    Cookies,
    History,
    Settings,
    Shortcuts,
    Vim,
    Collection,
    Import,
    Export,
    Folder,
    Explorer,
    Back,
    LastRun,
    Save,
    Open(Id),
    Reveal(Id),
    Inspect(Id),
    Activate(Option<Id>),
}

struct Suggestion {
    choice: Choice,
    name: String,
    detail: String,
    hint: String,
    group: &'static str,
    disabled: Option<&'static str>,
    method: Option<Method>,
}

struct Palette {
    shell: WeakEntity<Shell>,
    origin: Option<FocusHandle>,
    query: Entity<InputState>,
    scope: FocusHandle,
    items: Vec<Suggestion>,
    selected: usize,
    scroll: ScrollHandle,
    switch: bool,
    _keys: Subscription,
}

impl Shell {
    pub(super) fn search_button(&self, window: &Window, cx: &Context<Self>) -> Div {
        let wide = window.viewport_size().width >= px(1110.);
        let left = if self.run.is_some() || self.history.is_some() {
            px(132.)
        } else {
            px(184.)
        };
        div()
            .flex()
            .when(wide, |d| {
                d.w(window.viewport_size().width * 0.5 - left + px(178.))
                    .min_w_0()
                    .justify_end()
            })
            .child(
                button("palette")
                    .aria_label("Search or run a command")
                    .h(px(34.))
                    .text_color(rgb(MUTED))
                    .child(icon('\u{e8b6}'))
                    .when(wide, |b| {
                        b.w(px(356.))
                            .max_w_full()
                            .bg(rgb(CANVAS))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .justify_start()
                            .child(div().flex_1().truncate().child("Search or run a command"))
                            .child(keycap(keys::hint(&ShowPalette, cx)))
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.palette(w, cx))),
            )
    }

    pub(super) fn palette(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Ready || self.demo || self.prompting || window.has_active_dialog(cx)
        {
            return;
        }
        let shell = cx.weak_entity();
        let query = cx
            .new(|cx| InputState::new(window, cx).placeholder("Search requests or run a command"));
        let palette = cx.new(|cx: &mut Context<Palette>| {
            cx.subscribe(&query, |view, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    view.selected = 0;
                    view.scroll.scroll_to_item(0);
                    cx.notify();
                }
            })
            .detach();
            let weak = cx.weak_entity();
            let keys = cx.intercept_keystrokes(move |event, w, cx| {
                if let Some(p) = weak.upgrade()
                    && p.read(cx).scope.contains_focused(w, cx)
                {
                    p.update(cx, |p, cx| p.key(&event.keystroke, w, cx));
                }
            });
            Palette {
                shell,
                origin: self.overlay_origin(window, cx),
                query: query.clone(),
                scope: cx.focus_handle(),
                items: self.suggestions(cx),
                selected: 0,
                scroll: ScrollHandle::new(),
                switch: false,
                _keys: keys,
            }
        });
        window.open_dialog(cx, move |dialog, w, _| {
            dialog
                .centered()
                .keyboard(false)
                .close_button(false)
                .w(px(656.).min(w.viewport_size().width - px(32.)))
                .child(palette.clone())
        });
        query.update(cx, |q, cx| q.focus(window, cx));
    }

    // Index only local display names and their parent labels. Never resolve a
    // URL, load a credential or read a payload body while building suggestions.
    fn suggestions(&self, cx: &App) -> Vec<Suggestion> {
        use Choice::*;
        let draft = self.drafts.get(self.active);
        let results = self.run.is_some();
        let history = self.history.is_some();
        let editor = if results {
            Some("Return to the editor first")
        } else if history {
            Some("Leave history first")
        } else {
            None
        };
        let request = editor.or(draft.is_none().then_some("Open a request first"));
        let mut rows = vec![];
        let mut add = |choice, name: &str, action: &dyn Action, disabled: Option<&'static str>| {
            rows.push(Suggestion {
                choice,
                name: name.into(),
                hint: keys::hint(action, cx),
                group: "Suggested actions",
                disabled,
                method: None,
                detail: if choice == Duplicate && disabled.is_none() {
                    draft.unwrap().editor.read(cx).payload_name().into()
                } else {
                    String::new()
                },
            });
        };
        if results {
            add(Back, "Back to editor", &results::BackToRequest, None);
        }
        add(
            Review,
            "Send to multiple environments…",
            &ReviewTargets,
            if results { None } else { request },
        );
        add(
            New,
            "New request…",
            &NewRequest,
            results.then_some("Return to the editor first"),
        );
        add(Duplicate, "Duplicate payload", &DuplicatePayload, request);
        add(Switch, "Switch environment…", &FocusEnvironment, editor);
        add(Search, "Search requests…", &SearchRequests, editor);
        add(
            Environments,
            "Manage environments…",
            &ManageEnvironments,
            results.then_some("Return to the editor first"),
        );
        add(Cookies, "Manage cookies…", &ManageCookies, None);
        add(
            History,
            if history {
                "Back to editor"
            } else {
                "Request history"
            },
            &ShowHistory,
            results.then_some("Return to the editor first"),
        );
        add(Settings, "Settings", &ShowSettings, None);
        add(Shortcuts, "All shortcuts", &ShowShortcuts, None);
        add(Collection, "New collection…", &NewCollection, editor);
        add(Import, "Import collection…", &ImportCollection, editor);
        add(
            Export,
            "Export collection…",
            &ExportCollection,
            editor.or((!self
                .library
                .entries
                .iter()
                .any(|e| e.kind == Kind::Collection))
            .then_some("Create a collection first")),
        );
        add(
            Folder,
            "New folder…",
            &NewFolder,
            editor.or((!self
                .library
                .entries
                .iter()
                .any(|e| e.kind == Kind::Collection))
            .then_some("Create a collection first")),
        );
        add(Explorer, "Toggle collections", &ToggleExplorer, editor);
        add(Save, "Save request", &SaveRequest, request);
        rows.push(Suggestion {
            choice: Vim,
            name: if self.library.preferences.vim {
                "Disable Vim mode"
            } else {
                "Enable Vim mode"
            }
            .into(),
            detail: String::new(),
            hint: String::new(),
            group: "More actions",
            disabled: None,
            method: None,
        });
        if !results
            && !history
            && self
                .last_run
                .as_ref()
                .is_some_and(|run| draft.is_some_and(|d| d.id == run.request_id))
        {
            rows.push(Suggestion {
                choice: LastRun,
                name: "Last run".into(),
                detail: String::new(),
                hint: String::new(),
                group: "Suggested actions",
                disabled: None,
                method: None,
            });
        }
        rows.sort_by_key(|item| item.disabled.is_some());
        let disabled = results.then_some("Return to the editor first");
        let mut indexed = std::collections::HashSet::new();
        for id in self
            .library
            .recent
            .iter()
            .copied()
            .chain(self.library.entries.iter().map(|e| e.id))
        {
            if !indexed.insert(id) {
                continue;
            }
            let Some(entry) = self.library.get(id) else {
                continue;
            };
            let mut names = vec![];
            let mut node = entry;
            while let Some(parent) = node.parent.and_then(|id| self.library.get(id)) {
                names.push(parent.name.as_str());
                node = parent;
            }
            names.reverse();
            let method = entry.request().map(|r| r.method);
            rows.push(Suggestion {
                choice: if method.is_some() {
                    Open(id)
                } else {
                    Reveal(id)
                },
                name: entry.name.clone(),
                detail: names.join(" / "),
                hint: String::new(),
                disabled,
                method,
                group: if self.library.recent.contains(&id) {
                    "Recent requests"
                } else if method.is_some() {
                    "Requests"
                } else {
                    "Collections"
                },
            });
        }
        for d in &self.drafts {
            if indexed.insert(d.id) {
                rows.push(Suggestion {
                    choice: Open(d.id),
                    name: d.name.to_string(),
                    detail: "Local draft".into(),
                    group: "Requests",
                    hint: String::new(),
                    disabled,
                    method: Some(d.editor.read(cx).method),
                });
            }
        }
        rows.push(Suggestion {
            choice: Activate(None),
            name: "No environment".into(),
            detail: String::new(),
            hint: String::new(),
            disabled: editor,
            group: "Switch environment",
            method: None,
        });
        for env in &self.library.environments {
            for choice in [Inspect(env.id), Activate(Some(env.id))] {
                let switch = matches!(choice, Activate(_));
                rows.push(Suggestion {
                    choice,
                    name: env.name.clone(),
                    detail: if env.production {
                        "Production".into()
                    } else {
                        String::new()
                    },
                    hint: if self.library.active_environment == Some(env.id) {
                        "Active".into()
                    } else {
                        String::new()
                    },
                    group: if switch {
                        "Switch environment"
                    } else {
                        "Environments"
                    },
                    disabled: if switch { editor } else { disabled },
                    method: None,
                });
            }
        }
        // Keep the most useful actions and recently opened requests above
        // the fold. All other commands remain available through search.
        if !results && !history {
            for row in &mut rows {
                if row.group == "Suggested actions"
                    && (!matches!(
                        row.choice,
                        Review | New | Duplicate | Switch | Search | Environments | Cookies
                    ) || row.disabled.is_some())
                {
                    row.group = "More actions";
                }
            }
        }
        rows.sort_by_key(|item| match item.group {
            "Suggested actions" => 0,
            "Recent requests" => 1,
            "More actions" => 2,
            "Requests" => 3,
            "Collections" => 4,
            _ => 5,
        });
        rows
    }

    fn choose(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        use Choice::*;
        if matches!(choice, New | Open(_) | Reveal(_)) && self.history.is_some() {
            self.back_from_history(w, cx);
        }
        match choice {
            Review => self.review(w, cx),
            New => self.new_request(w, cx),
            Duplicate => {
                if let Some(d) = self.drafts.get(self.active) {
                    d.editor.update(cx, |v, cx| v.duplicate_named(w, cx));
                }
            }
            Environments => self.environments(None, w, cx),
            Cookies => self.cookies(w, cx),
            History => self.show_history(w, cx),
            Settings | Shortcuts => self.settings(choice == Shortcuts, w, cx),
            Vim => {
                let mut next = self.library.clone();
                next.preferences.vim = !next.preferences.vim;
                self.write(next, w, cx, |s, result, _, _| {
                    if result.is_err() {
                        s.error = Some("Could not save Vim mode. Try again.");
                    }
                });
            }
            Collection => self.form(Item::Collection, None, w, cx),
            Import => self.import_collection(w, cx),
            Export => self.export_collection(w, cx),
            Folder => self.form(Item::Folder, None, w, cx),
            Explorer => self.toggle_explorer(w, cx),
            Back => self.leave_results(false, w, cx),
            LastRun => self.restore_run(w, cx),
            Save => self.save_active(w, cx),
            Open(id) => {
                if let Some(i) = self.drafts.iter().position(|d| d.id == id) {
                    self.select(i, w, cx);
                } else {
                    self.reopen(id, w, cx);
                }
            }
            Reveal(id) => self.reveal(id, w, cx),
            Inspect(id) => self.environments(Some(id), w, cx),
            Activate(id) => self.choose_environment(id, w, cx),
            Switch | Search => unreachable!("handled inside the palette"),
        }
    }
}

impl Palette {
    fn can_search(&self) -> bool {
        !self.switch
            && self
                .items
                .iter()
                .any(|i| i.choice == Choice::Search && i.disabled.is_none())
    }

    fn search(&self, w: &mut Window, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value();
        self.close(w, cx);
        let _ = self
            .shell
            .update(cx, |s, cx| s.search_requests(&query, w, cx));
    }

    fn matches(&self, cx: &App) -> Vec<&Suggestion> {
        let query = self.query.read(cx).value().to_lowercase();
        let words = query.split_whitespace().collect::<Vec<_>>();
        self.items
            .iter()
            .filter(|item| {
                if self.switch != matches!(item.choice, Choice::Activate(_)) {
                    return false;
                }
                if words.is_empty() {
                    return true;
                }
                let path = format!("{} / {}", item.detail, item.name)
                    .to_lowercase()
                    .replace(" / ", "/");
                words.iter().all(|word| path.contains(word))
            })
            .collect()
    }
    fn clear(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |field, cx| {
            field.set_value("", w, cx);
            field.focus(w, cx);
        });
        self.selected = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }
    fn close(&self, w: &mut Window, cx: &mut App) {
        w.close_dialog(cx);
        if let Some(origin) = &self.origin {
            origin.focus(w, cx);
        }
    }
    fn invoke(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        if choice == Choice::Switch {
            self.switch = true;
            self.clear(w, cx);
            return;
        }
        self.close(w, cx);
        if choice == Choice::Search {
            // This row matched the command's own name. The footer and
            // Primary+P instead carry the user's request query across.
            let _ = self.shell.update(cx, |s, cx| s.search_requests("", w, cx));
            return;
        }
        let _ = self.shell.update(cx, |s, cx| s.choose(choice, w, cx));
    }
    fn key(&mut self, key: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        match key.key.as_str() {
            "up" | "down" => {
                let count = self.matches(cx).len();
                self.selected = self
                    .selected
                    .saturating_add_signed(if key.key == "up" { -1 } else { 1 })
                    .min(count.saturating_sub(1));
                self.scroll.scroll_to_item(self.selected);
                cx.notify();
            }
            "escape" => {
                if self.switch {
                    self.switch = false;
                    self.clear(w, cx);
                } else {
                    self.close(w, cx);
                }
            }
            "/" if key.modifiers.secondary(cx) => self.invoke(Choice::Shortcuts, w, cx),
            "p" if key.modifiers.secondary(cx) && !key.modifiers.shift && self.can_search() => {
                self.search(w, cx);
            }
            "enter" if self.query.focus_handle(cx).is_focused(w) => {
                if let Some(item) = self.matches(cx).get(self.selected) {
                    if item.disabled.is_none() {
                        self.invoke(item.choice, w, cx);
                    }
                } else {
                    self.clear(w, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

pub(super) fn keycap(key: impl Into<SharedString>) -> Div {
    div()
        .border_1()
        .border_color(rgb(BORDER))
        .rounded(px(4.))
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .px(px(6.))
        .bg(rgb(PAPER))
        .child(key.into())
}

#[cfg(test)]
#[gpui::test]
fn palette_search_navigation_and_review_are_local(cx: &mut gpui::TestAppContext) {
    use gpui_component::Root;
    use packet_core::{Environment, Value, Variable};
    cx.update(|cx| {
        gpui_component::init(cx);
        bind_keys(cx);
        crate::workspace::bind_keys(cx);
    });
    let mut page = None;
    let (_, cx) = cx.add_window_view(|w, cx| {
        let shell = cx.new(|cx| {
            let mut s = Shell::empty(false, cx);
            let folder = Entry::new("Products", None, Kind::Collection);
            let mut request =
                Request::new(Method::Post, "http://localhost/?q=private-query".into());
            request.cases[0].body = "private-body".into();
            let entry = Entry::new("Order", Some(folder.id), Kind::Request(request.into()));
            let mut env = Environment::new("Testing");
            env.variables.push(Variable {
                name: "host".into(),
                value: Value::Text("private-host".into()),
            });
            s.library.environments.push(env);
            s.library.upsert(folder);
            s.library.upsert(entry);
            s.welcome.focus(w, cx);
            s
        });
        page = Some(shell.clone());
        Root::new(shell, w, cx)
    });
    let page = page.unwrap();
    let key = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    cx.simulate_keystrokes(key);
    cx.simulate_input("multiple");
    cx.simulate_keystrokes("enter");
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    cx.simulate_keystrokes("escape");
    cx.update(|w, cx| assert!(page.read(cx).welcome.is_focused(w)));
    cx.simulate_keystrokes(key);
    cx.simulate_input("products/order");
    cx.simulate_keystrokes("enter");
    cx.update(|w, cx| {
        assert!(!w.has_active_dialog(cx));
        let s = page.read(cx);
        assert_eq!(s.drafts.len(), 1);
        assert!(
            s.suggestions(cx)
                .iter()
                .all(|r| !r.name.contains("private") && !r.detail.contains("private"))
        );
    });
    cx.simulate_keystrokes("alt-1");
    cx.simulate_keystrokes(key);
    cx.simulate_input("duplicate");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Trial");
    cx.simulate_keystrokes("enter");
    cx.update(|_, cx| {
        let request = page.read(cx).drafts[0].editor.read(cx).snapshot(cx);
        assert_eq!(request.cases.len(), 2);
        assert_eq!(request.cases[1].name, "Trial");
        assert_eq!(request.cases[1].body, "private-body");
    });
    cx.simulate_keystrokes(key);
    cx.simulate_input("private-host");
    cx.simulate_keystrokes("enter down up enter");
    cx.run_until_parked();
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(key);
    cx.simulate_input("history");
    cx.simulate_keystrokes("enter");
    cx.update(|_, cx| assert!(page.read(cx).history.is_some()));
    cx.simulate_keystrokes(key);
    cx.simulate_input("back");
    cx.simulate_keystrokes("enter");
    cx.update(|w, cx| {
        assert!(!w.has_active_dialog(cx));
        let s = page.read(cx);
        assert!(s.history.is_none());
        assert!(
            s.client.get().is_none() && s.run.is_none() && s.library.active_environment.is_none()
        );
    });
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.matches(cx);
        div()
            .flex()
            .flex_col()
            .track_focus(&self.scope)
            .font_family(INTER)
            .text_size(px(14.))
            .text_color(rgb(INK))
            .child(
                bar(46.)
                    .px(px(6.))
                    .child(icon('\u{e8b6}'))
                    .child(
                        div().flex_1().child(
                            Input::new(&self.query)
                                .appearance(false)
                                .bordered(false)
                                .aria_label("Search commands"),
                        ),
                    )
                    .child(keycap("Esc")),
            )
            .child(
                div()
                    .id("suggestions")
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .h(px(452.).min(window.viewport_size().height - px(218.)))
                    .when(rows.is_empty(), |s| {
                        s.child(
                            div()
                                .p(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(16.))
                                .child("No matches")
                                .child(
                                    button("clear")
                                        .text_color(rgb(ACTIVE))
                                        .child("Clear search")
                                        .on_click(cx.listener(|s, _, w, cx| s.clear(w, cx))),
                                ),
                        )
                    })
                    .children(rows.iter().enumerate().map(|(i, item)| {
                        let choice = item.choice;
                        let selected = self.selected == i;
                        let symbol = match choice {
                            Choice::Review => '\u{e53b}',
                            Choice::Search => '\u{e8b6}',
                            Choice::New => '\u{e145}',
                            Choice::Duplicate => '\u{e14d}',
                            Choice::Cookies => '\u{eaac}',
                            Choice::Settings => '\u{e8b8}',
                            Choice::Shortcuts => '\u{e312}',
                            Choice::History => '\u{e889}',
                            Choice::Reveal(_) | Choice::Folder | Choice::Collection => '\u{e2c8}',
                            _ => '\u{e5cc}',
                        };
                        div()
                            .when(i == 0 || rows[i - 1].group != item.group, |s| {
                                s.child(
                                    div()
                                        .text_color(rgb(MUTED))
                                        .text_size(px(12.))
                                        .px(px(12.))
                                        .pt(px(15.))
                                        .pb(px(6.))
                                        .child(item.group),
                                )
                            })
                            .child(
                                div()
                                    .id(("suggestion", i))
                                    .flex()
                                    .items_center()
                                    .px(px(12.))
                                    .gap(px(12.))
                                    .h(px(40.))
                                    .rounded(px(6.))
                                    .when(selected, |r| {
                                        r.bg(rgb(SELECTED))
                                            .text_color(rgb(ACTIVE))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(item.disabled.is_some(), |r| r.text_color(rgb(MUTED)))
                                    .when(item.disabled.is_none(), |r| {
                                        r.cursor_pointer().hover(|s| s.bg(rgb(SELECTED))).on_click(
                                            cx.listener(move |s, _, w, cx| s.invoke(choice, w, cx)),
                                        )
                                    })
                                    .child(if let Some(method) = item.method {
                                        div()
                                            .font_family(MONO)
                                            .text_size(px(12.))
                                            .text_color(rgb(method_color(method)))
                                            .child(method.label())
                                    } else {
                                        div().child(icon(symbol))
                                    })
                                    .child(div().min_w_0().truncate().child(item.name.clone()))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(rgb(MUTED))
                                            .text_size(px(13.))
                                            .child(
                                                item.disabled.unwrap_or(&item.detail).to_owned(),
                                            ),
                                    )
                                    .when(!item.hint.is_empty(), |r| {
                                        r.child(keycap(item.hint.clone()))
                                    }),
                            )
                    })),
            )
            .child(
                bar(42.)
                    .px(px(6.))
                    .border_b_0()
                    .border_t_1()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(keycap("↑ ↓"))
                    .child("Navigate")
                    .child(keycap("Enter"))
                    .child("Select")
                    .when(
                        self.can_search() && !self.query.read(cx).value().is_empty(),
                        |bar| {
                            bar.child(
                                button("search-requests")
                                    .child(keycap(keys::hint(&SearchRequests, cx)))
                                    .child("Search requests")
                                    .on_click(cx.listener(|s, _, w, cx| s.search(w, cx))),
                            )
                        },
                    )
                    .child(
                        button("shortcuts")
                            .ml_auto()
                            .child(keycap(keys::hint(&ShowShortcuts, cx)))
                            .child("All shortcuts")
                            .on_click(
                                cx.listener(|s, _, w, cx| s.invoke(Choice::Shortcuts, w, cx)),
                            ),
                    ),
            )
    }
}
