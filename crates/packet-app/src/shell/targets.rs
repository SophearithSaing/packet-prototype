use super::*;
use gpui::Task;
use gpui_component::{
    button::{Button, ButtonVariants},
    input::EditorState,
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_core::{Auth, Environment, Scheme};
use packet_services::{HttpClient, credentials::Vault, review::Review};

#[derive(Clone, PartialEq)]
pub(super) struct Snapshot {
    pub request: Request,
    pub inherited: Auth,
}

impl Snapshot {
    pub fn payload(&self) -> &str {
        self.request
            .cases
            .iter()
            .find(|c| c.id == self.request.selected)
            .map_or("", |c| &c.name)
    }

    fn auth(&self) -> &'static str {
        let scheme = self.request.fields.effective_auth(&self.inherited).scheme;
        if scheme == Scheme::Inherit {
            "No auth"
        } else {
            scheme.label()
        }
    }
}

impl Shell {
    pub(super) fn review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo || self.phase != Phase::Ready || self.prompting || window.has_active_dialog(cx)
        {
            return;
        }
        let Some(draft) = self.drafts.get(self.active) else {
            return;
        };
        let editor = draft.editor.read(cx);
        let revision = editor.revision;
        let request = match editor.send_snapshot(cx) {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return;
            }
        };
        let current = Snapshot {
            request,
            inherited: editor.inherited_auth(),
        };
        let (snapshot, choices) = if let Some(run) = &self.run {
            let mut rerun = run.snapshot.clone();
            rerun
                .request
                .fields
                .capture
                .clone_from(&current.request.fields.capture);
            (rerun, run.ids())
        } else {
            (
                current.clone(),
                self.library.active_environment.into_iter().collect(),
            )
        };
        let shell = cx.weak_entity();
        let focus = cx.focus_handle();
        let panel = cx.new(|cx| {
            let mut panel = Panel {
                network: self.library.preferences.network.clone(),
                shell,
                current: (snapshot != current).then_some(current),
                snapshot,
                selected: choices,
                environments: vec![],
                cursor: 0,
                focus: focus.clone(),
                scroll: ScrollHandle::new(),
                prepared: None,
                preparing: None,
                error: None,
                revision,
                request_id: draft.id,
                origin: window.focused(cx),
            };
            panel.revalidate(self, cx);
            panel.cursor = panel
                .environments
                .iter()
                .position(|e| panel.selected.first() == Some(&e.id))
                .unwrap_or(0);
            panel.scroll.scroll_to_item(panel.cursor);
            panel
        });
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title("Send to multiple environments")
                .centered()
                .w(px(720.).min(window.viewport_size().width - px(36.)))
                .keyboard(false)
                .overlay_closable(false)
                .child(panel.clone())
        });
        focus.focus(window, cx);
    }
}

pub(super) struct Panel {
    network: packet_core::Network,
    shell: WeakEntity<Shell>,
    snapshot: Snapshot,
    current: Option<Snapshot>,
    revision: u64,
    origin: Option<FocusHandle>,
    environments: Vec<Environment>,
    selected: Vec<Id>,
    cursor: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    prepared: Option<Review>,
    preparing: Option<Task<()>>,
    error: Option<&'static str>,
    request_id: Id,
}

impl Panel {
    fn revalidate(&mut self, shell: &Shell, cx: &mut Context<Self>) {
        self.environments = shell.library.environments.clone();
        self.selected.retain(|id| {
            self.environments
                .iter()
                .any(|e| e.id == *id && !e.production)
        });
        self.cursor = self.cursor.min(self.environments.len().saturating_sub(1));
        self.prepare(shell.jars.clone(), cx);
    }

    pub(super) fn repaired(&mut self, shell: &Shell, window: &mut Window, cx: &mut Context<Self>) {
        self.revalidate(shell, cx);
        self.focus.focus(window, cx);
    }

