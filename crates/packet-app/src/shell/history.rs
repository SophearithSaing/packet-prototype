use super::*;
use crate::workspace::Response;
use gpui::{ClipboardItem, Focusable, Task};
use gpui_component::{
    button::Button,
    input::{Escape, InputEvent},
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_services::{Reply, history::Record};

#[cfg(test)]
#[gpui::test]
fn inspect_and_reopen_without_dispatch(cx: &mut gpui::TestAppContext) {
    use gpui_component::Root;
    use packet_core::{Auth, Environment, Target};
    use packet_services::{Prepared, credentials::Vault, history::Capture};

    cx.update(|cx| {
        gpui_component::init(cx);
        bind_keys(cx);
        crate::workspace::bind_keys(cx);
    });
    let temp = tempfile::tempdir().unwrap();
    let (store, _) = Store::open(&temp.path().join("db")).unwrap();
    let mut request = Request::new(Method::Post, "http://localhost/orders".into());
    request.cases[0].body = "123".into();
    let env = Environment::new("Removed");
    let auth = Auth::default();
    let approved = Prepared::new(
        &request,
        Target {
            environment: Some(&env),
            credentials: &Vault,
        },
        &auth,
        Default::default(),
    )
    .unwrap()
    .authorize(true)
    .unwrap();
    Capture::new(
        "Orders".into(),
        request.clone(),
        &auth,
        Some(&env),
        &approved,
    )
    .finish(&store.history, &Err("Connection refused."))
    .unwrap();
    let mut page = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| {
            let mut shell = Shell::empty(false, cx);
            shell.journal = Some(store.history.clone());
            shell.store = Some(store);
            shell.open(
                &Entry::new("Original", None, Kind::Request(request.into())),
                window,
                cx,
            );
            shell
        });
        page = Some(shell.clone());
        Root::new(shell, window, cx)
    });
    let shell = page.unwrap();
    let key = if cfg!(target_os = "macos") {
        "cmd-shift-h"
    } else {
        "ctrl-shift-h"
    };
    cx.simulate_keystrokes(key);
    cx.run_until_parked();
    cx.simulate_keystrokes("/");
    cx.simulate_input("absent");
    cx.update(|_, cx| assert!(shell.read(cx).history.as_ref().unwrap().current().is_none()));
    cx.simulate_keystrokes("escape escape");
    cx.update(|_, cx| assert!(shell.read(cx).history.is_none()));
    cx.simulate_keystrokes(key);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.update(|_, cx| {
        let shell = shell.read(cx);
        assert_eq!(shell.drafts.len(), 2);
        let draft = &shell.drafts[1];
        assert!(draft.dirty(cx));
        assert!(
            draft
                .editor
                .read(cx)
                .history_warning
                .as_ref()
                .unwrap()
                .contains("no longer exists")
        );
        assert_eq!(draft.editor.read(cx).snapshot(cx).cases[0].body, "123");
        assert!(shell.client.get().is_none() && shell.library.active_environment.is_none());
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-s"
    } else {
        "ctrl-s"
    });
    cx.run_until_parked();
    let (_, saved) = Store::open(&temp.path().join("db")).unwrap();
    let reopened = saved.entries[0].request().unwrap();
    assert!(reopened.needs_target_check);
    assert!(
        Prepared::new(
            reopened,
            Target {
                environment: None,
                credentials: &Vault
            },
            &auth,
            Default::default()
        )
        .is_err()
    );
    cx.simulate_keystrokes(keys::SEND);
    cx.update(|w, cx| assert!(w.has_active_dialog(cx)));
    cx.simulate_keystrokes("tab enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert!(!s.drafts[1].editor.read(cx).snapshot(cx).needs_target_check);
        assert!(s.drafts[1].dirty(cx) && s.client.get().is_none());
    });
}

pub(super) struct Page {
    origin: Option<FocusHandle>,
    focus: FocusHandle,
    filter: Entity<InputState>,
    scroll: ScrollHandle,
    rows: Vec<Record>,
    selected: Option<Id>,
    criteria: [Option<String>; 3],
    panes: Vec<Response>,
    loading: Option<Task<()>>,
    error: Option<&'static str>,
}

