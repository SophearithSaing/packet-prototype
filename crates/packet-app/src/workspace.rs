mod send;
mod tabs;

use std::{cell::OnceCell, rc::Rc};

use gpui::{
    Action, App, Div, Entity, Focusable, FontFeatures, FontWeight, KeyBinding, Role, ScrollHandle,
    Stateful, Subscription, Window, actions, div, prelude::*, px, relative, rgb,
};
use gpui_component::{
    h_resizable,
    input::{Editor, EditorState, GutterStyle, Input, InputEvent, InputState},
    resizable_panel, v_resizable,
};

use crate::{demo, payload::Payload, theme::*};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_core::{Case, Format, Id, Method, Request};
use packet_services::LocalClient;

actions!(
    packet,
    [FocusUrl, DuplicatePayload, RenamePayload, SendRequest]
);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(no_json)]
struct SelectPayload(usize);

pub fn bind_keys(cx: &mut App) {
    let scope = Some("Workspace");
    cx.bind_keys([
        KeyBinding::new("f2", RenamePayload, Some("Body")),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "ctrl-enter"
            },
            SendRequest,
            scope,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-l"
            } else {
                "ctrl-l"
            },
            FocusUrl,
            scope,
        ),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-d"
            } else {
                "ctrl-d"
            },
            DuplicatePayload,
            Some("Body"),
        ),
    ]);
    let keys = [
        "alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6", "alt-7", "alt-8", "alt-9",
    ];
    cx.bind_keys(
        keys.into_iter()
            .enumerate()
            .map(|(i, key)| KeyBinding::new(key, SelectPayload(i), scope)),
    );
}

pub type SharedClient = Rc<OnceCell<Result<LocalClient, &'static str>>>;

pub struct Workspace {
    pub method: Method,
    pub revision: u64,
    url: Entity<InputState>,
    _url_changes: Subscription,
    pub(super) payloads: Vec<Payload>,
    active: usize,
    tab_scroll: ScrollHandle,
    rename: Option<tabs::Rename>,
    demo: bool,
    client: SharedClient,
    next_run: u64,
}

