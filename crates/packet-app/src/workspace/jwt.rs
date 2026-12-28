use super::*;
use crate::shell::{ManageEnvironments, SetCollectionAuth};
use gpui::{ClipboardItem, Task};
use gpui_component::{Disableable, checkbox::Checkbox};
use packet_core::{Credential, Credentials, Jwt, JwtAlgorithm, Scheme, Target};
use packet_services::credentials::Vault;
use std::time::Duration;

#[cfg(test)]
mod tests;

pub(super) struct Panel {
    claims: Entity<EditorState>,
    pub(super) vim: Entity<vim::Vim>,
    _changes: Subscription,
    manual: bool,
    syntax: Option<String>,
    error: Option<&'static str>,
    preparing: Option<Task<()>>,
    token: Option<String>,
    reveal: Option<Task<()>>,
    copied: bool,
}

impl Panel {
    pub(super) fn clear_preview(&mut self) {
        // Cancelling the completion task prevents an older vault read from publishing.
        self.preparing = None;
        self.token = None;
        self.reveal = None;
        self.error = None;
        self.copied = false;
    }
}

impl Workspace {
    pub(super) fn jwt_open(&self) -> bool {
        self.table.page == fields::Page::Auth
            && self.fields.auth.scheme == Scheme::Jwt
            && self.jwt.is_some()
    }

