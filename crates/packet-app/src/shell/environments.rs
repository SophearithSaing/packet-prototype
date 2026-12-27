use super::*;
use gpui::{Focusable, PromptLevel};
use gpui_component::{
    button::Button,
    input::{Escape, InputEvent},
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_core::{Credentials, Environment, Value, Variable};
use packet_services::credentials::Vault;

impl Shell {
    pub(super) fn collection_auth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.drafts.get(self.active) else {
            return;
        };
        let Some(root) = self.library.collection(draft.parent) else {
            return;
        };
        let id = root.id;
        let auth = draft.editor.read(cx).snapshot(cx).fields.auth;
        if self.demo || self.phase != Phase::Ready || auth.scheme == packet_core::Scheme::Inherit {
            return;
        }
        let answer = window.prompt(PromptLevel::Warning, &format!("Use {} for {}?",auth.scheme.label(),root.name),
            Some("All requests that inherit authentication in this collection will use this setting."),
            &["Cancel","Set default"],cx);
        cx.spawn_in(window, async move |shell, cx| {
            if answer.await == Ok(1) {
                let _ = shell.update_in(cx, |shell, window, cx| {
                    let mut next = shell.library.clone();
                    next.collection_auth.insert(id, auth);
                    shell.write(next, window, cx, |shell, result, _, _| {
                        shell.error = result.err()
                    });
                });
            }
        })
        .detach();
    }

    pub(super) fn choose_environment(
        &mut self,
        id: Option<Id>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.phase != Phase::Ready || self.library.active_environment == id {
            return;
        }
        let mut next = self.library.clone();
        next.active_environment = id;
        self.write(next, window, cx, |shell, result, window, cx| {
            shell.error = result.err();
            if result.is_ok()
                && shell.environment_focus.is_focused(window)
                && let Some(draft) = shell.drafts.get(shell.active)
            {
                draft
                    .editor
                    .update(cx, |editor, cx| editor.focus_url(window, cx));
            }
        });
    }

    pub(super) fn environment_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let shell = cx.weak_entity();
        let current = self.library.active_environment;
        let mut choices = vec![(None, "No environment".to_string())];
        choices.extend(
            self.library
                .environments
                .iter()
                .map(|e| (Some(e.id), e.name.clone())),
        );
        let label = self
            .library
            .environment()
            .map(|env| {
                if env.production {
                    format!("Production · {}", env.name)
                } else {
                    env.name.clone()
                }
            })
            .unwrap_or_else(|| "No environment".into());
        Button::new("target")
            .track_focus(&self.environment_focus)
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (id, name) in &choices {
                    let shell = shell.clone();
                    let id = *id;
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(current == id)
                            .on_click(move |_, window, cx| {
                                let _ = shell.update(cx, |shell, cx| {
                                    shell.choose_environment(id, window, cx);
                                });
                            }),
                    );
                }
                let shell = shell.clone();
                menu.separator()
                    .item(PopupMenuItem::new("Manage environments…").on_click(
                        move |_, window, cx| {
                            let _ =
                                shell.update(cx, |shell, cx| shell.environments(None, window, cx));
                        },
                    ))
            })
    }

    pub(super) fn environments(
        &self,
        inspect: Option<Id>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.demo || self.phase != Phase::Ready || window.has_active_dialog(cx) {
            return;
        }
        self.edit_environments(inspect, None, false, window, cx);
    }

    pub(super) fn edit_environments(
        &self,
        inspect: Option<Id>,
        repair: Option<WeakEntity<targets::Panel>>,
        capture: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.library.active_environment;
        let shell = cx.weak_entity();
        let manager = cx.new(|cx| {
            let mut drafts = self
                .library
                .environments
                .iter()
                .map(|env| DraftEnv::new(env, window, cx))
                .collect::<Vec<_>>();
            let index = drafts
                .iter()
                .position(|e| Some(e.id) == inspect.or(active))
                .unwrap_or(0);
            if drafts.is_empty() {
                drafts.push(DraftEnv::new(&Environment::new(""), window, cx));
            }
            let mut manager = Manager {
                capture: None,
                original: self.library.environments.clone(),
                repair,
                shell,
                drafts,
                active,
                index,
                error: None,
                busy: false,
                dirty: false,
            };
            if capture {
                manager.active = Some(manager.drafts[index].id);
                let name = input("", "Name", false, window, cx);
                manager.capture = Some(name.clone());
                manager.drafts[index].rows.push(VarRow {
                    name,
                    value: input("", "Set on next capture", true, window, cx),
                    secret: Some(Id::new_v4()),
                    revealed: false,
                    loaded: false,
                });
            }
            manager
        });
        let state = manager.read(cx);
        let draft = &state.drafts[state.index];
        let name = state
            .capture
            .as_ref()
            .filter(|_| !draft.original.name.is_empty())
            .unwrap_or(&draft.name)
            .clone();
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title("Manage environments")
                .w(px(920.).min(window.viewport_size().width - px(40.)))
                .keyboard(false)
                .close_button(false)
                .overlay_closable(false)
                .child(manager.clone())
        });
        name.focus_handle(cx).focus(window, cx);
    }
}