impl Page {
    fn criteria(row: &Record) -> [String; 3] {
        [
            row.request.method.label().to_owned(),
            row.status
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_owned(),
            row.target.clone(),
        ]
    }
    fn matches(&self, cx: &App) -> Vec<&Record> {
        let query = self.filter.read(cx).value().trim().to_lowercase();
        self.rows
            .iter()
            .filter(|row| {
                (query.is_empty()
                    || [
                        &row.name,
                        &row.origin,
                        &row.redacted_url,
                        &row.request.url,
                        &row.request.cases[0].name,
                    ]
                    .into_iter()
                    .any(|s| s.to_lowercase().contains(&query)))
                    && self
                        .criteria
                        .iter()
                        .zip(Self::criteria(row))
                        .all(|(filter, value)| filter.as_ref().is_none_or(|f| *f == value))
            })
            .collect()
    }
    fn current(&self) -> Option<&Record> {
        self.rows.iter().find(|r| Some(r.id) == self.selected)
    }
    fn select(&mut self, id: Option<Id>, window: &mut Window, cx: &mut App) {
        self.selected = id;
        self.panes.clear();
        let Some(row) = self.current() else { return };
        let case = &row.request.cases[0];
        let mut headers = row
            .request
            .fields
            .headers
            .iter()
            .map(|h| {
                (
                    h.name.clone(),
                    if h.value.is_empty() {
                        "REDACTED".into()
                    } else {
                        h.value.clone()
                    },
                )
            })
            .collect::<Vec<_>>();
        if let Some(name) = row.request.fields.auth.header() {
            headers.push((name.to_owned(), "REDACTED".into()));
        }
        if !case.body.is_empty()
            && !headers
                .iter()
                .any(|(h, _)| h.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".into(), case.format.content_type().into()));
        }
        let request = Reply {
            captures: Default::default(),
            status: String::new(),
            elapsed_ms: 0,
            media_type: case.format.content_type().into(),
            headers,
            data: case.body.as_bytes().to_vec(),
        };
        let response = Reply {
            captures: Default::default(),
            status: row.status.clone(),
            elapsed_ms: row.elapsed_ms,
            media_type: row.media_type.clone(),
            headers: row.headers.clone(),
            data: row
                .response
                .as_ref()
                .unwrap_or(&row.response_omission)
                .as_bytes()
                .to_vec(),
        };
        self.panes = vec![
            Response::new(request, false, window, cx),
            Response::new(response, false, window, cx),
        ];
    }
    fn reset(&mut self, window: &mut Window, cx: &mut App) {
        let id = self.matches(cx).first().map(|r| r.id);
        self.select(id, window, cx);
        self.scroll.scroll_to_item(0);
    }
    fn move_by(&mut self, delta: isize, window: &mut Window, cx: &mut App) {
        let rows = self.matches(cx);
        if rows.is_empty() {
            return;
        }
        let index = rows
            .iter()
            .position(|r| Some(r.id) == self.selected)
            .unwrap_or(0)
            .saturating_add_signed(delta)
            .min(rows.len() - 1);
        self.scroll.scroll_to_item(index);
        self.select(Some(rows[index].id), window, cx);
    }
}

