use super::*;
use packet_core::{CaptureRule, CaptureSource, Value};

pub(super) struct Panel {
    pub field: Entity<InputState>,
    destination: gpui::FocusHandle,
    source: CaptureSource,
}

impl Panel {
    pub fn new(
        rule: Option<&CaptureRule>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(rule.map(|r| r.field.clone()).unwrap_or_default())
                .placeholder("JSON path or header name")
        });
        cx.subscribe(&field, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                view.sync_capture(cx);
            }
        })
        .detach();
        Self {
            field,
            destination: cx.focus_handle(),
            source: rule.map(|r| r.source).unwrap_or_default(),
        }
    }
}

impl Workspace {
    pub(crate) fn focus_capture(&self, window: &mut Window, cx: &mut App) {
        self.capture.destination.focus(window, cx);
    }

    fn sync_capture(&mut self, cx: &mut Context<Self>) {
        let (name, secret) = self
            .fields
            .capture
            .as_ref()
            .map(|r| (r.variable.clone(), r.secret))
            .unwrap_or_default();
        self.capture_variable(name, secret, cx);
    }

    pub(crate) fn capture_variable(
        &mut self,
        variable: String,
        secret: bool,
        cx: &mut Context<Self>,
    ) {
        let field = self.capture.field.read(cx).value().trim().to_string();
        let rule = (!field.is_empty() || !variable.is_empty()).then_some(CaptureRule {
            source: self.capture.source,
            field,
            variable,
            secret,
        });
        if self.fields.capture != rule {
            self.fields.capture = rule;
            self.edited(cx);
        }
    }

    fn capture_source(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let current = self.capture.source;
        Button::new("capture-source")
            .w(px(144.))
            .h(px(38.))
            .label(if current == CaptureSource::Json {
                "JSON body"
            } else {
                "Header"
            })
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (label, source) in [
                    ("JSON body", CaptureSource::Json),
                    ("Header", CaptureSource::Header),
                ] {
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(current == source)
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |view, cx| {
                                    view.capture.source = source;
                                    view.sync_capture(cx);
                                    view.capture.field.focus_handle(cx).focus(window, cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn capture_destination(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let choices = self
            .environment
            .iter()
            .flat_map(|e| &e.variables)
            .map(|v| (v.name.clone(), matches!(v.value, Value::Secret(_))))
            .collect::<Vec<_>>();
        let current = self
            .fields
            .capture
            .as_ref()
            .filter(|r| !r.variable.is_empty());
        let name = current.map(|r| r.variable.clone()).unwrap_or_default();
        let kind = |secret| if secret { "Secret" } else { "Text" };
        let label = current.map_or_else(
            || "Choose a variable".into(),
            |r| format!("{}, {}", r.variable, kind(r.secret)),
        );
        Button::new("capture-variable")
            .track_focus(&self.capture.destination)
            .w_full()
            .h(px(38.))
            .accessibility_label(format!("Environment variable: {label}"))
            .when(current.is_none(), |b| {
                b.child(
                    div()
                        .flex_1()
                        .text_color(rgb(MUTED))
                        .child("Choose a variable"),
                )
            })
            .when_some(current, |b, r| {
                b.when(r.secret, |b| b.child(icon('\u{e899}')))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO)
                            .child(r.variable.clone()),
                    )
                    .child(
                        div()
                            .text_color(rgb(MUTED))
                            .text_size(px(12.))
                            .child(kind(r.secret)),
                    )
            })
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (key, secret) in &choices {
                    let view = view.clone();
                    let selected = *key == name;
                    let (key, secret) = (key.clone(), *secret);
                    menu = menu.item(
                        PopupMenuItem::new(format!("{key} · {}", kind(secret)))
                            .checked(selected)
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |v, cx| {
                                    v.capture_variable(key.clone(), secret, cx)
                                });
                            }),
                    );
                }
                let view = view.clone();
                if !name.is_empty() {
                    menu = menu.item(PopupMenuItem::new("Clear selection").on_click(
                        move |_, _, cx| {
                            let _ = view
                                .update(cx, |v, cx| v.capture_variable(String::new(), false, cx));
                        },
                    ));
                }
                menu.item(
                    PopupMenuItem::new("Manage environments…").on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(crate::shell::ManageEnvironments), cx);
                    }),
                )
            })
    }

    pub(super) fn captures_pane(&self, cx: &Context<Self>) -> Div {
        let label = |text| {
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(INK))
                .child(text)
        };
        let group = || div().flex().flex_col().gap(px(8.));
        let error = self
            .fields
            .capture
            .as_ref()
            .and_then(|rule| rule.destination(self.environment.as_ref()).err());
        let json = self.capture.source == CaptureSource::Json;
        let field = Input::new(&self.capture.field)
            .h(px(38.))
            .aria_label(if json {
                "JSON path"
            } else {
                "Response header name"
            });
        let source = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(self.capture_source(cx))
            .child(div().flex_1().min_w_0().font_family(MONO).child(field));
        let destination = div()
            .flex()
            .items_center()
            .justify_between()
            .child(label("Environment variable"))
            .when(!self.demo, |row| {
                row.child(
                    button("new-capture-variable")
                        .text_color(rgb(ACTIVE))
                        .child(icon('\u{e145}'))
                        .child("New variable")
                        .on_click(|_, w, cx| {
                            w.dispatch_action(Box::new(crate::shell::NewCaptureVariable), cx)
                        }),
                )
            });
        let note = if let Some(error) = error {
            Some((ERROR, error))
        } else if self.fields.capture != self.saved_capture {
            Some((
                MUTED,
                "Save the request to apply this change to all payloads.",
            ))
        } else if self.fields.capture.is_none() {
            Some((
                MUTED,
                if json {
                    "Use a path like data.access_token or items[0].id. A successful 2xx response updates the selected variable."
                } else {
                    "Enter a header name like X-Order-Id. A successful 2xx response must contain exactly one matching header."
                },
            ))
        } else {
            None
        };
        let form = group()
            .gap(px(24.))
            .child(group().child(label("Response field")).child(source))
            .child(
                group()
                    .child(destination)
                    .child(self.capture_destination(cx)),
            )
            .when_some(note, |form, (color, text)| {
                form.child(div().text_size(px(13.)).text_color(rgb(color)).child(text))
            });
        pane().child(self.request_sections(cx)).child(
            div()
                .id("captures")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(24.))
                .child(form),
        )
    }
}
