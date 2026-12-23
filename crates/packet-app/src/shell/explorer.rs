use super::*;
use gpui_component::input::{Escape, InputEvent};
use std::collections::{HashMap, HashSet};

pub(super) struct Explorer {
    pub(super) visible: bool,
    pub(super) compact: bool,
    pub(super) selected: Option<Id>,
    collapsed: HashSet<Id>,
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
    filter: Option<(Entity<InputState>, gpui::Subscription)>,
}

impl Explorer {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            visible: false,
            compact: false,
            selected: None,
            collapsed: HashSet::new(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            filter: None,
        }
    }
}

impl Shell {
    pub(super) fn toggle_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo || self.phase != Phase::Ready {
            return;
        }
        self.explorer.visible = !self.explorer.visible;
        if self.explorer.visible {
            self.explorer.focus.focus(window, cx);
        } else if self.drafts.is_empty() {
            self.welcome.focus(window, cx);
        } else {
            self.select(self.active, window, cx);
        }
        cx.notify();
    }

    pub(super) fn reveal(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.explorer.visible = true;
        self.explorer.filter = None;
        self.explorer.selected = Some(id);
        let mut current = Some(id);
        while let Some(id) = current {
            self.explorer.collapsed.remove(&id);
            current = self.library.get(id).and_then(|e| e.parent);
        }
        if let Some(index) = self.rows(cx).iter().position(|(entry, _)| entry.id == id) {
            self.explorer.scroll.scroll_to_item(index);
        }
        self.explorer.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn rows(&self, cx: &App) -> Vec<(&Entry, usize)> {
        let query = self
            .explorer
            .filter
            .as_ref()
            .map(|(input, _)| input.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let mut children = HashMap::new();
        for entry in self.library.entries.iter().rev() {
            children
                .entry(entry.parent)
                .or_insert_with(Vec::new)
                .push(entry);
        }
        let mut stack: Vec<_> = children
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .map(|e| (e, 0))
            .collect();
        let mut rows = Vec::new();
        while let Some((entry, depth)) = stack.pop() {
            if query.is_empty() || entry.name.to_lowercase().contains(&query) {
                rows.push((entry, depth));
            }
            if (!query.is_empty() || !self.explorer.collapsed.contains(&entry.id))
                && let Some(items) = children.remove(&Some(entry.id))
            {
                stack.extend(items.into_iter().map(|e| (e, depth + 1)));
            }
        }
        rows
    }

    fn filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter requests"));
        let changes = cx.subscribe(&input, |shell, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                shell.explorer.selected = shell.rows(cx).first().map(|(e, _)| e.id);
                cx.notify();
            }
        });
        input.update(cx, |field, cx| field.focus(window, cx));
        self.explorer.filter = Some((input, changes));
        cx.notify();
    }

    fn activate(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.explorer.selected = Some(id);
        if self.library.get(id).and_then(Entry::request).is_some() {
            self.reopen(id, window, cx);
        } else {
            if !self.explorer.collapsed.remove(&id) {
                self.explorer.collapsed.insert(id);
            }
            self.explorer.focus.focus(window, cx);
            cx.notify();
        }
    }

    fn rename_item(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.library.get(id) else {
            return;
        };
        let item = match entry.kind {
            Kind::Collection => Item::Collection,
            Kind::Folder => Item::Folder,
            Kind::Request(_) => Item::Request,
        };
        self.form(item, Some(entry.clone()), window, cx);
    }

    fn remove_item(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Ready || self.prompting {
            return;
        }
        let Some(entry) = self.library.get(id) else {
            return;
        };
        let mut ids = HashSet::from([id]);
        for child in &self.library.entries {
            if child.parent.is_some_and(|p| ids.contains(&p)) {
                ids.insert(child.id);
            }
        }
        if self.drafts.iter().any(|draft| ids.contains(&draft.id)) {
            self.error = Some("Close the requests in this selection before deleting it.");
            cx.notify();
            return;
        }
        self.prompting = true;
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &format!("Delete “{}”?", entry.name),
            Some(&format!(
                "This permanently removes {} saved item(s), including all contents.",
                ids.len()
            )),
            &["Cancel", "Delete"],
            cx,
        );
        cx.spawn_in(window, async move |shell, cx| {
            let answer = answer.await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                shell.prompting = false;
                if answer != Ok(1) || shell.drafts.iter().any(|draft| ids.contains(&draft.id)) {
                    return;
                }
                let mut next = shell.library.clone();
                next.entries.retain(|e| !ids.contains(&e.id));
                next.collection_auth.retain(|id, _| !ids.contains(id));
                next.tabs.retain(|id| !ids.contains(id));
                next.recent.retain(|id| !ids.contains(id));
                next.active = next.active.filter(|id| !ids.contains(id));
                shell.write(next, window, cx, |shell, result, window, cx| {
                    shell.error = result.err();
                    shell.explorer.selected = None;
                    shell.explorer.focus.focus(window, cx);
                });
            });
        })
        .detach();
    }

    fn tree_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer.focus.is_focused(window) || self.phase != Phase::Ready {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "/" {
            self.filter(window, cx);
            cx.stop_propagation();
            return;
        }
        let rows = self.rows(cx);
        if rows.is_empty() {
            return;
        }
        let index = rows
            .iter()
            .position(|(e, _)| Some(e.id) == self.explorer.selected);
        let i = index.unwrap_or(0);
        let entry = rows[i].0;
        let id = entry.id;
        let target = match key {
            "down" => Some(index.map(|i| (i + 1).min(rows.len() - 1)).unwrap_or(0)),
            "up" => Some(i.saturating_sub(1)),
            "home" => Some(0),
            "end" => Some(rows.len() - 1),
            "left" if entry.request().is_some() || self.explorer.collapsed.contains(&id) => {
                rows.iter().position(|(e, _)| Some(e.id) == entry.parent)
            }
            "right" if !self.explorer.collapsed.contains(&id) => {
                rows.iter().position(|(e, _)| e.parent == Some(id))
            }
            "left" | "right" | "enter" | "f2" | "delete" => None,
            _ => return,
        };
        if let Some(index) = target {
            self.explorer.selected = Some(rows[index].0.id);
            self.explorer.scroll.scroll_to_item(index);
        } else {
            match key {
                "enter" => self.activate(id, window, cx),
                "f2" => self.rename_item(id, window, cx),
                "delete" => self.remove_item(id, window, cx),
                "left" => {
                    self.explorer.collapsed.insert(id);
                }
                "right" => {
                    self.explorer.collapsed.remove(&id);
                }
                _ => {}
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn sidebar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let focused = self.explorer.focus.is_focused(window);
        let filter = if let Some((field, _)) = &self.explorer.filter {
            div()
                .flex_1()
                .min_w_0()
                .capture_action(cx.listener(|shell, _: &Escape, window, cx| {
                    cx.stop_propagation();
                    shell.explorer.filter = None;
                    shell.explorer.focus.focus(window, cx);
                    cx.notify();
                }))
                .capture_action(cx.listener(|shell, _: &Enter, window, cx| {
                    cx.stop_propagation();
                    shell.explorer.focus.focus(window, cx);
                    if let Some(id) = shell.explorer.selected {
                        shell.activate(id, window, cx);
                    }
                }))
                .child(Input::new(field).aria_label("Filter requests"))
        } else {
            div().flex_1().min_w_0().child(
                button("filter")
                    .w_full()
                    .justify_start()
                    .bg(rgb(PAPER))
                    .text_color(rgb(MUTED))
                    .child(icon('\u{ef7a}'))
                    .child("Filter requests")
                    .child(div().ml_auto().child("/"))
                    .on_click(cx.listener(|shell, _, window, cx| shell.filter(window, cx))),
            )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(CANVAS))
            .overflow_hidden()
            .child(
                bar(44.)
                    .px(px(12.))
                    .gap(px(6.))
                    .child(icon('\u{e2c8}'))
                    .child("Collections")
                    .child(button("history").child("History").on_click(
                        cx.listener(|shell, _, window, cx| shell.show_history(window, cx)),
                    )),
            )
            .child(
                bar(52.).px(px(10.)).gap(px(4.)).child(filter).child(
                    button("create-item")
                        .aria_label("Create new")
                        .child(icon('\u{e145}'))
                        .on_click(
                            cx.listener(|shell, _, window, cx| shell.new_request(window, cx)),
                        ),
                ),
            )
            .child(
                div()
                    .id("tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.explorer.scroll)
                    .track_focus(&self.explorer.focus)
                    .tab_stop(true)
                    .on_key_down(cx.listener(Self::tree_key))
                    .children(
                        self.rows(cx)
                            .into_iter()
                            .enumerate()
                            .map(|(i, (entry, depth))| {
                                let id = entry.id;
                                let selected = self.explorer.selected == Some(id);
                                let mut row = button(("tree-row", i))
                                    .tab_stop(false)
                                    .w_full()
                                    .h(px(36.))
                                    .rounded_none()
                                    .justify_start()
                                    .pl(px(10. + depth.min(5) as f32 * 14.))
                                    .gap(px(5.))
                                    .when(selected, |r| r.bg(rgb(SELECTED)).text_color(rgb(ACTIVE)))
                                    .when(selected && focused, |r| {
                                        r.border_1().border_color(rgb(FOCUS))
                                    })
                                    .on_click(cx.listener(move |shell, _, window, cx| {
                                        shell.activate(id, window, cx)
                                    }));
                                if let Some(request) = entry.request() {
                                    row = row.child(
                                        div()
                                            .font_family(MONO)
                                            .text_size(px(11.))
                                            .text_color(rgb(method_color(request.method)))
                                            .child(request.method.label()),
                                    );
                                } else {
                                    let closed = self.explorer.collapsed.contains(&id);
                                    row = row
                                        .child(icon(if closed { '\u{e5cc}' } else { '\u{e5cf}' }))
                                        .child(icon(if closed { '\u{e2c7}' } else { '\u{e2c8}' }));
                                }
                                row.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(entry.name.clone()),
                                )
                                .when(selected, |row| {
                                    row.child(
                                        button(("edit", i))
                                            .px(px(2.))
                                            .aria_label("Rename")
                                            .child(icon('\u{f097}'))
                                            .on_click(cx.listener(move |shell, _, window, cx| {
                                                cx.stop_propagation();
                                                shell.rename_item(id, window, cx);
                                            })),
                                    )
                                    .child(
                                        button(("delete", i))
                                            .px(px(2.))
                                            .aria_label("Delete")
                                            .child(icon('\u{e872}'))
                                            .on_click(cx.listener(move |shell, _, window, cx| {
                                                cx.stop_propagation();
                                                shell.remove_item(id, window, cx);
                                            })),
                                    )
                                })
                            }),
                    ),
            )
            .child(
                bar(40.)
                    .border_t_1()
                    .justify_between()
                    .child("Environments")
                    .child(
                        button("manage-env")
                            .aria_label("Manage environments")
                            .child(icon('\u{e145}'))
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.environments(None, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .id("environment-rail")
                    .max_h(px(150.))
                    .overflow_y_scroll()
                    .children(
                        self.library
                            .environments
                            .iter()
                            .enumerate()
                            .map(|(i, env)| {
                                let id = env.id;
                                button(("environment", i))
                                    .h(px(34.))
                                    .w_full()
                                    .justify_start()
                                    .px(px(20.))
                                    .child(
                                        div()
                                            .text_color(rgb(if env.production {
                                                ERROR
                                            } else {
                                                FOCUS
                                            }))
                                            .child("●"),
                                    )
                                    .child(div().flex_1().truncate().child(env.name.clone()))
                                    .when(self.library.active_environment == Some(id), |row| {
                                        row.child("✓")
                                    })
                                    .on_click(cx.listener(move |shell, _, window, cx| {
                                        shell.environments(Some(id), window, cx)
                                    }))
                            }),
                    ),
            )
    }
}
