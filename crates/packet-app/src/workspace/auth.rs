use super::*;
use crate::shell::{ManageEnvironments, SetCollectionAuth};
use gpui_component::WindowExt;
use packet_core::{Auth, Credential, Credentials, Scheme, Value};
use packet_services::credentials::Vault;

pub(super) const SCHEMES: [Scheme; 7] = [
    Scheme::Inherit,
    Scheme::None,
    Scheme::Bearer,
    Scheme::Basic,
    Scheme::HeaderKey,
    Scheme::QueryKey,
    Scheme::Jwt,
];

pub(super) struct Panel {
    pub collection: Option<String>,
    pub focus: gpui::FocusHandle,
    name: Entity<InputState>,
    previous_jwt: Option<Auth>,
    _change: Subscription,
}

impl Panel {
    pub fn new(auth: &Auth, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(auth.name.clone()));
        let change = cx.subscribe(&name, |view, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                view.fields.auth.name = input.read(cx).value().to_string();
                view.auth_changed(cx);
            }
        });
        Self {
            focus: cx.focus_handle(),
            collection: None,
            name,
            previous_jwt: None,
            _change: change,
        }
    }
}

impl Workspace {
    pub(super) fn auth_changed(&mut self, cx: &mut Context<Self>) {
        for case in &mut self.payloads {
            case.changed();
        }
        self.refresh_jwt(cx);
        self.edited(cx);
    }

    pub(super) fn choose_scheme(
        &mut self,
        scheme: Scheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fields.auth.scheme != scheme {
            if self.fields.auth.scheme == Scheme::Jwt {
                self.auth_panel.previous_jwt = Some(std::mem::take(&mut self.fields.auth));
                if let Some(panel) = &mut self.jwt {
                    panel.clear_preview();
                }
            }
            self.fields.auth = if scheme == Scheme::Jwt {
                self.auth_panel.previous_jwt.take().unwrap_or_else(|| Auth {
                    scheme,
                    jwt: Some(Default::default()),
                    ..Default::default()
                })
            } else {
                Auth {
                    scheme,
                    ..Default::default()
                }
            };
            self.open_jwt(window, cx);
            self.auth_panel
                .name
                .update(cx, |name, cx| name.set_value("", window, cx));
            self.auth_changed(cx);
        }
        self.auth_panel.focus.focus(window, cx);
    }