struct Manager {
    capture: Option<Entity<InputState>>,
    original: Vec<Environment>,
    repair: Option<WeakEntity<targets::Panel>>,
    shell: WeakEntity<Shell>,
    drafts: Vec<DraftEnv>,
    index: usize,
    active: Option<Id>,
    dirty: bool,
    busy: bool,
    error: Option<&'static str>,
}

struct DraftEnv {
    original: Environment,
    id: Id,
    name: Entity<InputState>,
    production: bool,
    rows: Vec<VarRow>,
}
struct VarRow {
    name: Entity<InputState>,
    value: Entity<InputState>,
    secret: Option<Id>,
    revealed: bool,
    loaded: bool,
}

fn input(
    text: &str,
    placeholder: &str,
    secret: bool,
    window: &mut Window,
    cx: &mut Context<Manager>,
) -> Entity<InputState> {
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(text.to_owned())
            .placeholder(placeholder.to_owned())
            .masked(secret)
    });
    cx.subscribe(&input, |view, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            for row in view.drafts.iter_mut().flat_map(|draft| &mut draft.rows) {
                if row.value == input {
                    row.loaded = false;
                }
            }
            view.dirty = true;
            cx.notify();
        }
    })
    .detach();
    input
}

impl DraftEnv {
    fn new(env: &Environment, window: &mut Window, cx: &mut Context<Manager>) -> Self {
        let rows = env
            .variables
            .iter()
            .map(|var| {
                let (text, secret) = match &var.value {
                    Value::Text(text) => (text.as_str(), None),
                    Value::Secret(id) => ("", Some(*id)),
                };
                VarRow {
                    revealed: false,
                    loaded: false,
                    name: input(&var.name, "Name", false, window, cx),
                    value: input(
                        text,
                        if secret.is_some() {
                            "Set or replace secret"
                        } else {
                            "Value"
                        },
                        secret.is_some(),
                        window,
                        cx,
                    ),
                    secret,
                }
            })
            .collect();
        Self {
            original: env.clone(),
            id: env.id,
            name: input(&env.name, "Environment name", false, window, cx),
            production: env.production,
            rows,
        }
    }

    fn model(&self, cx: &App, writes: &mut Vec<(Id, Id, String)>) -> Environment {
        let variables: Vec<_> = self
            .rows
            .iter()
            .map(|row| {
                let text = row.value.read(cx).value().to_string();
                let value = match row.secret {
                    Some(id) if text.is_empty() || row.loaded => Value::Secret(id),
                    Some(_) => {
                        let key = Id::new_v4();
                        writes.push((self.id, key, text));
                        Value::Secret(key)
                    }
                    None => Value::Text(text),
                };
                Variable {
                    name: row.name.read(cx).value().trim().into(),
                    value,
                }
            })
            .collect();
        let mut captures = self.original.captures.clone();
        captures.retain(|name, _| {
            self.original
                .variables
                .iter()
                .any(|v| &v.name == name && variables.contains(v))
        });
        Environment {
            captures,
            id: self.id,
            name: self.name.read(cx).value().trim().into(),
            production: self.production,
            variables,
        }
    }
}

impl Manager {
    fn new_draft(&mut self, copy: bool, window: &mut Window, cx: &mut Context<Self>) {
        let model = if copy {
            let env = self.drafts[self.index].model(cx, &mut vec![]);
            env.duplicate(&format!("{} copy", env.name))
        } else {
            Environment::new("")
        };
        let draft = DraftEnv::new(&model, window, cx);
        draft.name.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.index = self.drafts.len();
        self.drafts.push(draft);
        self.dirty = true;
        cx.notify();
    }