impl Shell {
    pub(super) fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.is_some() {
            self.back_from_history(window, cx);
            return;
        }
        if self.demo
            || self.run.is_some()
            || self.phase != Phase::Ready
            || window.has_active_dialog(cx)
        {
            return;
        }
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter history"));
        cx.subscribe_in(
            &filter,
            window,
            |shell, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(page) = &mut shell.history
                {
                    page.reset(window, cx);
                    cx.notify();
                }
            },
        )
        .detach();
        let origin = self.overlay_origin(window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.history = Some(Page {
            origin,
            focus,
            filter,
            scroll: ScrollHandle::new(),
            rows: vec![],
            selected: None,
            criteria: Default::default(),
            panes: vec![],
            loading: None,
            error: None,
        });
        self.load_history(None, window, cx);
        cx.notify();
    }
    pub(super) fn back_from_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.history.take() {
            page.origin
                .unwrap_or_else(|| self.welcome.clone())
                .focus(window, cx);
            cx.notify();
        }
    }
    fn load_history(
        &mut self,
        delete: Option<Option<Id>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = &mut self.history else {
            return;
        };
        let Some(db) = self.journal.clone() else {
            return;
        };
        let task = cx.background_spawn(async move {
            if let Some(id) = delete {
                db.delete(id)?;
            }
            db.list()
        });
        page.loading = Some(cx.spawn_in(window, async move |shell, cx| {
            let result = task.await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                if let Some(page) = &mut shell.history {
                    page.loading = None;
                    match result {
                        Ok(rows) => {
                            page.rows = rows;
                            page.error = None;
                            page.reset(window, cx);
                        }
                        Err(e) => page.error = Some(e),
                    }
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
    fn delete_history(&self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = &self.history else { return };
        if page.rows.is_empty() || page.loading.is_some() || (!all && page.selected.is_none()) {
            return;
        }
        let id = if all { None } else { page.selected };
        let shell = cx.weak_entity();
        confirm_run(
            if all {
                "Clear all history?"
            } else {
                "Delete this history entry?"
            },
            "Saved requests and collections will stay intact.".into(),
            "Cancel",
            if all { "Clear history" } else { "Delete" }.into(),
            window,
            cx,
            move |window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.load_history(Some(id), window, cx));
            },
        );
    }
    fn open_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.history.as_ref().and_then(Page::current) else {
            return;
        };
        let mut request = row.request.clone();
        request.selected = Id::new_v4();
        request.cases[0].id = request.selected;
        let mut index = 1;
        let name = loop {
            let name = format!("{} · History {index}", row.name);
            if !self.drafts.iter().any(|d| d.name == name)
                && !self.library.entries.iter().any(|e| e.name == name)
            {
                break name;
            }
            index += 1;
        };
        let missing = row
            .environment
            .is_some_and(|id| !self.library.environments.iter().any(|e| e.id == id));
        let warning = format!(
            "History: {} · {}. {}{}",
            row.target,
            row.origin,
            if missing {
                "Environment no longer exists. "
            } else {
                ""
            },
            row.request_omission
                .as_deref()
                .unwrap_or("Verify before sending.")
        );
        self.back_from_history(window, cx);
        self.open(
            &Entry::new(&name, None, Kind::Request(request.into())),
            window,
            cx,
        );
        self.drafts[self.active].editor.update(cx, |view, cx| {
            view.history_warning = Some(warning);
            cx.notify();
        });
    }
    fn history_filters(&self, page: &Page, cx: &Context<Self>) -> impl IntoElement + use<> {
        let options = ["Method", "Status", "Environment"].map(str::to_owned);
        let criteria = page.criteria.clone();
        let mut values = std::array::from_fn::<_, 3, _>(|_| std::collections::BTreeSet::new());
        for row in &page.rows {
            for (i, value) in Page::criteria(row).into_iter().enumerate() {
                values[i].insert(value);
            }
        }
        let shell = cx.weak_entity();
        Button::new("filters")
            .label(if criteria.iter().any(Option::is_some) {
                "Filtered"
            } else {
                "Filter"
            })
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (i, choices) in values.iter().enumerate() {
                    if i > 0 {
                        menu = menu.separator();
                    }
                    for value in std::iter::once(None).chain(choices.iter().cloned().map(Some)) {
                        let shell = shell.clone();
                        menu = menu.item(
                            PopupMenuItem::new(format!(
                                "{}: {}",
                                options[i],
                                value.as_deref().unwrap_or("All")
                            ))
                            .checked(criteria[i] == value)
                            .on_click(move |_, window, cx| {
                                let _ = shell.update(cx, |shell, cx| {
                                    if let Some(page) = &mut shell.history {
                                        page.criteria[i] = value.clone();
                                        page.reset(window, cx);
                                        page.focus.focus(window, cx);
                                        cx.notify();
                                    }
                                });
                            }),
                        );
                    }
                }
                menu
            })
    }
    fn history_list(&self, page: &Page, cx: &Context<Self>) -> Div {
        let rows = page.matches(cx);
        let list = div()
            .id("events")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&page.scroll)
            .track_focus(&page.focus)
            .tab_stop(true)
            .focus_visible(|s| s.border_1().border_color(rgb(FOCUS)))
            .on_key_down(
                cx.listener(|shell, event: &gpui::KeyDownEvent, window, cx| {
                    let Some(page) = &mut shell.history else {
                        return;
                    };
                    match event.keystroke.key.as_str() {
                        "down" => page.move_by(1, window, cx),
                        "up" => page.move_by(-1, window, cx),
                        "/" => page.filter.update(cx, |field, cx| field.focus(window, cx)),
                        "enter" => shell.open_history(window, cx),
                        "delete" => shell.delete_history(false, window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .children(rows.iter().enumerate().map(|(i, row)| {
                let id = row.id;
                let ok = row.status.starts_with('2');
                div()
                    .when(i == 0 || rows[i - 1].day != row.day, |d| {
                        d.child(
                            div()
                                .px(px(14.))
                                .py(px(10.))
                                .text_color(rgb(MUTED))
                                .child(row.day.clone()),
                        )
                    })
                    .child(
                        div()
                            .id(("event", i))
                            .p(px(12.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0xebeeed)))
                            .when(page.selected == Some(id), |s| {
                                s.bg(rgb(SELECTED)).text_color(rgb(ACTIVE))
                            })
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .font_family(MONO)
                                            .text_color(rgb(method_color(row.request.method)))
                                            .child(row.request.method.label()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(row.name.clone()),
                                    )
                                    .child(row.time.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .mt(px(8.))
                                    .gap(px(8.))
                                    .child(div().flex_1().truncate().child(format!(
                                        "{} · {}",
                                        row.target, row.request.cases[0].name
                                    )))
                                    .child(
                                        div()
                                            .text_color(rgb(if ok { SUCCESS } else { ERROR }))
                                            .child(Page::criteria(row)[1].clone()),
                                    ),
                            )
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                if let Some(page) = &mut shell.history {
                                    page.select(Some(id), window, cx);
                                    page.focus.focus(window, cx);
                                    cx.notify();
                                }
                            })),
                    )
            }));
        div()
            .w(px(300.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(CANVAS))
            .border_r_1()
            .border_color(rgb(BORDER))
            .text_size(px(13.))
            .child(
                bar(44.)
                    .child(button("collections").child("Collections").on_click(
                        cx.listener(|shell, _, window, cx| shell.back_from_history(window, cx)),
                    ))
                    .child(div().text_color(rgb(ACTIVE)).child("History")),
            )
            .child(
                bar(54.)
                    .px(px(10.))
                    .gap(px(5.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&page.filter).aria_label("Filter history"))
                            .capture_action(cx.listener(|shell, _: &Enter, window, cx| {
                                cx.stop_propagation();
                                shell.history.as_ref().unwrap().focus.focus(window, cx);
                            })),
                    )
                    .child(self.history_filters(page, cx)),
            )
            .child(list)
            .child(
                bar(44.).child(button("clear-history").child("Clear history…").on_click(
                    cx.listener(|shell, _, window, cx| shell.delete_history(true, window, cx)),
                )),
            )
    }
    fn history_detail(&self, page: &Page, window: &Window, cx: &Context<Self>) -> Div {
        let content = div().flex_1().min_w_0().flex().flex_col().overflow_hidden();
        let Some(row) = page.current() else {
            return content
                .items_center()
                .justify_center()
                .gap(px(16.))
                .child(if page.loading.is_some() {
                    "Loading history…"
                } else if page.rows.is_empty() {
                    "No history yet"
                } else {
                    "No matching requests"
                })
                .child(primary("new").child("New request").on_click(cx.listener(
                    |shell, _, window, cx| {
                        shell.back_from_history(window, cx);
                        shell.new_request(window, cx);
                    },
                )));
        };
        let info =
            bar(60.)
                .child(button("back").child("←").on_click(
                    cx.listener(|shell, _, window, cx| shell.back_from_history(window, cx)),
                ))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(row.name.clone()),
                )
                .when(window.viewport_size().width > px(900.), |d| {
                    d.child(format!("{} at {}", row.day, row.time))
                })
                .child(
                    button("delete")
                        .aria_label("Delete entry")
                        .child(icon('\u{e872}'))
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.delete_history(false, window, cx)
                        })),
                )
                .child(
                    primary("open-new").child("Open as new request").on_click(
                        cx.listener(|shell, _, window, cx| shell.open_history(window, cx)),
                    ),
                );
        let url = if row.redacted_url.is_empty() {
            row.request.url.clone()
        } else {
            row.redacted_url.clone()
        };
        let details = bar(48.)
            .bg(rgb(CANVAS))
            .child(row.request.method.label())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(MONO)
                    .truncate()
                    .child(url.clone()),
            )
            .child(
                button("copy-url")
                    .aria_label("Copy redacted URL")
                    .child(icon('\u{e14d}'))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
                    }),
            )
            .child(row.target.clone());
        let panes = div()
            .flex()
            .flex_1()
            .min_h_0()
            .when(window.viewport_size().width < px(1140.), |s| s.flex_col())
            .children(page.panes.iter().enumerate().map(|(i, pane)| {
                let control = |id: &'static str, cmd| {
                    button(id)
                        .px(px(4.))
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if let Some(pane) =
                                shell.history.as_mut().and_then(|p| p.panes.get_mut(i))
                            {
                                pane.apply(cmd, window, cx);
                                cx.notify();
                            }
                        }))
                };
                let header = bar(46.)
                    .text_size(px(12.))
                    .child(if i == 0 { "Request" } else { "Response" })
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(rgb(if i == 0 {
                                TEXT
                            } else if row.status.starts_with('2') {
                                SUCCESS
                            } else {
                                ERROR
                            }))
                            .child(if i == 0 {
                                row.request.cases[0].name.clone()
                            } else {
                                row.status.clone()
                            }),
                    )
                    .child(if i == 0 {
                        "Read only".into()
                    } else {
                        format!("{} ms · {} B", row.elapsed_ms, row.bytes)
                    });
                div()
                    .id(("history-pane", i))
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .border_r_1()
                    .border_color(rgb(BORDER))
                    .child(pane.history_content(header, i == 0, control))
            }));
        content
            .child(info)
            .child(details)
            .when_some(row.request_omission.clone(), |s, msg| {
                s.child(
                    div()
                        .px(px(16.))
                        .py(px(5.))
                        .text_color(rgb(MUTED))
                        .child(msg),
                )
            })
            .when(
                row.environment
                    .is_some_and(|id| !self.library.environments.iter().any(|e| e.id == id)),
                |s| {
                    s.child(
                        div()
                            .p(px(8.))
                            .text_color(rgb(ERROR))
                            .child("This environment no longer exists."),
                    )
                },
            )
            .child(panes)
    }
    pub(super) fn history_page(&self, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.history.as_ref().unwrap();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAPER))
            .font_family(INTER)
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .key_context("History")
            .on_action(cx.listener(|s, _: &ShowPalette, w, cx| s.palette(w, cx)))
            .on_action(cx.listener(|s, _: &ShowSettings, w, cx| s.settings(false, w, cx)))
            .on_action(cx.listener(|s, _: &ShowShortcuts, w, cx| s.settings(true, w, cx)))
            .when(
                cfg!(target_os = "linux")
                    && matches!(window.window_decorations(), Decorations::Client { .. }),
                |d| {
                    d.child(TitleBar::new().on_close_window(
                        cx.listener(|shell, _, window, cx| shell.close_window(window, cx)),
                    ))
                },
            )
            .on_action(
                cx.listener(|shell, _: &ShowHistory, window, cx| {
                    shell.back_from_history(window, cx)
                }),
            )
            .on_action(
                cx.listener(|shell, _: &Escape, window, cx| shell.escape_history(window, cx)),
            )
            .on_key_down(
                cx.listener(|shell, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        shell.escape_history(window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                bar(56.)
                    .child(signature())
                    .child(self.search_button(window, cx))
                    .child(div().flex_1())
                    .child("Request history")
                    .child(self.settings_button(cx)),
            )
            .when_some(page.error, |s, msg| {
                s.child(bar(38.).text_color(rgb(ERROR)).child(msg))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.history_list(page, cx))
                    .child(self.history_detail(page, window, cx)),
            )
            .child(
                bar(36.)
                    .bg(rgb(CANVAS))
                    .text_size(px(12.))
                    .child("Filter history  /")
                    .child("Open as new request  Enter")
                    .child(div().ml_auto())
                    .child("Back to editor  Esc"),
            )
    }
    fn escape_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = &self.history {
            if let Some(pane) = page
                .panes
                .iter()
                .find(|p| p.body.read(cx).search_session().is_active())
            {
                pane.body.update(cx, |state, cx| state.close_search(cx));
                page.focus.focus(window, cx);
                return;
            }
            if page.filter.focus_handle(cx).is_focused(window) {
                page.focus.focus(window, cx);
                return;
            }
        }
        self.back_from_history(window, cx);
    }
}