    pub(super) fn choose_variable(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let names = self
            .environment
            .iter()
            .flat_map(|env| &env.variables)
            .filter(|var| matches!(var.value, Value::Secret(_)))
            .map(|var| var.name.clone())
            .collect::<Vec<_>>();
        let label = match &self.fields.auth.credential {
            Credential::Variable(name) => format!("{{{{{name}}}}}"),
            Credential::Stored(map)
                if map
                    .contains_key(&self.environment.as_ref().map(|e| e.id).unwrap_or_default()) =>
            {
                "••••••••".into()
            }
            _ => "Choose secret variable".into(),
        };
        Button::new("variable")
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for name in &names {
                    let view = view.clone();
                    let key = name.clone();
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.fields.auth.credential = Credential::Variable(key.clone());
                            view.auth_changed(cx);
                        });
                    }));
                }
                menu.item(
                    PopupMenuItem::new("Manage variables…").on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(ManageEnvironments), cx)
                    }),
                )
            })
    }

    pub(super) fn direct_credential(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo || window.has_active_dialog(cx) {
            return;
        }
        let algorithm = self
            .fields
            .auth
            .jwt
            .as_ref()
            .map(|j| (j.algorithm, j.secret_base64));
        let field = if algorithm.is_some() {
            "Signing secret"
        } else {
            "Credential"
        };
        let value = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(field));
        let view = cx.weak_entity();
        let scope = self.environment.as_ref().map(|env| env.id);
        let label = self
            .environment
            .as_ref()
            .map(|env| env.name.clone())
            .unwrap_or_else(|| "No environment".into());
        let form = cx.new(|_| Direct {
            algorithm,
            value: value.clone(),
            view,
            scope,
            busy: false,
            error: None,
        });
        window.open_dialog(cx, move |dialog, _, cx| {
            dialog
                .title(format!("{field} · {label}"))
                .keyboard(!form.read(cx).busy)
                .overlay_closable(false)
                .close_button(!form.read(cx).busy)
                .child(form.clone())
        });
        value.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn auth_pane(&self, cx: &Context<Self>) -> Div {
        if let Some(panel) = &self.jwt
            && self.fields.auth.scheme == Scheme::Jwt
        {
            return self.jwt_pane(panel, cx);
        }
        let scheme = self.fields.auth.scheme;
        let inherited = self
            .auth_panel
            .collection
            .as_deref()
            .unwrap_or("No collection");
        let inherited_label = if self.inherited.scheme == Scheme::Inherit {
            "No auth"
        } else {
            self.inherited.scheme.label()
        };
        let options = div()
            .id("schemes")
            .track_focus(&self.auth_panel.focus)
            .tab_stop(true)
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(BORDER))
            .focus_visible(|s| s.border_color(rgb(FOCUS)))
            .on_key_down(
                cx.listener(move |view, event: &gpui::KeyDownEvent, window, cx| {
                    let offset = match event.keystroke.key.as_str() {
                        "up" | "left" => SCHEMES.len() - 1,
                        "down" | "right" => 1,
                        _ => return,
                    };
                    let i = SCHEMES.iter().position(|s| *s == scheme).unwrap();
                    view.choose_scheme(SCHEMES[(i + offset) % SCHEMES.len()], window, cx);
                    cx.stop_propagation();
                }),
            )
            .children(SCHEMES.into_iter().enumerate().map(|(i, option)| {
                button(("scheme", i))
                    .w_full()
                    .h(px(38.))
                    .justify_start()
                    .rounded_none()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .when(option == scheme, |item| {
                        item.bg(rgb(SELECTED)).text_color(rgb(ACTIVE))
                    })
                    .child(if option == scheme { "◉" } else { "○" })
                    .child(option.label())
                    .when(option == Scheme::Inherit, |row| {
                        row.child(
                            div()
                                .ml_auto()
                                .truncate()
                                .child(format!("{inherited} · {inherited_label}")),
                        )
                    })
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.choose_scheme(option, window, cx)
                    }))
            }));
        let panel = div()
            .id("auth-settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Authentication"),
                    )
                    .child(options)
                    .when(
                        matches!(scheme, Scheme::Basic | Scheme::HeaderKey | Scheme::QueryKey),
                        |panel| {
                            let label = if scheme == Scheme::Basic {
                                "Username"
                            } else {
                                "API key name"
                            };
                            panel
                                .child(label)
                                .child(Input::new(&self.auth_panel.name).aria_label(label))
                        },
                    )
                    .when(!matches!(scheme, Scheme::Inherit | Scheme::None), |panel| {
                        panel
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(if scheme == Scheme::Basic {
                                        "Password"
                                    } else {
                                        "Token or key"
                                    })
                                    .child(
                                        button("manage")
                                            .text_color(rgb(ACTIVE))
                                            .child("Manage variables ›")
                                            .on_click(|_, window, cx| {
                                                window.dispatch_action(
                                                    Box::new(ManageEnvironments),
                                                    cx,
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(self.choose_variable(cx))
                                    .when(!self.demo, |row| {
                                        row.child(
                                            button("credential").child("Set credential…").on_click(
                                                cx.listener(|view, _, window, cx| {
                                                    view.direct_credential(window, cx)
                                                }),
                                            ),
                                        )
                                    }),
                            )
                    })
                    .when_some(self.effective_auth().header(), |panel, name| {
                        panel.child(
                            div()
                                .bg(rgb(CANVAS))
                                .p(px(12.))
                                .font_family(MONO)
                                .text_size(px(13.))
                                .child(format!(
                                    "{name}: {}••••••••",
                                    match self.effective_auth().scheme {
                                        Scheme::Bearer | Scheme::Jwt => "Bearer ",
                                        Scheme::Basic => "Basic ",
                                        _ => "",
                                    }
                                )),
                        )
                    })
                    .when(self.effective_auth().scheme == Scheme::QueryKey, |panel| {
                        panel.child(
                            div()
                                .text_color(rgb(ERROR))
                                .child("Query credentials can appear in server logs."),
                        )
                    })
                    .when(
                        self.auth_panel.collection.is_some() && scheme != Scheme::Inherit,
                        |panel| {
                            panel.child(
                                button("default-auth")
                                    .child("Use as collection default…")
                                    .on_click(|_, window, cx| {
                                        window.dispatch_action(Box::new(SetCollectionAuth), cx)
                                    }),
                            )
                        },
                    ),
            );
        pane()
            .child(self.request_sections(cx))
            .child(panel)
            .child(metadata().child("Applies to all payloads"))
    }
}

struct Direct {
    algorithm: Option<(packet_core::JwtAlgorithm, bool)>,
    value: Entity<InputState>,
    scope: Option<Id>,
    view: gpui::WeakEntity<Workspace>,
    busy: bool,
    error: Option<&'static str>,
}

impl Direct {
    fn store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let secret = self.value.read(cx).value().to_string();
        if let Some((algorithm, base64)) = self.algorithm
            && let Err(error) = algorithm.validate_key(&secret, base64)
        {
            self.error = Some(error);
            cx.notify();
            return;
        }
        let id = Id::new_v4();
        let scope = self.scope;
        self.busy = true;
        cx.notify();
        let write = cx.background_spawn(async move { Vault.write(scope, id, &secret) });
        cx.spawn_in(window, async move |form, cx| {
            let result = write.await;
            let _ = form.update_in(cx, |form, window, cx| {
                form.busy = false;
                if let Err(error) = result {
                    form.error = Some(error);
                    cx.notify();
                    return;
                }
                let _ = form.view.update(cx, |view, cx| {
                    let mut map = match &view.fields.auth.credential {
                        Credential::Stored(map) => map.clone(),
                        _ => Default::default(),
                    };
                    map.insert(scope.unwrap_or_default(), id);
                    view.fields.auth.credential = Credential::Stored(map);
                    view.auth_changed(cx);
                });
                window.close_dialog(cx);
            });
        })
        .detach();
    }
}

impl Render for Direct {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .capture_action(
                cx.listener(|form, _: &gpui_component::input::Enter, window, cx| {
                    cx.stop_propagation();
                    form.store(window, cx);
                }),
            )
            .child(
                Input::new(&self.value)
                    .aria_label(if self.algorithm.is_some() {
                        "Signing secret"
                    } else {
                        "Credential"
                    })
                    .disabled(self.busy),
            )
            .child("Stored for this environment only. Save the request to keep the reference.")
            .when_some(self.error, |panel, err| {
                panel.child(div().text_color(rgb(ERROR)).child(err))
            })
            .child(
                button("store")
                    .bg(rgb(SELECTED))
                    .child(if self.busy {
                        "Saving…"
                    } else {
                        "Store credential"
                    })
                    .on_click(cx.listener(|form, _, window, cx| form.store(window, cx))),
            )
    }
}