impl Workspace {
    pub fn restore(
        demo: bool,
        request: &Request,
        client: SharedClient,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://localhost:8080/")
                .default_value(if demo { demo::URL } else { &request.url }.to_owned())
        });
        let changes = cx.subscribe(&url, |workspace, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                for payload in &mut workspace.payloads {
                    payload.changed();
                }
                workspace.edited(cx);
            }
        });
        let payloads = if demo {
            demo::cases(window, cx)
        } else {
            request
                .cases
                .iter()
                .cloned()
                .map(|case| Payload::restore(case, window, cx))
                .collect()
        };
        let active = if demo {
            1
        } else {
            payloads
                .iter()
                .position(|case| case.id == request.selected)
                .unwrap_or(0)
        };
        let tab_scroll = ScrollHandle::new();
        tab_scroll.scroll_to_item(active);
        url.focus_handle(cx).focus(window, cx);
        Self {
            method: request.method,
            revision: 0,
            url,
            _url_changes: changes,
            payloads,
            active,
            tab_scroll,
            rename: None,
            demo,
            client,
            next_run: 0,
        }
    }

    pub fn snapshot(&self, cx: &App) -> Request {
        Request {
            method: self.method,
            url: self.url.read(cx).value().to_string(),
            selected: self.payloads[self.active].id,
            cases: self
                .payloads
                .iter()
                .map(|case| Case {
                    id: case.id,
                    name: case.name.to_string(),
                    format: case.format,
                    body: case.body.read(cx).value().to_string(),
                })
                .collect(),
        }
    }

    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        cx.notify();
    }

    fn method_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let current = self.method;
        Button::new("method")
            .ghost()
            .small()
            .label(current.label())
            .text_color(rgb(method_color(current)))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for method in Method::ALL {
                    let view = view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(method.label())
                            .checked(method == current)
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |workspace, cx| {
                                    if workspace.method != method {
                                        workspace.method = method;
                                        for payload in &mut workspace.payloads {
                                            payload.changed();
                                        }
                                        workspace.edited(cx);
                                    }
                                });
                            }),
                    );
                }
                menu
            })
    }

    pub fn focus_url(&self, window: &mut Window, cx: &mut App) {
        self.url.focus_handle(cx).focus(window, cx);
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(payload) = self.payloads.get(index) {
            self.rename = None;
            self.active = index;
            self.tab_scroll.scroll_to_item(index);
            payload.body.focus_handle(cx).focus(window, cx);
            cx.notify();
        }
    }

    fn add(&mut self, duplicate: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.is_some() {
            return;
        }
        let next = self.payloads.len();
        let text = if duplicate {
            self.payloads[self.active].body.read(cx).value().to_string()
        } else {
            String::new()
        };
        let mut number = next + 1;
        let name = loop {
            let candidate = format!("Case {number}");
            if !self.payloads.iter().any(|p| p.name == candidate) {
                break candidate;
            }
            number += 1;
        };
        let format = if duplicate {
            self.payloads[self.active].format
        } else {
            Format::Json
        };
        self.payloads.push(Payload::restore(
            Case {
                id: Id::new_v4(),
                name,
                body: text,
                format,
            },
            window,
            cx,
        ));
        self.edited(cx);
        self.select(next, window, cx);
    }

    fn body_pane(&self, cx: &Context<Self>) -> Div {
        let case = &self.payloads[self.active];
        let status = if case.format == Format::Text {
            div().child("Plain text")
        } else if let Some(error) = &case.error {
            div().text_color(rgb(ERROR)).child(error.clone())
        } else if case.body.read(cx).text().len() == 0 {
            div().child("Empty body")
        } else {
            div().text_color(rgb(SUCCESS)).child("Valid JSON")
        };
        pane()
            .key_context("Body")
            .on_action(
                cx.listener(|view, _: &RenamePayload, window, cx| view.begin_rename(window, cx)),
            )
            .on_action(
                cx.listener(|view, _: &DuplicatePayload, window, cx| view.add(true, window, cx)),
            )
            .child(bar(48.).child(heading("Body")))
            .child(self.payload_tabs(cx))
            .child(code(&case.body, "Request body", false))
            .child(metadata().child(status).when(
                case.format == Format::Json && case.error.is_none(),
                |row| {
                    row.child(
                        button("format")
                            .child(icon('\u{ead3}'))
                            .child("Format")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.payloads[view.active].body.update(cx, |body, cx| {
                                    if let Ok(json) =
                                        serde_json::from_str::<serde_json::Value>(&body.value())
                                    {
                                        body.replace_all(format!("{json:#}"), window, cx);
                                    }
                                    body.focus(window, cx);
                                })
                            })),
                    )
                },
            ))
    }

    fn response_pane(&self, cx: &Context<Self>) -> Div {
        let header = bar(48.).child(div().font_weight(FontWeight::SEMIBOLD).child("Response"));
        let case = &self.payloads[self.active];
        if case.pending.is_some() || case.notice.is_some() || case.response.is_none() {
            let message = if case.pending.is_some() {
                "Sending…"
            } else {
                case.notice.unwrap_or("No response yet")
            };
            return pane().child(header).child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(20.))
                    .text_color(rgb(if case.notice.is_some() { ERROR } else { MUTED }))
                    .child(message),
            );
        }
        let response = case.response.as_ref().unwrap();
        let success = response.status.starts_with('2');
        pane()
            .child(
                header
                    .child(
                        div()
                            .rounded(px(4.))
                            .px(px(9.))
                            .py(px(4.))
                            .text_size(px(12.))
                            .bg(rgb(if success { 0xe2f4e5 } else { 0xffede9 }))
                            .text_color(rgb(if success { SUCCESS } else { ERROR }))
                            .child(response.status.clone()),
                    )
                    .when(response.previous, |bar| {
                        bar.child(div().text_size(px(12.)).child("Previous"))
                    })
                    .child(
                        div()
                            .ml_auto()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child(format!(
                                "{} ms  ·  {} B",
                                response.elapsed_ms, response.bytes
                            )),
                    ),
            )
            .child(bar(52.).child(heading("Body")))
            .child(code(&response.body, "Response body", true))
            .child(
                metadata().child(response.media_type.clone()).child(
                    button("wrap")
                        .child(icon('\u{e25b}'))
                        .child("Wrap lines")
                        .when(response.wrap, |button| {
                            button.bg(rgb(SELECTED)).text_color(rgb(ACTIVE))
                        })
                        .on_click(cx.listener(|view, _, window, cx| {
                            if let Some(result) = &mut view.payloads[view.active].response {
                                result.wrap = !result.wrap;
                                result.body.update(cx, |editor, cx| {
                                    editor.set_soft_wrap(result.wrap, window, cx)
                                });
                                cx.notify();
                            }
                        })),
                ),
            )
    }
}

pub(crate) fn method_color(method: Method) -> u32 {
    match method {
        Method::Get => SUCCESS,
        Method::Delete => ERROR,
        Method::Patch | Method::Put => 0x2b5476,
        _ => 0x904b0c,
    }
}

pub(crate) fn button(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    button_base(id).hover(|style| style.bg(rgb(0xebeeed)))
}