    fn prepare(&mut self, jars: packet_services::cookies::SharedJars, cx: &mut Context<Self>) {
        self.prepared = None;
        self.error = None;
        let mut snapshot = self.snapshot.clone();
        snapshot
            .request
            .cases
            .retain(|case| case.id == snapshot.request.selected);
        let environments = self.environments.clone();
        let network = self.network.clone();
        let task = cx.background_spawn(async move {
            Review::with_network(
                &snapshot.request,
                &snapshot.inherited,
                &environments,
                &Vault,
                jars,
                &network,
            )
        });
        // Replacing this task also drops the previous completion callback.
        self.preparing = Some(cx.spawn(async move |panel, cx| {
            let result = task.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.prepared = Some(result);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn change_payload(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.snapshot.request.selected = id;
        if let Some(shell) = self.shell.upgrade() {
            self.prepare(shell.read(cx).jars.clone(), cx);
        }
        self.focus.focus(window, cx);
    }

    fn toggle(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(env) = self.environments.get(index) else {
            return;
        };
        self.error = None;
        self.cursor = index;
        if let Some(pos) = self.selected.iter().position(|id| *id == env.id) {
            self.selected.remove(pos);
        } else if self.selected.len() == 3 {
            self.error = Some("Uncheck a target before choosing another.");
        } else {
            self.selected.push(env.id);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn repair(&self, window: &mut Window, cx: &mut Context<Self>) {
        let inspect = self.environments.get(self.cursor).map(|e| e.id);
        let panel = cx.weak_entity();
        let _ = self.shell.update(cx, |shell, cx| {
            shell.edit_environments(inspect, Some(panel), false, window, cx)
        });
    }

    fn preview(&self, window: &mut Window, cx: &mut Context<Self>) {
        use std::fmt::Write;
        let Some(review) = &self.prepared else { return };
        let mut text = String::new();
        for row in review.rows() {
            let dest = &row.destination;
            let _ = writeln!(
                text,
                "{} · {} · {}",
                dest.name,
                self.snapshot.payload(),
                self.snapshot.auth()
            );
            if let Some(problem) = review.problem(dest.id, &self.selected) {
                let _ = writeln!(text, "{problem}");
            }
            if let Ok(preview) = &row.preview {
                if let Some(rule) = &self.snapshot.request.fields.capture {
                    let _ = writeln!(text, "Updates {} on a 2xx response", rule.variable);
                }
                if let Some(warning) = &preview.refresh_warning {
                    let _ = writeln!(text, "{warning}");
                }
                let _ = writeln!(
                    text,
                    "{} {}",
                    self.snapshot.request.method.label(),
                    preview.url
                );
                for (name, value) in &preview.headers {
                    let _ = writeln!(text, "{name}: {value}");
                }
                if !preview.variables.is_empty() {
                    let _ = writeln!(
                        text,
                        "\nVariables from {}: {}",
                        dest.name,
                        preview.variables.join(", ")
                    );
                }
                if preview.body_substitutions {
                    text.push_str("Payload uses substitutions\n");
                }
                if !preview.body.is_empty() {
                    let _ = writeln!(text, "\n{}", preview.body);
                }
            }
            text.push_str("\n────────────────────────────────────────\n\n");
        }
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("plaintext")
                .soft_wrap(true)
                .default_value(text)
        });
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title("Preview requests · Secrets masked")
                .centered()
                .w(px(820.).min(window.viewport_size().width - px(36.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .h(px(540.).min(window.viewport_size().height - px(190.)))
                        .child(crate::workspace::code(
                            &editor,
                            "Masked request previews",
                            true,
                        )),
                )
                .child(
                    button("return")
                        .child("Back to review")
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
        });
    }

    fn ready(&self) -> bool {
        self.prepared
            .as_ref()
            .is_some_and(|review| review.validate(&self.selected).is_ok())
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        let mut warning = self.prepared.as_ref().unwrap().warning(&self.selected);
        if self
            .shell
            .upgrade()
            .is_some_and(|shell| shell.read(cx).run.as_ref().is_some_and(|r| r.pending() > 0))
        {
            warning.get_or_insert_default().push_str(
                " This replaces pending requests. Cancellation cannot undo server changes.",
            );
        }
        if let Some(detail) = warning {
            let panel = cx.weak_entity();
            confirm_run(
                "Confirm these destinations",
                detail,
                "Cancel",
                format!("Send {} requests", self.selected.len()),
                window,
                cx,
                move |window, cx| {
                    let _ = panel.update(cx, |panel, cx| panel.launch(window, cx));
                },
            );
        } else {
            self.launch(window, cx);
        }
    }

    fn launch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready() {
            return;
        }
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let state = shell.read(cx);
        if state.phase != Phase::Ready
            || state.library.environments != self.environments
            || state.drafts.get(state.active).is_none_or(|draft| {
                draft.id != self.request_id || draft.editor.read(cx).revision != self.revision
            })
        {
            self.error = Some("Inputs changed. Close and reopen this review.");
            self.prepared = None;
            cx.notify();
            return;
        }
        let approved = match self
            .prepared
            .take()
            .unwrap()
            .authorize(&self.selected, true)
        {
            Ok(batch) => batch,
            Err(error) => {
                self.prepare(state.jars.clone(), cx);
                self.error = Some(error);
                return;
            }
        };
        if let Err(error) = state.client.get_or_init(HttpClient::new) {
            self.error = Some(error);
            cx.notify();
            return;
        }
        window.close_dialog(cx);
        shell.update(cx, |shell, cx| {
            shell.start_run(
                self.snapshot.clone(),
                self.origin.clone(),
                approved,
                window,
                cx,
            )
        });
    }

    fn payload_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let panel = cx.weak_entity();
        let choices: Vec<_> = self
            .snapshot
            .request
            .cases
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let selected = self.snapshot.request.selected;
        Button::new("payload")
            .ghost()
            .label(self.snapshot.payload().to_owned())
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (id, label) in &choices {
                    let panel = panel.clone();
                    let id = *id;
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(selected == id)
                            .on_click(move |_, window, cx| {
                                let _ = panel
                                    .update(cx, |panel, cx| panel.change_payload(id, window, cx));
                            }),
                    );
                }
                menu
            })
    }

