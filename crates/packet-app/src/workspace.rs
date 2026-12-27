mod auth;
mod captures;
mod fields;
mod jwt;
pub(crate) mod response;
mod send;
mod tabs;
pub(crate) mod vim;
pub use response::Response;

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

use crate::shell::keys;
use crate::{demo, payload::Payload, theme::*};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_core::{Case, Format, Id, Method, Request};
use packet_services::{HttpClient, cookies::SharedJars};

actions!(
    packet,
    [FocusUrl, DuplicatePayload, RenamePayload, SendRequest]
);

#[derive(Clone, PartialEq, Debug, Action)]
#[action(no_json)]
struct SelectPayload(usize);

pub fn bind_keys(cx: &mut App) {
    fields::bind_keys(cx);
    response::bind_keys(cx);
    let scope = Some("Workspace");
    cx.bind_keys([
        KeyBinding::new("f2", RenamePayload, Some("Body")),
        KeyBinding::new(keys::SEND, SendRequest, scope),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-l"
            } else {
                "ctrl-l"
            },
            FocusUrl,
            Some("Workspace || Packet"),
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

pub type SharedClient = Rc<OnceCell<Result<HttpClient, &'static str>>>;

pub struct Workspace {
    pub source: Option<(gpui::WeakEntity<crate::shell::Shell>, Id)>,
    saved_capture: Option<packet_core::CaptureRule>,
    capture: captures::Panel,
    preferences: packet_core::Preferences,
    pub history: Option<(packet_services::history::History, String)>,
    pub history_warning: Option<String>,
    history_error: Option<&'static str>,
    auth_panel: auth::Panel,
    jwt: Option<jwt::Panel>,
    table: fields::Table,
    environment: Option<packet_core::Environment>,
    target_pending: bool,
    reference_error: Option<&'static str>,
    inherited: packet_core::Auth,
    jars: SharedJars,
    fields: packet_core::Fields,
    tab_focus: gpui::FocusHandle,
    response_focus: gpui::FocusHandle,
    expanded: bool,
    stacked: bool,
    pub method: Method,
    pub revision: u64,
    url: Entity<InputState>,
    _url_changes: Subscription,
    _vim_keys: Subscription,
    pub(super) payloads: Vec<Payload>,
    active: usize,
    tab_scroll: ScrollHandle,
    rename: Option<tabs::Rename>,
    demo: bool,
    client: SharedClient,
    next_run: u64,
}

impl Workspace {
    pub fn address(&self, cx: &App) -> String {
        self.url.read(cx).value().to_string()
    }

    pub fn cookies_changed(&mut self, scope: Option<Id>, cx: &mut Context<Self>) {
        if !self.fields.omit_cookies && self.preferences.network.send_cookies {
            for case in &mut self.payloads {
                if scope == self.environment.as_ref().map(|env| env.id) {
                    if let Some(reply) = &mut case.response {
                        reply.previous = true;
                    }
                    case.pending = None;
                } else if let Some(reply) = case.inactive.get_mut(&scope) {
                    reply.previous = true;
                }
            }
        }
        cx.notify();
    }

    pub fn inherits_auth(&self) -> bool {
        self.fields.auth.scheme == packet_core::Scheme::Inherit
    }

    pub fn inherited_auth(&self) -> packet_core::Auth {
        self.inherited.clone()
    }

    pub fn set_target_pending(
        &mut self,
        pending: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.target_pending = pending;
        self.refresh_jwt(cx);
        if pending {
            for case in &mut self.payloads {
                if let Some(response) = &mut case.response {
                    response.remask(window, cx);
                }
                if case.pending.as_ref().is_some_and(|run| !run.dispatched) {
                    case.pending = None;
                    case.notice = Some("Cancelled · The server may have received this request.");
                }
            }
        }
        cx.notify();
    }

    pub fn configure(
        &mut self,
        previous: &packet_core::Library,
        library: &packet_core::Library,
        parent: Option<Id>,
        jars: &SharedJars,
        cx: &mut Context<Self>,
    ) {
        self.jars = jars.clone();
        self.saved_capture = self
            .source
            .as_ref()
            .and_then(|(_, id)| library.get(*id))
            .and_then(packet_core::Entry::request)
            .and_then(|r| r.fields.capture.clone());
        self.preferences = library.preferences.clone();
        self.auth_panel.collection = library.collection(parent).map(|e| e.name.clone());
        let environment = library.environment().cloned();
        let inherited = library
            .collection(parent)
            .and_then(|e| library.collection_auth.get(&e.id))
            .cloned()
            .unwrap_or_default();
        let before = self.environment.as_ref().map(|env| env.id);
        let after = library.active_environment;
        let auth_changed = self.inherited != inherited && self.inherits_auth();
        for case in &mut self.payloads {
            if auth_changed {
                case.changed();
                case.pending = None;
            }
            if before != after {
                case.notice = None;
                if let Some(result) = case.response.take() {
                    case.inactive.insert(before, result);
                }
                self.expanded = false;
            } else if self.environment != environment {
                case.notice = None;
                if let Some(result) = &mut case.response {
                    result.previous = true;
                }
            }
            case.inactive.retain(|scope, result| {
                let Some(id) = scope else { return true };
                let Some(env) = library.environments.iter().find(|e| e.id == *id) else {
                    return false;
                };
                if !previous.environments.contains(env) {
                    result.previous = true;
                }
                true
            });
            if before != after {
                case.response = case.inactive.remove(&after);
            }
        }
        let changed = self.environment != environment;
        self.environment = environment;
        self.inherited = inherited;
        if changed || auth_changed {
            self.refresh_jwt(cx);
        }
        self.check_references(cx);
        cx.notify();
    }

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
        let mut fields = request.fields.clone();
        fields.sync_url(&url.read(cx).value());
        let changes = cx.subscribe_in(
            &url,
            window,
            |workspace, input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    workspace.fields.sync_url(&input.read(cx).value());
                    workspace.table.reset(&workspace.fields, window, cx);
                    for payload in &mut workspace.payloads {
                        payload.changed();
                    }
                    workspace.edited(cx);
                }
            },
        );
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
            source: None,
            saved_capture: request.fields.capture.clone(),
            capture: captures::Panel::new(request.fields.capture.as_ref(), window, cx),
            history: None,
            preferences: Default::default(),
            history_warning: request
                .needs_target_check
                .then(|| "Check the target and restore any omitted values before sending.".into()),
            history_error: None,
            auth_panel: auth::Panel::new(&request.fields.auth, window, cx),
            jwt: None,
            table: fields::Table::new(cx),
            environment: None,
            target_pending: false,
            reference_error: None,
            inherited: packet_core::Auth::default(),
            jars: SharedJars::default(),
            fields,
            tab_focus: cx.focus_handle(),
            response_focus: cx.focus_handle(),
            expanded: false,
            stacked: false,
            method: request.method,
            revision: 0,
            url,
            _url_changes: changes,
            _vim_keys: Self::listen_vim(cx),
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
            needs_target_check: self.history_warning.is_some(),
            fields: self.fields.clone(),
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

    pub(crate) fn send_snapshot(&self, cx: &App) -> packet_core::Check<Request> {
        let request = self.snapshot(cx);
        if self.saved_capture != request.fields.capture {
            return Err("Save your Captures changes before sending.");
        }
        Ok(request)
    }

    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.check_references(cx);
        cx.notify();
    }

    fn check_references(&mut self, cx: &App) {
        if !self.demo
            && let Some(case) = self.payloads.get(self.active)
        {
            // The open JWT editor shows key and claims errors next to their fields.
            let no_auth = packet_core::Auth::default();
            self.reference_error = self
                .target()
                .check_references(
                    &self.url.read(cx).value(),
                    &self.fields,
                    if self.jwt_open() {
                        &no_auth
                    } else {
                        self.effective_auth()
                    },
                    &case.body.read(cx).value(),
                )
                .err();
        }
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

    pub fn select_url(&self, window: &mut Window, cx: &mut App) {
        self.url.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub fn focus_groups(&self, window: &Window, cx: &App) -> Vec<gpui::FocusHandle> {
        let mut groups = vec![self.url.focus_handle(cx)];
        let case = &self.payloads[self.active];
        if !self.expanded {
            groups.push(match self.table.page {
                _ if self.vim_origin(window, cx).is_some() => window.focused(cx).unwrap(),
                fields::Page::Body => case.body.focus_handle(cx),
                fields::Page::Auth => self.auth_panel.focus.clone(),
                fields::Page::Captures => self.capture.field.focus_handle(cx),
                _ => self.table.focus(cx),
            });
        }
        if let Some(result) = &case.response
            && case.pending.is_none()
            && case.notice.is_none()
        {
            groups.push(result.body.focus_handle(cx));
        } else {
            groups.push(self.response_focus.clone());
        }
        groups
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(payload) = self.payloads.get(index) {
            self.expanded = false;
            self.table.page = fields::Page::Body;
            if let Some(panel) = &mut self.jwt {
                panel.clear_preview();
            }
            self.rename = None;
            self.active = index;
            self.tab_scroll.scroll_to_item(index);
            payload.body.focus_handle(cx).focus(window, cx);
            self.check_references(cx);
            cx.notify();
        }
    }

    pub(crate) fn duplicate_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.is_none() {
            self.add(true, window, cx);
            self.begin_rename(window, cx);
        }
    }

    pub(crate) fn payload_name(&self) -> &str {
        &self.payloads[self.active].name
    }

    pub(crate) fn payload_id(&self) -> Id {
        self.payloads[self.active].id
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
        if self.table.page == fields::Page::Captures {
            return self.captures_pane(cx);
        }
        if self.table.page == fields::Page::Auth {
            return self.auth_pane(cx);
        }
        if self.table.page != fields::Page::Body {
            return self.fields_pane(cx);
        }
        let case = &self.payloads[self.active];
        let vim = self.current_vim().map(|v| v.read(cx));
        let status = if matches!(case.format, Format::Form | Format::Multipart) {
            div().child("One name=value per line")
        } else if case.format == Format::Text {
            div().child("Plain text")
        } else if let Some(error) = &case.error {
            let offset = error.offset;
            div().child(
                button("json-error")
                    .px_0()
                    .text_color(rgb(ERROR))
                    .child(error.label.clone())
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.payloads[view.active].body.update(cx, |body, cx| {
                            body.set_selected_range(offset..offset, cx);
                            body.focus(window, cx);
                        })
                    })),
            )
        } else if case.body.read(cx).text().len() == 0 {
            div().child("Empty body")
        } else {
            div().text_color(rgb(SUCCESS)).child("Valid JSON")
        };
        pane()
            .key_context("Body")
            .on_action(
                cx.listener(|view, _: &gpui_component::input::Escape, window, cx| {
                    view.tab_focus.focus(window, cx);
                }),
            )
            .on_action(
                cx.listener(|view, _: &RenamePayload, window, cx| view.begin_rename(window, cx)),
            )
            .on_action(
                cx.listener(|view, _: &DuplicatePayload, window, cx| view.add(true, window, cx)),
            )
            .child(self.request_sections(cx))
            .child(self.payload_tabs(cx))
            .child(
                code(&case.body, "Request body", false).when_some(vim, |body, v| v.decorate(body)),
            )
            .child(
                metadata()
                    .when_some(vim, |bar, v| bar.child(v.badge()))
                    .child(
                        vim.and_then(vim::Vim::message)
                            .unwrap_or(status)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .when_some(vim, |bar, v| v.position(bar, cx))
                    .when(case.format == Format::Json && case.error.is_none(), |row| {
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
                    }),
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

pub(crate) fn tab_index(event: &gpui::KeyDownEvent, active: usize, count: usize) -> Option<usize> {
    match event.keystroke.key.as_str() {
        "home" => Some(0),
        "end" => Some(count - 1),
        "left" => Some(active.saturating_sub(1)),
        "right" => Some((active + 1).min(count - 1)),
        _ => None,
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

fn metadata() -> Div {
    bar(39.)
        .border_b_0()
        .border_t_1()
        .justify_between()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
}

pub(crate) fn code(state: &Entity<EditorState>, label: &'static str, readonly: bool) -> Div {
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
        let panes = if self.stacked || window.viewport_size().width < px(940.) {
            v_resizable("stack")
        } else {
            h_resizable("split")
        };
        div()
            .key_context("Workspace")
            .on_action(cx.listener(|view, action: &fields::Section, window, cx| {
                view.section(action.0, window, cx)
            }))
            .on_action(cx.listener(Self::inspect))
            .on_action(cx.listener(|view, _: &response::CancelSend, _, cx| view.cancel(cx)))
            .on_action(cx.listener(|view, _: &SendRequest, window, cx| view.send(window, cx)))
            .capture_action(cx.listener(
                |view, action: &gpui_component::input::Enter, window, cx| {
                    if view.rename.is_none() && action.secondary {
                        cx.stop_propagation();
                        let pressed = if action.shift {
                            keys::REVIEW
                        } else {
                            keys::SEND
                        };
                        let [send, review] = keys::chords(&view.preferences);
                        if pressed == send {
                            view.send(window, cx);
                        } else if pressed == review && !view.demo {
                            window.dispatch_action(Box::new(crate::shell::ReviewTargets), cx);
                        }
                    }
                },
            ))
            .on_action(cx.listener(|view, action: &SelectPayload, window, cx| {
                view.select(action.0, window, cx)
            }))
            .on_action(cx.listener(|view, _: &FocusUrl, window, cx| {
                view.select_url(window, cx);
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
                    .when(window.viewport_size().width >= px(940.), |bar| {
                        bar.child(
                            button("layout")
                                .child(if self.stacked { "Split" } else { "Stack" })
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.stacked = !view.stacked;
                                    view.expanded = false;
                                    cx.notify();
                                })),
                        )
                    })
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
                            button("multiple")
                                .h(px(42.))
                                .border_1()
                                .border_color(rgb(0xc6cecb))
                                .aria_label("Send to multiple environments")
                                .child(icon('\u{e53b}'))
                                .when(window.viewport_size().width >= px(840.), |button| {
                                    button.child("Send to multiple…")
                                })
                                .on_click(|_, window, cx| {
                                    window
                                        .dispatch_action(Box::new(crate::shell::ReviewTargets), cx)
                                }),
                        )
                        .child(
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
                                .child(if self.target_pending {
                                    "Updating target…"
                                } else if pending {
                                    "Cancel"
                                } else {
                                    "Send"
                                })
                                .when(!pending && !self.target_pending, |button| {
                                    button.child(keys::hint(&SendRequest, cx))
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
            .when_some(self.history_error, |view, error| {
                view.child(bar(34.).text_color(rgb(ERROR)).child(error))
            })
            .when_some(self.history_warning.clone(), |view, warning| {
                view.child(
                    bar(46.)
                        .bg(rgb(0xfff2d9))
                        .text_color(rgb(0x884400))
                        .text_size(px(12.))
                        .child(div().flex_1().min_w_0().child(warning))
                        .child(button("verify").child("Verify target…").on_click(
                            cx.listener(|view, _, window, cx| view.verify_history(window, cx)),
                        )),
                )
            })
            .when_some(self.reference_error, |view, message| {
                view.child(
                    bar(36.)
                        .bg(rgb(0xffede9))
                        .text_color(rgb(ERROR))
                        .text_size(px(13.))
                        .child(div().flex_1().truncate().child(message))
                        .child(
                            button("repair-variables")
                                .child("Manage environments…")
                                .on_click(|_, window, cx| {
                                    window.dispatch_action(
                                        Box::new(crate::shell::ManageEnvironments),
                                        cx,
                                    )
                                }),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .when(self.expanded, |area| area.child(self.response_pane(cx)))
                    .when(!self.expanded, |area| {
                        area.child(
                            panes
                                .child(resizable_panel().child(self.body_pane(cx)))
                                .child(resizable_panel().child(self.response_pane(cx))),
                        )
                    }),
            )
            .child(if self.vim_origin(window, cx).is_some() {
                self.current_vim()
                    .unwrap()
                    .read(cx)
                    .footer(self.demo, window, cx)
            } else if self.table.page == fields::Page::Captures {
                bar(36.)
                    .bg(rgb(CANVAS))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(icon('\u{e312}'))
                    .child("Shortcuts")
                    .child(keys::hint(&crate::shell::ShowShortcuts, cx))
                    .child(div().ml_auto().child("Save request"))
                    .child(keys::hint(&crate::shell::SaveRequest, cx))
                    .child("Switch pane")
                    .child("F6")
                    .when(
                        !self.demo && window.viewport_size().width >= px(760.),
                        |row| {
                            row.child("Send to multiple environments")
                                .child(keys::hint(&crate::shell::ReviewTargets, cx))
                        },
                    )
            } else {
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
                    .child(keys::hint(&DuplicatePayload, cx))
                    .when(!self.demo, |bar| {
                        bar.child("Send to multiple")
                            .child(keys::hint(&crate::shell::ReviewTargets, cx))
                    })
            })
    }
}

#[cfg(test)]
mod tests;