    pub(super) fn open_jwt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.fields.auth.scheme != Scheme::Jwt {
            return;
        }
        if self.jwt.is_none() {
            let config = self.fields.auth.jwt.get_or_insert_with(|| Jwt {
                claims: String::new(),
                ..Default::default()
            });
            let claims = cx.new(|cx| {
                EditorState::new(w, cx)
                    .language("json")
                    .soft_wrap(true)
                    .default_value(config.claims.clone())
            });
            let changes = cx.subscribe(&claims, |view, editor, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(jwt) = view.fields.auth.jwt.as_mut()
                {
                    jwt.claims = editor.read(cx).value().to_string();
                    view.auth_changed(cx);
                }
            });
            self.jwt = Some(Panel {
                vim: vim::Vim::attach(&claims, cx),
                claims,
                _changes: changes,
                manual: false,
                syntax: None,
                error: None,
                preparing: None,
                token: None,
                reveal: None,
                copied: false,
            });
        }
        self.refresh_jwt(cx);
    }

    pub(super) fn refresh_jwt(&mut self, cx: &mut Context<Self>) {
        self.preview_with(Vault, cx);
    }

    fn preview_with(
        &mut self,
        credentials: impl Credentials + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if !self.jwt_open() {
            return;
        }
        let Some(panel) = self.jwt.as_mut() else {
            return;
        };
        panel.clear_preview();
        cx.notify();
        let Some(jwt) = self.fields.auth.jwt.as_ref() else {
            return;
        };
        let result = jwt.manual_expiration();
        panel.manual = matches!(result, Ok(true));
        panel.syntax = result.err().or_else(|| {
            Target {
                environment: self.environment.as_ref(),
                credentials: &Vault,
            }
            .check_jwt_claims(&self.fields.auth)
            .err()
            .map(str::to_owned)
        });
        if self.target_pending || self.demo {
            return;
        }
        if matches!(self.fields.auth.credential, Credential::Missing) {
            panel.error = Some("Choose a Secret variable or set a signing secret.");
            return;
        }
        if panel.syntax.is_some() {
            return;
        }
        let auth = self.fields.auth.clone();
        let environment = self.environment.clone();
        let delay = cx.background_executor().timer(Duration::from_millis(200));
        panel.preparing = Some(cx.spawn(async move |view, cx| {
            delay.await;
            let result = cx
                .background_spawn(async move {
                    Target {
                        environment: environment.as_ref(),
                        credentials: &credentials,
                    }
                    .jwt_signer(&auth)?
                    .sign()
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if let Some(panel) = &mut view.jwt {
                    panel.preparing = None;
                    match result {
                        Ok(token) => panel.token = Some(token),
                        Err(err) => panel.error = Some(err),
                    }
                    cx.notify();
                }
            });
        }));
    }

    fn reveal_jwt(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.jwt else { return };
        if panel.reveal.take().is_none() && panel.token.is_some() {
            let delay = cx.background_executor().timer(Duration::from_secs(10));
            panel.reveal = Some(cx.spawn(async move |view, cx| {
                delay.await;
                let _ = view.update(cx, |view, cx| {
                    if let Some(panel) = &mut view.jwt {
                        panel.reveal = None;
                        cx.notify();
                    }
                });
            }));
        }
        cx.notify();
    }

    fn copy_jwt(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.jwt
            && let Some(token) = &panel.token
        {
            cx.write_to_clipboard(ClipboardItem::new_string(token.clone()));
            panel.copied = true;
            cx.notify();
        }
    }

    fn format_claims(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &self.jwt
            && let Some(jwt) = &self.fields.auth.jwt
        {
            panel.claims.update(cx, |editor, cx| {
                if let Ok(text) = jwt.formatted() {
                    editor.replace_all(text, w, cx);
                }
                editor.focus(w, cx);
            });
        }
    }

    fn jwt_selectors(&self, jwt: &Jwt, cx: &Context<Self>) -> Div {
        let view = cx.weak_entity();
        let algorithm = jwt.algorithm;
        let algorithms = cx.weak_entity();
        let column = || div().flex_1().min_w_0().flex().flex_col().gap(px(8.));
        row()
            .gap(px(14.))
            .child(
                column().child(label("Auth type")).child(
                    Button::new("jwt-scheme")
                        .track_focus(&self.auth_panel.focus)
                        .label(Scheme::Jwt.label())
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for scheme in auth::SCHEMES {
                                let view = view.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(scheme.label())
                                        .checked(scheme == Scheme::Jwt)
                                        .on_click(move |_, w, cx| {
                                            let _ = view
                                                .update(cx, |v, cx| v.choose_scheme(scheme, w, cx));
                                        }),
                                );
                            }
                            menu
                        }),
                ),
            )
            .child(
                column().child(label("Signing algorithm")).child(
                    Button::new("algorithm")
                        .label(format!("{algorithm:?}"))
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for choice in JwtAlgorithm::ALL {
                                let view = algorithms.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(format!("{choice:?}"))
                                        .checked(choice == algorithm)
                                        .on_click(move |_, _, cx| {
                                            let _ = view.update(cx, |v, cx| {
                                                if let Some(jwt) = &mut v.fields.auth.jwt
                                                    && jwt.algorithm != choice
                                                {
                                                    jwt.algorithm = choice;
                                                    v.auth_changed(cx);
                                                }
                                            });
                                        }),
                                );
                            }
                            menu
                        }),
                ),
            )
    }

    fn expiration(&self, minutes: Option<u16>, manual: bool, cx: &Context<Self>) -> Div {
        if manual {
            return row()
                .child(label("Manual expiration"))
                .child(fine("Using exp from JWT payload"));
        }
        let view = cx.weak_entity();
        row()
            .child(
                Checkbox::new("expiration")
                    .label("Add expiration")
                    .checked(minutes.is_some())
                    .on_change(cx.listener(|v, checked: &bool, _, cx| {
                        if let Some(jwt) = &mut v.fields.auth.jwt {
                            jwt.minutes = checked.then_some(15);
                            v.auth_changed(cx);
                        }
                    })),
            )
            .when_some(minutes, |row, current| {
                row.child(
                    Button::new("lifetime")
                        .small()
                        .label(format!("{current} minutes"))
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for minutes in [5, 15, 30, 60] {
                                let view = view.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(format!("{minutes} minutes"))
                                        .checked(current == minutes)
                                        .on_click(move |_, _, cx| {
                                            let _ = view.update(cx, |v, cx| {
                                                if let Some(jwt) = &mut v.fields.auth.jwt {
                                                    jwt.minutes = Some(minutes);
                                                    v.auth_changed(cx);
                                                }
                                            });
                                        }),
                                );
                            }
                            menu
                        }),
                )
                .child(fine("From time of signing").ml_auto())
            })
    }

    fn generated_token(&self, panel: &Panel, cx: &Context<Self>) -> Div {
        let ready = panel.token.is_some();
        let revealed = panel.reveal.is_some();
        let status = if panel.copied {
            "Token copied"
        } else if ready {
            "Signed locally"
        } else if panel.preparing.is_some() {
            "Signing…"
        } else {
            ""
        };
        let text = match &panel.token {
            Some(token) if revealed => format!("Bearer {token}"),
            Some(_) => "Bearer ••••••••••••••••••••••••".into(),
            None => String::new(),
        };
        let reveal = if revealed {
            "Hide token"
        } else {
            "Reveal for 10 seconds"
        };
        let actions = row()
            .bg(rgb(CANVAS))
            .rounded(px(5.))
            .px(px(10.))
            .h(px(40.))
            .child(
                div()
                    .id("jwt-token")
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    .whitespace_nowrap()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .child(text),
            )
            .child(
                Button::new("jwt-reveal")
                    .small()
                    .ghost()
                    .disabled(!ready)
                    .accessibility_label(reveal)
                    .tooltip(reveal)
                    .child(icon(if revealed { '\u{e8f5}' } else { '\u{e8f4}' }))
                    .on_click(cx.listener(|v, _, _, cx| v.reveal_jwt(cx))),
            )
            .child(
                Button::new("jwt-copy")
                    .small()
                    .ghost()
                    .disabled(!ready)
                    .accessibility_label("Copy token")
                    .tooltip("Copy token")
                    .child(icon('\u{e14d}'))
                    .on_click(cx.listener(|v, _, _, cx| v.copy_jwt(cx))),
            );
        let note = "Packet signs a fresh Bearer token for each send. Anyone holding it can read the claims.";
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(BORDER))
            .pt(px(14.))
            .child(
                row()
                    .justify_between()
                    .child(label("Generated token"))
                    .child(fine(status).text_color(rgb(SUCCESS))),
            )
            .child(actions)
            .child(fine(note))
    }

    pub(super) fn jwt_pane(&self, panel: &Panel, cx: &Context<Self>) -> Div {
        let vim = self.current_vim().map(|v| v.read(cx));
        let jwt = self
            .fields
            .auth
            .jwt
            .as_ref()
            .expect("JWT editor has a configuration");
        let source = self.environment.as_ref().map_or_else(
            || "Resolved from the credential store".into(),
            |e| format!("Resolved from {}", e.name),
        );
        let form = div()
            .flex()
            .flex_col()
            .gap(px(9.))
            .px(px(20.))
            .py(px(14.))
            .text_size(px(13.))
            .child(self.jwt_selectors(jwt, cx))
            .child(
                row()
                    .justify_between()
                    .child(label("Signing secret"))
                    .child(
                        Button::new("jwt-manage")
                            .ghost()
                            .small()
                            .text_color(rgb(ACTIVE))
                            .label("Manage variables ›")
                            .on_click(|_, w, cx| {
                                w.dispatch_action(Box::new(ManageEnvironments), cx)
                            }),
                    ),
            )
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(self.choose_variable(cx)),
                    )
                    .when(!self.demo, |r| {
                        r.child(
                            Button::new("jwt-secret")
                                .label("Set secret…")
                                .on_click(cx.listener(|v, _, w, cx| v.direct_credential(w, cx))),
                        )
                    }),
            )
            .child(
                Checkbox::new("jwt-secret-base64")
                    .label("Secret is Base64 encoded")
                    .checked(jwt.secret_base64)
                    .on_change(cx.listener(|v, checked: &bool, _, cx| {
                        if let Some(jwt) = &mut v.fields.auth.jwt {
                            jwt.secret_base64 = *checked;
                            v.auth_changed(cx);
                        }
                    })),
            )
            .when_some(panel.error, |p, error| {
                p.child(fine(error).text_color(rgb(ERROR)))
            })
            .when(panel.token.is_some(), |p| {
                p.child(
                    row()
                        .text_color(rgb(SUCCESS))
                        .child(icon('\u{f0be}'))
                        .child(fine(source).text_color(rgb(SUCCESS))),
                )
            })
            .child(
                row()
                    .child(label("JWT payload"))
                    .child(fine("JSON"))
                    .when_some(vim, |r, v| r.child(v.badge()))
                    .child(
                        Button::new("jwt-format")
                            .small()
                            .ghost()
                            .ml_auto()
                            .label("Format")
                            .on_click(cx.listener(|v, _, w, cx| v.format_claims(w, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .h(px(156.))
                    .border_1()
                    .rounded(px(6.))
                    .overflow_hidden()
                    .border_color(rgb(if panel.syntax.is_some() {
                        ERROR
                    } else {
                        BORDER
                    }))
                    .id("jwt-claims")
                    .in_focus(|s| s.border_color(rgb(FOCUS)))
                    .on_action(cx.listener(|_, _: &gpui_component::input::Escape, w, cx| {
                        w.focus_next(cx);
                        cx.stop_propagation();
                    }))
                    .child(
                        code(&panel.claims, "JWT claims", false)
                            .when_some(vim, |body, v| v.decorate(body)),
                    ),
            )
            .when_some(
                vim.and_then(vim::Vim::message).or_else(|| {
                    panel
                        .syntax
                        .clone()
                        .map(|error| fine(error).text_color(rgb(ERROR)))
                }),
                |p, status| p.child(status),
            )
            .child(self.expiration(jwt.minutes, panel.manual, cx))
            .child(self.generated_token(panel, cx))
            .when(self.auth_panel.collection.is_some(), |p| {
                p.child(
                    Button::new("jwt-default")
                        .small()
                        .ghost()
                        .label("Use as collection default…")
                        .on_click(|_, w, cx| w.dispatch_action(Box::new(SetCollectionAuth), cx)),
                )
            });
        pane()
            .child(self.request_sections(cx))
            .child(
                div()
                    .id("jwt-settings")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(form),
            )
            .child(
                metadata()
                    .child(
                        row()
                            .child(icon('\u{e899}'))
                            .child("Applies to all payloads"),
                    )
                    .child("Signed per environment"),
            )
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(10.))
}
fn label(text: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text)
}
fn fine(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}