pub(crate) fn button_base(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .focusable()
        .tab_stop(true)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .gap(px(6.))
        .text_size(px(13.))
        .px(px(10.))
        .h(px(30.))
        .rounded(px(4.))
        .cursor_pointer()
        .focus_visible(|style| style.border_2().border_color(rgb(FOCUS)))
}

pub(crate) fn bar(height: f32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(height))
        .px(px(20.))
        .gap(px(12.))
        .border_b_1()
        .border_color(rgb(BORDER))
}

fn pane() -> Div {
    div().flex().flex_col().size_full().overflow_hidden()
}

fn heading(title: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .h_full()
        .border_b_2()
        .border_color(rgb(FOCUS))
        .text_color(rgb(ACTIVE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

fn metadata() -> Div {
    bar(39.)
        .border_b_0()
        .border_t_1()
        .justify_between()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
}

fn code(state: &Entity<EditorState>, label: &'static str, readonly: bool) -> Div {
    div().flex_1().min_h_0().overflow_hidden().child(
        Editor::new(state)
            .readonly(readonly)
            .aria_label(label)
            .appearance(false)
            .bordered(false)
            .h(relative(1.))
            .font_features(FontFeatures::disable_ligatures())
            .line_height(px(25.))
            .gutter_style(
                GutterStyle::default()
                    .with_gap(px(24.))
                    .with_line_number_font_size(px(12.))
                    .with_line_number_color(rgb(MUTED).into()),
            ),
    )
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panes = if window.viewport_size().width < px(940.) {
            v_resizable("stack")
        } else {
            h_resizable("split")
        };
        div()
            .key_context("Workspace")
            .on_action(cx.listener(|view, _: &SendRequest, window, cx| view.send(window, cx)))
            .capture_action(cx.listener(
                |view, action: &gpui_component::input::Enter, window, cx| {
                    if view.rename.is_none() && action.secondary && !action.shift {
                        cx.stop_propagation();
                        view.send(window, cx);
                    }
                },
            ))
            .on_action(cx.listener(|view, action: &SelectPayload, window, cx| {
                view.select(action.0, window, cx)
            }))
            .on_action(cx.listener(|view, _: &FocusUrl, window, cx| {
                view.url.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAPER))
            .font_family(INTER)
            .text_size(px(14.))
            .text_color(rgb(TEXT))
            .child(
                bar(82.)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .h(px(42.))
                            .px(px(16.))
                            .gap(px(14.))
                            .border_1()
                            .rounded(px(6.))
                            .border_color(rgb(0xc6cecb))
                            .font_family(MONO)
                            .child(self.method_menu(cx))
                            .child(div().h(px(22.)).w(px(1.)).bg(rgb(BORDER)))
                            .child(
                                Input::new(&self.url)
                                    .aria_label("Request URL")
                                    .appearance(false)
                                    .bordered(false),
                            ),
                    )
                    .when(!self.demo, |bar| {
                        let pending = self.payloads[self.active].pending.is_some();
                        bar.child(
                            button_base("send")
                                .h(px(42.))
                                .px(px(20.))
                                .rounded(px(6.))
                                .gap(px(12.))
                                .bg(rgb(0x202829))
                                .text_color(rgb(PAPER))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(14.))
                                .hover(|style| style.bg(rgb(0x354041)))
                                .child(if pending { "Cancel" } else { "Send" })
                                .when(!pending, |button| {
                                    button.child(if cfg!(target_os = "macos") {
                                        "⌘ ↵"
                                    } else {
                                        "Ctrl ↵"
                                    })
                                })
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if pending {
                                        view.cancel(cx);
                                    } else {
                                        view.send(window, cx);
                                    }
                                })),
                        )
                    }),
            )
            .child(
                div().flex_1().min_h_0().child(
                    panes
                        .child(resizable_panel().child(self.body_pane(cx)))
                        .child(resizable_panel().child(self.response_pane(cx))),
                ),
            )
            .child(
                bar(36.)
                    .bg(rgb(CANVAS))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(icon('\u{e312}'))
                    .child("Switch payload")
                    .child(if cfg!(target_os = "macos") {
                        "⌥ 1–9"
                    } else {
                        "Alt 1–9"
                    })
                    .child(div().ml_auto().child("Duplicate payload"))
                    .child(if cfg!(target_os = "macos") {
                        "⌘ D"
                    } else {
                        "Ctrl D"
                    })
                    .child("Find in editor")
                    .child(if cfg!(target_os = "macos") {
                        "⌘ F"
                    } else {
                        "Ctrl F"
                    }),
            )
    }
}

#[cfg(test)]
mod tests;