    fn add_variable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = input("", "Name", false, window, cx);
        key.focus_handle(cx).focus(window, cx);
        self.drafts[self.index].rows.push(VarRow {
            revealed: false,
            loaded: false,
            name: key,
            value: input("", "Value", false, window, cx),
            secret: None,
        });
        self.dirty = true;
        cx.notify();
    }

    fn remove(&mut self, row: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.index;
        if row.is_none() && self.repair.is_some() && self.active == Some(self.drafts[index].id) {
            self.error = Some("Return to the editor to delete the active environment.");
            cx.notify();
            return;
        }
        let message = if row.is_some() {
            "Remove variable?"
        } else {
            "Delete environment and its cookies?"
        };
        let answer = window.prompt(PromptLevel::Warning, message, Some("Requests referencing these variables may stop working. Changes take effect on Save."), &["Cancel", "Remove"], cx);
        cx.spawn_in(window, async move |view, cx| {
            if answer.await != Ok(1) {
                return;
            }
            let _ = view.update(cx, |view, cx| {
                if let Some(i) = row {
                    view.drafts[index].rows.remove(i);
                } else {
                    let env = view.drafts.remove(index);
                    if Some(env.id) == view.active {
                        view.active = None;
                    }
                    view.index = index.saturating_sub(1);
                }
                view.dirty = true;
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if !self.dirty {
            window.close_dialog(cx);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            "Discard environment changes?",
            None,
            &["Cancel", "Discard"],
            cx,
        );
        cx.spawn_in(window, async move |view, cx| {
            if answer.await == Ok(1) {
                let _ = view.update_in(cx, |_, window, cx| window.close_dialog(cx));
            }
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let mut next = shell.read(cx).library.clone();
        if shell.read(cx).phase != Phase::Ready {
            self.error = Some("Workspace busy. Try again.");
            cx.notify();
            return;
        }
        if next.environments != self.original {
            self.error =
                Some("Variables changed while editing. Reopen environments to review them.");
            cx.notify();
            return;
        }
        let mut writes = Vec::new();
        next.environments = self
            .drafts
            .iter()
            .map(|draft| draft.model(cx, &mut writes))
            .collect();
        next.active_environment = self.active;
        if let Err(error) = next.validate() {
            self.error = Some(error);
            cx.notify();
            return;
        }
        self.busy = true;
        let repair = self.repair.clone();
        let created = self.capture.as_ref().and_then(|field| {
            let draft = self.drafts.iter().find(|d| Some(d.id) == self.active)?;
            let row = draft.rows.iter().find(|r| &r.name == field)?;
            Some((
                field.read(cx).value().trim().to_string(),
                row.secret.is_some(),
            ))
        });
        self.error = None;
        cx.notify();
        let view = cx.weak_entity();
        shell.update(cx, |shell, cx| {
            shell.write_with_secrets(
                next,
                writes,
                window,
                cx,
                move |shell, result, window, cx| {
                    if let Err(error) = result {
                        let _ = view.update(cx, |view, cx| {
                            view.busy = false;
                            view.error = Some(error);
                            cx.notify();
                        });
                    } else {
                        window.close_dialog(cx);
                        if let Some((name, secret)) = created
                            && let Some(draft) = shell.drafts.get(shell.active)
                        {
                            draft.editor.update(cx, |editor, cx| {
                                editor.capture_variable(name, secret, cx);
                                editor.focus_capture(window, cx);
                            });
                        }
                        if let Some(panel) = repair {
                            let _ = panel.update(cx, |panel, cx| panel.repaired(shell, window, cx));
                        }
                    }
                },
            );
        });
    }

    fn reveal(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let env = &mut self.drafts[self.index];
        let scope = env.id;
        let row = &mut env.rows[i];
        let Some(id) = row.secret else { return };
        let input = row.value.clone();
        if row.revealed || !input.read(cx).value().is_empty() {
            row.revealed = !row.revealed;
            input.update(cx, |field, cx| field.set_masked(!row.revealed, window, cx));
            return;
        }
        let read = cx.background_spawn(async move { Vault.read(Some(scope), id) });
        cx.spawn_in(window, async move |view, cx| {
            let result = read.await;
            let _ = view.update_in(cx, |view, window, cx| {
                let Some(row) = view
                    .drafts
                    .get_mut(view.index)
                    .filter(|e| e.id == scope)
                    .and_then(|e| {
                        e.rows
                            .iter_mut()
                            .find(|row| row.value == input && row.secret == Some(id))
                    })
                else {
                    return;
                };
                match result {
                    Ok(text) if input.read(cx).value().is_empty() => {
                        input.update(cx, |field, cx| {
                            row.loaded = true;
                            row.revealed = true;
                            field.set_value(text, window, cx);
                            field.set_masked(false, window, cx);
                        })
                    }
                    Err(error) => view.error = Some(error),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn variables(&self, env: &DraftEnv, cx: &Context<Self>) -> Div {
        let active = self.active == Some(env.id);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .p(px(16.))
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&env.name).aria_label("Environment name")),
                    )
                    .when(self.repair.is_none(), |row| {
                        row.child(
                            button("activate")
                                .text_color(rgb(ACTIVE))
                                .child(if active { "✓ Active" } else { "Set active" })
                                .on_click(cx.listener(|view, _, _, cx| {
                                    let id = Some(view.drafts[view.index].id);
                                    view.active = if view.active == id { None } else { id };
                                    view.dirty = true;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        button("duplicate")
                            .aria_label("Duplicate environment")
                            .child(icon('\u{e14d}'))
                            .on_click(
                                cx.listener(|view, _, window, cx| view.new_draft(true, window, cx)),
                            ),
                    )
                    .child(
                        button("delete")
                            .aria_label("Delete environment")
                            .child(icon('\u{e872}'))
                            .on_click(
                                cx.listener(|view, _, window, cx| view.remove(None, window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(
                        button("production")
                            .child(if env.production {
                                "☑ Production"
                            } else {
                                "☐ Production"
                            })
                            .on_click(cx.listener(|view, _, _, cx| {
                                let env = &mut view.drafts[view.index];
                                env.production = !env.production;
                                view.dirty = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        button("add-var")
                            .text_color(rgb(ACTIVE))
                            .child("+ Add variable")
                            .on_click(
                                cx.listener(|view, _, window, cx| view.add_variable(window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("vars")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        bar(32.)
                            .px(px(6.))
                            .bg(rgb(CANVAS))
                            .text_size(px(12.))
                            .child(div().flex_1().child("Name"))
                            .child(div().flex_1().child("Value"))
                            .child(div().w(px(126.)).child("Type")),
                    )
                    .children(env.rows.iter().enumerate().map(|(i, row)| {
                        let status = env
                            .original
                            .captures
                            .get(row.name.read(cx).value().as_ref());
                        let source = status.and_then(|status| {
                            let (request, at) = status.updated?;
                            let shell = self.shell.upgrade()?;
                            let name = shell
                                .read(cx)
                                .library
                                .get(request)
                                .map_or("Deleted request", |e| e.name.as_str());
                            let time = time::OffsetDateTime::from_unix_timestamp(at as i64).ok()?;
                            Some(format!(
                                "From {name} · {} {:02}:{:02}:{:02} UTC",
                                time.date(),
                                time.hour(),
                                time.minute(),
                                time.second()
                            ))
                        });
                        let controls = bar(48.)
                            .px(px(2.))
                            .gap(px(4.))
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&row.name)
                                        .aria_label("Variable name")
                                        .appearance(false),
                                ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&row.value)
                                        .aria_label("Variable value")
                                        .appearance(false),
                                ),
                            )
                            .child(button(("reveal", i)).w(px(26.)).when(
                                row.secret.is_some(),
                                |b| {
                                    b.aria_label("Reveal secret")
                                        .child(icon('\u{e8f4}'))
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.reveal(i, window, cx)
                                        }))
                                },
                            ))
                            .child(
                                button(("kind", i))
                                    .w(px(62.))
                                    .child(if row.secret.is_some() {
                                        "Secret"
                                    } else {
                                        "Text"
                                    })
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        let draft = &view.drafts[view.index];
                                        if draft.rows[i].secret.is_some_and(|key| {
                                            draft
                                                .original
                                                .variables
                                                .iter()
                                                .any(|var| var.value == Value::Secret(key))
                                        }) {
                                            view.error =
                                                Some("Existing secrets cannot be changed to Text.");
                                            cx.notify();
                                            return;
                                        }
                                        let row = &mut view.drafts[view.index].rows[i];
                                        let secret = row.secret.is_none();
                                        row.secret = secret.then(Id::new_v4);
                                        row.loaded = false;
                                        row.revealed = false;
                                        row.value.update(cx, |field, cx| {
                                            if !secret {
                                                field.set_value("", window, cx);
                                            }
                                            field.set_masked(secret, window, cx);
                                        });
                                        view.dirty = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                button(("remove", i))
                                    .aria_label("Remove variable")
                                    .child("×")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.remove(Some(i), window, cx)
                                    })),
                            );
                        div()
                            .child(controls)
                            .when_some(source, |item, text| {
                                item.child(
                                    div()
                                        .px(px(8.))
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(rgb(MUTED))
                                        .child(text),
                                )
                            })
                            .when(status.is_some_and(|s| s.failed), |item| {
                                item.child(
                                    div()
                                        .px(px(8.))
                                        .text_size(px(12.))
                                        .text_color(rgb(ERROR))
                                        .child("Last capture failed. Previous value retained."),
                                )
                            })
                    })),
            )
            .child(div().text_color(rgb(MUTED)).text_size(px(12.)).child(
                "Secrets stay in the system credential store. Duplicates need new secret values.",
            ))
    }
}

impl Render for Manager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div()
            .key_context("Packet")
            .flex()
            .flex_col()
            .gap(px(10.))
            .on_action(cx.listener(|view, _: &SaveRequest, window, cx| view.save(window, cx)))
            .capture_action(cx.listener(|view, _: &Escape, window, cx| {
                cx.stop_propagation();
                view.cancel(window, cx);
            }))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    view.cancel(window, cx);
                    cx.stop_propagation();
                }
                if event.keystroke.modifiers.alt && !view.busy {
                    match event.keystroke.key.as_str() {
                        "v" if !view.drafts.is_empty() => view.add_variable(window, cx),
                        "a" if !view.drafts.is_empty() && view.repair.is_none() => {
                            view.active = Some(view.drafts[view.index].id);
                            view.dirty = true;
                            cx.notify();
                        }
                        "n" => view.new_draft(false, window, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            }));
        if self.busy {
            return panel.child("Saving environment changes…");
        }
        let rail =
            div()
                .flex()
                .flex_col()
                .bg(rgb(CANVAS))
                .w(px(186.))
                .py(px(10.))
                .px(px(8.))
                .child(
                    div()
                        .id("env-list")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, _, cx| {
                            match event.keystroke.key.as_str() {
                                "up" => view.index = view.index.saturating_sub(1),
                                "down" => {
                                    view.index =
                                        (view.index + 1).min(view.drafts.len().saturating_sub(1))
                                }
                                _ => return,
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .children(self.drafts.iter().enumerate().map(|(i, env)| {
                            let name = env.name.read(cx).value();
                            button(("env", i))
                                .w_full()
                                .justify_start()
                                .h(px(36.))
                                .when(i == self.index, |row| {
                                    row.bg(rgb(SELECTED)).text_color(rgb(ACTIVE))
                                })
                                .child(div().flex_1().truncate().child(if name.is_empty() {
                                    "Untitled".into()
                                } else {
                                    name
                                }))
                                .when(self.active == Some(env.id), |row| row.child("✓"))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.index = i;
                                    view.error = None;
                                    cx.notify();
                                }))
                        })),
                )
                .child(button("new-env").child("+ New environment").on_click(
                    cx.listener(|view, _, window, cx| view.new_draft(false, window, cx)),
                ));
        panel
            .when(self.capture.is_some(), |panel| panel.child("Name the new variable and save to select it in Captures. Use Text only for non-sensitive values."))
            .child(
                div()
                    .flex()
                    .h(px(390.).min(window.viewport_size().height - px(230.)))
                    .child(rail)
                    .when_some(self.drafts.get(self.index), |body, env| {
                        body.child(self.variables(env, cx))
                    }),
            )
            .when_some(self.error, |panel, error| {
                panel.child(div().text_color(rgb(ERROR)).child(error))
            })
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .justify_end()
                    .child(
                        button("cancel")
                            .child("Cancel")
                            .on_click(cx.listener(|view, _, window, cx| view.cancel(window, cx))),
                    )
                    .child(
                        primary("save-env")
                            .child("Save changes")
                            .on_click(cx.listener(|view, _, window, cx| view.save(window, cx))),
                    ),
            )
    }
}
