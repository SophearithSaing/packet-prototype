use super::*;
use gpui::{Focusable, PromptLevel};
use gpui_component::{
    button::Button,
    input::{Escape, InputEvent},
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_core::{Check, Target};
use packet_services::{
    cookies::{SameSite, SharedJars, StoredCookie},
    credentials::Vault,
};
use url::Url;

struct JarTarget {
    id: Option<Id>,
    name: String,
    url: Option<Url>,
}

struct Manager {
    shell: WeakEntity<Shell>,
    jars: SharedJars,
    targets: Vec<JarTarget>,
    index: usize,
    filter: Entity<InputState>,
    edit: Option<Edit>,
    dirty: bool,
    error: Option<&'static str>,
}

struct Edit {
    cookie: StoredCookie,
    name: Entity<InputState>,
    value: Entity<InputState>,
    domain: Entity<InputState>,
    path: Entity<InputState>,
    expires: Entity<InputState>,
    revealed: bool,
}

impl Shell {
    pub(super) fn cookies(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo || self.phase != Phase::Ready || window.has_active_dialog(cx) {
            return;
        }
        let address = if let Some(run) = &self.run {
            run.snapshot.request.url.clone()
        } else {
            self.drafts
                .get(self.active)
                .map(|d| d.editor.read(cx).address(cx))
                .unwrap_or_default()
        };
        let targets: Vec<_> = std::iter::once(None)
            .chain(self.library.environments.iter().map(Some))
            .map(|environment| JarTarget {
                id: environment.map(|env| env.id),
                name: environment
                    .map_or("No environment", |env| &env.name)
                    .to_owned(),
                url: Target {
                    environment,
                    credentials: &Vault,
                }
                .destination(&address)
                .ok(),
            })
            .collect();
        let index = targets
            .iter()
            .position(|target| {
                target.id
                    == self
                        .run
                        .as_ref()
                        .map(|run| run.target())
                        .or(self.library.active_environment)
            })
            .unwrap_or(0);
        let shell = cx.weak_entity();
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Find cookies"));
        let manager = cx.new(|cx: &mut Context<Manager>| {
            cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            let mut view = Manager {
                shell,
                jars: self.jars.clone(),
                targets,
                index,
                filter: filter.clone(),
                edit: None,
                dirty: false,
                error: None,
            };
            view.select_first(window, cx);
            view
        });
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title("Cookie manager")
                .w(px(852.).min(window.viewport_size().width - px(40.)))
                .keyboard(false)
                .close_button(false)
                .overlay_closable(false)
                .child(manager.clone())
        });
        filter.focus_handle(cx).focus(window, cx);
    }
}

impl Edit {
    fn new(cookie: StoredCookie, window: &mut Window, cx: &mut Context<Manager>) -> Self {
        let mut field = |value: String, secret: bool| {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(value)
                    .masked(secret)
            });
            cx.subscribe_in(
                &input,
                window,
                move |view, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        view.dirty = true;
                        view.error = None;
                        cx.notify();
                    }
                    InputEvent::Blur if secret => {
                        if let Some(edit) = &mut view.edit
                            && edit.value == *input
                        {
                            edit.revealed = false;
                            input.update(cx, |field, cx| field.set_masked(true, window, cx));
                        }
                    }
                    _ => {}
                },
            )
            .detach();
            input
        };
        Self {
            name: field(cookie.name.clone(), false),
            value: field(cookie.value.clone(), true),
            domain: field(cookie.domain.clone(), false),
            path: field(cookie.path.clone(), false),
            expires: field(
                cookie.expires.map(|t| t.to_string()).unwrap_or_default(),
                false,
            ),
            cookie,
            revealed: false,
        }
    }

    fn read(&self, cx: &App) -> Check<StoredCookie> {
        let expires = self.expires.read(cx).value();
        Ok(StoredCookie {
            name: self.name.read(cx).value().to_string(),
            value: self.value.read(cx).value().to_string(),
            domain: self.domain.read(cx).value().to_string(),
            path: self.path.read(cx).value().to_string(),
            expires: if expires.is_empty() {
                None
            } else {
                Some(
                    expires.parse().map_err(
                        |_| "Expiry: enter Unix seconds or leave blank for this session.",
                    )?,
                )
            },
            ..self.cookie.clone()
        })
    }
}