    fn row(&self, i: usize, env: &Environment, cx: &Context<Self>) -> Stateful<Div> {
        let checked = self.selected.contains(&env.id);
        let row = self.prepared.as_ref().and_then(|r| r.rows().get(i));
        let problem = self
            .prepared
            .as_ref()
            .and_then(|r| r.problem(env.id, &self.selected));
        let host = row.map_or("Checking…", |r| r.destination.origin.as_str());
        let preview = row.and_then(|r| r.preview.as_ref().ok());
        let detail = if let Some(err) = problem {
            err.to_owned()
        } else if let Some(preview) = preview {
            let mut details = preview.variables.clone();
            if let Some(rule) = &self.snapshot.request.fields.capture {
                details.insert(0, format!("Updates {} on 2xx", rule.variable));
            }
            if let Some(warning) = &preview.refresh_warning {
                details.insert(0, warning.clone());
            }
            let mut detail = details.join(", ");
            if preview.body_substitutions {
                detail.push_str(" · Payload substitutions");
            }
            detail
        } else {
            String::new()
        };
        div()
            .id(("target", i))
            .px(px(12.))
            .py(px(8.))
            .cursor_pointer()
            .border_b_1()
            .border_color(rgb(BORDER))
            .when(self.cursor == i, |row| row.bg(rgb(0xf0f8f6)))
            .hover(|row| row.bg(rgb(CANVAS)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(32.))
                    .child(
                        div()
                            .text_size(px(19.))
                            .text_color(rgb(FOCUS))
                            .child(if checked { "☑" } else { "☐" }),
                    )
                    .child(
                        div()
                            .text_color(rgb(if env.production { ERROR } else { SUCCESS }))
                            .child("●"),
                    )
                    .child(
                        div()
                            .w(px(152.))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(env.name.clone()),
                    )
                    .when(env.production, |row| {
                        row.child(
                            div()
                                .text_color(rgb(ERROR))
                                .text_size(px(11.))
                                .child("PROD"),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(MONO)
                            .truncate()
                            .text_size(px(12.))
                            .child(host.to_owned()),
                    )
                    .child(div().text_color(rgb(MUTED)).child(self.snapshot.auth())),
            )
            .when(!detail.is_empty(), |row| {
                row.child(
                    div()
                        .pl(px(29.))
                        .text_size(px(12.))
                        .text_color(rgb(if problem.is_some() { ERROR } else { MUTED }))
                        .child(detail),
                )
            })
            .on_click(cx.listener(move |panel, _, window, cx| panel.toggle(i, window, cx)))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let request = &self.snapshot.request;
        let count = self.selected.len();
        let warning = self
            .prepared
            .as_ref()
            .and_then(|review| review.warning(&self.selected));
        let list = div()
            .id("target-list")
            .track_focus(&self.focus)
            .tab_stop(true)
            .border_1()
            .border_color(rgb(BORDER))
            .rounded(px(6.))
            .focus_visible(|s| s.border_color(rgb(FOCUS)))
            .max_h(px(242.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_key_down(
                cx.listener(|panel, event: &gpui::KeyDownEvent, window, cx| {
                    match event.keystroke.key.as_str() {
                        "up" => panel.cursor = panel.cursor.saturating_sub(1),
                        "down" => {
                            panel.cursor =
                                (panel.cursor + 1).min(panel.environments.len().saturating_sub(1))
                        }
                        "space" => panel.toggle(panel.cursor, window, cx),
                        "enter" => {}
                        _ => return,
                    }
                    panel.scroll.scroll_to_item(panel.cursor);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .when(self.environments.is_empty(), |list| {
                list.child(
                    div()
                        .p(px(14.))
                        .child("Create at least two environments with distinct destinations."),
                )
            })
            .children(
                self.environments
                    .iter()
                    .enumerate()
                    .map(|(i, env)| self.row(i, env, cx)),
            );
        let header = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .font_family(MONO)
                    .text_color(rgb(method_color(request.method)))
                    .child(request.method.label()),
            )
            .child(
                div().flex_1().truncate().font_family(MONO).child(
                    request
                        .url
                        .split(['?', '#'])
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                ),
            )
            .child("Payload")
            .child(self.payload_menu(cx));
        let content = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(header)
            .when(self.current.is_some(), |row| {
                row.child(
                    button("load-current")
                        .child("Load current editor inputs")
                        .text_color(rgb(ACTIVE))
                        .on_click(cx.listener(|panel, _, window, cx| {
                            if let Some(current) = panel.current.take() {
                                panel.snapshot = current;
                                panel.change_payload(panel.snapshot.request.selected, window, cx);
                            }
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Environments"),
                    )
                    .child(format!("{count} selected · Choose 2 or 3")),
            )
            .child(list)
            .child(
                div().text_color(rgb(MUTED)).child(
                    if self.network.send_cookies && !self.snapshot.request.fields.omit_cookies {
                        "Each request uses its environment’s variables, credentials and cookies."
                    } else {
                        "Each request uses its environment’s variables and credentials. Cookies are off."
                    },
                ),
            )
            .when_some(warning, |panel, detail| {
                panel.child(
                    div()
                        .rounded(px(6.))
                        .bg(rgb(0xfff2d9))
                        .text_color(rgb(0x884400))
                        .p(px(12.))
                        .child(detail),
                )
            })
            .when_some(self.error, |panel, error| {
                panel.child(div().text_color(rgb(ERROR)).child(error))
            });
        let ready = self.ready();
        let footer = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .border_t_1()
            .border_color(rgb(BORDER))
            .pt(px(12.))
            .child(
                button("preview")
                    .child("Preview requests")
                    .text_color(rgb(ACTIVE))
                    .on_click(cx.listener(|panel, _, window, cx| panel.preview(window, cx))),
            )
            .child(
                button("repair")
                    .child("Edit environments…")
                    .on_click(cx.listener(|panel, _, window, cx| panel.repair(window, cx))),
            )
            .child(div().flex_1())
            .child(
                button("cancel")
                    .child("Cancel")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                primary("send-batch")
                    .child(if count == 1 {
                        "Send 1 request".to_owned()
                    } else {
                        format!("Send {count} requests")
                    })
                    .when(!ready, |button| {
                        button.opacity(0.4).cursor_default().tab_stop(false)
                    })
                    .when(ready, |button| {
                        button
                            .on_click(cx.listener(|panel, _, window, cx| panel.confirm(window, cx)))
                    }),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .text_size(px(13.))
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    window.close_dialog(cx);
                }
            })
            .child(
                div()
                    .id("review-content")
                    .overflow_y_scroll()
                    .max_h(window.viewport_size().height - px(225.))
                    .child(content),
            )
            .child(footer)
    }
}