enum Navigation {
    Close,
    Target(usize),
    Cookie(StoredCookie),
    Add,
}

impl Manager {
    fn target(&self) -> &JarTarget {
        &self.targets[self.index]
    }

    fn items(&self) -> Vec<StoredCookie> {
        let target = self.target();
        let mut items = self
            .jars
            .lock()
            .map(|jars| jars.list(target.id).to_vec())
            .unwrap_or_default();
        if let Some(url) = &target.url {
            items.sort_by_key(|c| c.excluded(url).is_some());
        }
        items
    }

    fn select_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit = self
            .items()
            .into_iter()
            .next()
            .or_else(|| self.target().url.as_ref().map(StoredCookie::new))
            .map(|cookie| Edit::new(cookie, window, cx));
    }

    fn navigate(&mut self, go: Navigation, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty {
            let answer = window.prompt(
                PromptLevel::Warning,
                "Discard unsaved cookie changes?",
                None,
                &["Cancel", "Discard"],
                cx,
            );
            cx.spawn_in(window, async move |view, cx| {
                if answer.await == Ok(1) {
                    let _ = view.update_in(cx, |view, window, cx| {
                        view.dirty = false;
                        view.navigate(go, window, cx);
                    });
                }
            })
            .detach();
            return;
        }
        self.error = None;
        match go {
            Navigation::Close => window.close_dialog(cx),
            Navigation::Target(index) => {
                self.index = index;
                self.filter
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.select_first(window, cx);
            }
            Navigation::Cookie(item) => self.edit = Some(Edit::new(item, window, cx)),
            Navigation::Add => {
                if let Some(url) = &self.target().url {
                    let edit = Edit::new(StoredCookie::new(url), window, cx);
                    edit.name.focus_handle(cx).focus(window, cx);
                    self.edit = Some(edit);
                } else {
                    self.error = Some("Enter a request URL to add a cookie.");
                }
            }
        }
        cx.notify();
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scope = self.target().id;
        let _ = self.shell.update(cx, |shell, cx| {
            for draft in &shell.drafts {
                draft
                    .editor
                    .update(cx, |view, cx| view.cookies_changed(scope, cx));
            }
        });
        window.close_dialog(cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else { return };
        let target = self.target();
        let result = edit.read(cx).and_then(|item| {
            let url = target
                .url
                .as_ref()
                .ok_or("Resolve the current request URL first.")?;
            self.jars
                .lock()
                .map_err(|_| "Cookie jar unavailable.")?
                .save(target.id, url, item)
        });
        match result {
            Ok(()) => self.changed(window, cx),
            Err(message) => {
                self.error = Some(message);
                cx.notify();
            }
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else { return };
        let id = edit.cookie.id;
        let scope = self.target().id;
        let answer = window.prompt(
            PromptLevel::Warning,
            "Delete this cookie?",
            Some(&edit.cookie.name),
            &["Cancel", "Delete"],
            cx,
        );
        cx.spawn_in(window, async move |view, cx| {
            if answer.await == Ok(1) {
                let _ = view.update_in(cx, |view, window, cx| {
                    let Ok(mut jars) = view.jars.lock() else {
                        view.error = Some("Cookie jar unavailable.");
                        cx.notify();
                        return;
                    };
                    jars.remove(scope, id);
                    drop(jars);
                    view.changed(window, cx);
                });
            }
        })
        .detach();
    }

    fn selector(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let labels: Vec<_> = self.targets.iter().map(|t| t.name.clone()).collect();
        let index = self.index;
        let view = cx.weak_entity();
        Button::new("cookie-target")
            .label(labels[index].clone())
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (i, label) in labels.iter().enumerate() {
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(index == i)
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |view, cx| {
                                    view.navigate(Navigation::Target(i), window, cx)
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn form(&self, edit: &Edit, cx: &Context<Self>) -> Stateful<Div> {
        let cookie = &edit.cookie;
        let field = |label: &'static str, input: &Entity<InputState>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(label)
                .child(Input::new(input).aria_label(label))
        };
        type Flag = (&'static str, bool, fn(&mut StoredCookie));
        let flags: [Flag; 3] = [
            ("Secure", cookie.secure, |c| c.secure = !c.secure),
            ("HttpOnly", cookie.http_only, |c| c.http_only = !c.http_only),
            ("Host only", cookie.host_only, |c| {
                c.host_only = !c.host_only
            }),
        ];
        let same_site = match cookie.same_site {
            None => "Default",
            Some(SameSite::Lax) => "Lax",
            Some(SameSite::Strict) => "Strict",
            Some(SameSite::None) => "None",
        };
        div()
            .id("cookie-form")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .p(px(12.))
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(field("Name", &edit.name))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .child(field("Value", &edit.value))
                            .child(
                                button("reveal-cookie")
                                    .aria_label("Reveal value")
                                    .child(icon('\u{e8f4}'))
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        if let Some(edit) = &mut view.edit {
                                            edit.revealed = !edit.revealed;
                                            edit.value.update(cx, |field, cx| {
                                                field.set_masked(!edit.revealed, window, cx);
                                                field.focus(window, cx);
                                            });
                                        }
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .child(field("Domain", &edit.domain))
                            .child(field("Path", &edit.path)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .items_end()
                            .child(field("Expiry · Unix seconds or blank", &edit.expires))
                            .child(
                                button("same-site")
                                    .child(format!("SameSite: {same_site}"))
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        if let Some(edit) = &mut view.edit {
                                            edit.cookie.same_site = match edit.cookie.same_site {
                                                None => Some(SameSite::Lax),
                                                Some(SameSite::Lax) => Some(SameSite::Strict),
                                                Some(SameSite::Strict) => Some(SameSite::None),
                                                Some(SameSite::None) => None,
                                            };
                                            view.dirty = true;
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(div().flex().children(flags.into_iter().map(
                        |(label, checked, toggle)| {
                            button(label)
                                .child(if checked { "☑" } else { "☐" })
                                .child(label)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(edit) = &mut view.edit {
                                        toggle(&mut edit.cookie);
                                        view.dirty = true;
                                        cx.notify();
                                    }
                                }))
                        },
                    ))),
            )
    }
}

impl Render for Manager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target = self.target();
        let filter = self.filter.read(cx).value().to_lowercase();
        let items = self.items();
        let existing = self
            .edit
            .as_ref()
            .is_some_and(|e| items.iter().any(|c| c.id == e.cookie.id));
        let rail = div()
            .w(px(218.))
            .flex()
            .flex_col()
            .p(px(10.))
            .gap(px(8.))
            .bg(rgb(CANVAS))
            .child(Input::new(&self.filter).aria_label("Find cookies"))
            .child(
                div()
                    .id("cookie-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(
                        items
                            .into_iter()
                            .filter(|c| {
                                c.name.to_lowercase().contains(&filter)
                                    || c.domain.contains(&filter)
                            })
                            .enumerate()
                            .map(|(i, item)| {
                                let selected = self
                                    .edit
                                    .as_ref()
                                    .is_some_and(|edit| edit.cookie.id == item.id);
                                let reason = target.url.as_ref().map_or("Unresolved URL", |url| {
                                    item.excluded(url).unwrap_or("Eligible")
                                });
                                button(("cookie", i))
                                    .w_full()
                                    .h(px(62.))
                                    .flex_col()
                                    .items_start()
                                    .gap(px(2.))
                                    .when(selected, |b| b.bg(rgb(SELECTED)))
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .child(format!("{} · {}", item.name, item.path)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(rgb(MUTED))
                                            .child(item.domain.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(rgb(ACTIVE))
                                            .child(reason),
                                    )
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.navigate(Navigation::Cookie(item.clone()), window, cx)
                                    }))
                            }),
                    ),
            )
            .child(button("new-cookie").child("+ Add cookie").on_click(
                cx.listener(|view, _, window, cx| view.navigate(Navigation::Add, window, cx)),
            ));
        div()
            .key_context("Packet")
            .flex()
            .flex_col()
            .gap(px(10.))
            .on_action(cx.listener(|view, _: &SaveRequest, window, cx| view.save(window, cx)))
            .capture_action(cx.listener(|view, _: &Escape, window, cx| {
                cx.stop_propagation();
                view.navigate(Navigation::Close, window, cx);
            }))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => view.navigate(Navigation::Close, window, cx),
                    "n" if event.keystroke.modifiers.alt => {
                        view.navigate(Navigation::Add, window, cx)
                    }
                    "up" | "down" if view.filter.focus_handle(cx).is_focused(window) => {
                        let text = view.filter.read(cx).value().to_lowercase();
                        let items: Vec<_> = view
                            .items()
                            .into_iter()
                            .filter(|c| {
                                c.name.to_lowercase().contains(&text) || c.domain.contains(&text)
                            })
                            .collect();
                        let index = items.iter().position(|item| {
                            view.edit
                                .as_ref()
                                .is_some_and(|edit| edit.cookie.id == item.id)
                        });
                        let next = index.map_or(0, |i| {
                            if event.keystroke.key == "up" {
                                i.saturating_sub(1)
                            } else {
                                i + 1
                            }
                        });
                        if let Some(item) = items.get(next) {
                            view.navigate(Navigation::Cookie(item.clone()), window, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|view, _: &Enter, window, cx| {
                if view.filter.focus_handle(cx).is_focused(window)
                    && let Some(edit) = &view.edit
                {
                    edit.name.focus_handle(cx).focus(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        target
                            .url
                            .as_ref()
                            .map(|url| url.origin().ascii_serialization())
                            .unwrap_or_else(|| "No resolved request URL".into()),
                    )
                    .child(self.selector(cx)),
            )
            .child(
                div()
                    .flex()
                    .h(px(360.).min(window.viewport_size().height - px(258.)))
                    .child(rail)
                    .when_some(self.edit.as_ref(), |row, edit| {
                        row.child(self.form(edit, cx))
                    })
                    .when(self.edit.is_none(), |row| {
                        row.child(
                            div()
                                .p(px(24.))
                                .child("Enter a request URL to add a cookie."),
                        )
                    }),
            )
            .when_some(self.error, |panel, err| {
                panel.child(div().text_color(rgb(ERROR)).child(err))
            })
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .when(existing, |row| {
                        row.child(
                            button("delete-cookie")
                                .text_color(rgb(ERROR))
                                .child("Delete cookie")
                                .on_click(
                                    cx.listener(|view, _, window, cx| view.delete(window, cx)),
                                ),
                        )
                    })
                    .child(div().flex_1())
                    .child(button("cancel").child("Cancel").on_click(cx.listener(
                        |view, _, window, cx| view.navigate(Navigation::Close, window, cx),
                    )))
                    .when(self.edit.is_some(), |row| {
                        row.child(
                            primary("save-cookie")
                                .child("Save cookie")
                                .on_click(cx.listener(|view, _, window, cx| view.save(window, cx))),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_component::Root;
    use packet_core::Environment;

    #[gpui::test]
    fn browsing_another_jar_does_not_change_the_request_target(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
        });
        let mut page = None;
        let a = Environment::new("First");
        let b = Environment::new("Second");
        let url = Url::parse("http://localhost/").unwrap();
        let mut manager = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let shell = cx.new(|cx| {
                let mut shell = Shell::empty(false, cx);
                shell.library.environments = vec![a.clone(), b.clone()];
                shell.library.active_environment = Some(a.id);
                shell
            });
            let filter = cx.new(|cx| InputState::new(window, cx));
            let panel = cx.new(|cx| {
                let mut panel = Manager {
                    shell: shell.downgrade(),
                    jars: shell.read(cx).jars.clone(),
                    targets: [&a, &b]
                        .into_iter()
                        .map(|env| JarTarget {
                            id: Some(env.id),
                            name: env.name.clone(),
                            url: Some(url.clone()),
                        })
                        .collect(),
                    index: 0,
                    filter,
                    edit: None,
                    dirty: false,
                    error: None,
                };
                panel.navigate(Navigation::Target(1), window, cx);
                panel.navigate(Navigation::Add, window, cx);
                panel
            });
            manager = Some(panel.clone());
            page = Some(shell);
            Root::new(panel, window, cx)
        });
        cx.simulate_input("session");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("cookie-value");
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        });
        cx.update(|_, cx| {
            assert!(manager.unwrap().read(cx).error.is_none());
            let shell = page.unwrap();
            let shell = shell.read(cx);
            assert_eq!(shell.library.active_environment, Some(a.id));
            let jars = shell.jars.lock().unwrap();
            assert_eq!(jars.header(Some(b.id), &url), "session=cookie-value");
            assert!(jars.header(Some(a.id), &url).is_empty());
        });
    }
}
