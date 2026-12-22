use gpui::{
    App, Decorations, Div, Entity, FocusHandle, FontWeight, KeyBinding, ScrollHandle, SharedString,
    Stateful, WeakEntity, Window, actions, div, prelude::*, px, rgb,
};
use gpui_component::{
    TitleBar, WindowExt,
    input::{Enter, Input, InputState},
};

use crate::{
    theme::*,
    workspace::{SharedClient, Workspace, bar, button, button_base, method_color},
};

actions!(packet, [NewRequest, NextRequest]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-n"
            } else {
                "ctrl-n"
            },
            NewRequest,
            Some("Packet"),
        ),
        KeyBinding::new("ctrl-tab", NextRequest, Some("Packet")),
    ]);
}

struct Draft {
    _changes: gpui::Subscription,
    name: SharedString,
    editor: Entity<Workspace>,
}

pub struct Shell {
    drafts: Vec<Draft>,
    active: usize,
    tabs: ScrollHandle,
    welcome: FocusHandle,
    client: SharedClient,
    demo: bool,
}

impl Shell {
    pub fn new(demo: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut shell = Self {
            drafts: Vec::new(),
            active: 0,
            tabs: ScrollHandle::new(),
            welcome: cx.focus_handle(),
            client: SharedClient::default(),
            demo,
        };
        if demo {
            shell.create("Preview order".into(), window, cx);
        } else {
            shell.welcome.focus(window, cx);
        }
        shell
    }

    fn create(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| Workspace::new(self.demo, self.client.clone(), window, cx));
        let changes = cx.observe(&editor, |_, _, cx| cx.notify());
        self.drafts.push(Draft {
            name,
            editor,
            _changes: changes,
        });
        self.select(self.drafts.len() - 1, window, cx);
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = index;
        self.tabs.scroll_to_item(index);
        self.drafts[index]
            .editor
            .update(cx, |editor, cx| editor.focus_url(window, cx));
        cx.notify();
    }

    fn new_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo {
            return;
        }
        let shell = cx.weak_entity();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Request name"));
        let form = cx.new(|_| CreateRequest {
            name: name.clone(),
            shell,
            error: None,
        });
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.title("New request").w(px(460.)).child(form.clone())
        });
        name.update(cx, |field, cx| field.focus(window, cx));
    }

    fn welcome(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .pb(px(54.))
            .child(mark(54.))
            .child(
                div()
                    .mt(px(16.))
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("No requests yet"),
            )
            .child(
                div()
                    .mt(px(6.))
                    .mb(px(24.))
                    .text_color(rgb(MUTED))
                    .child("Create a request to get started."),
            )
            .child(
                primary("first-request")
                    .track_focus(&self.welcome)
                    .child(icon('\u{e145}'))
                    .child("New request")
                    .child(if cfg!(target_os = "macos") {
                        "⌘ N"
                    } else {
                        "Ctrl N"
                    })
                    .on_click(cx.listener(|shell, _, window, cx| shell.new_request(window, cx))),
            )
    }

    fn request_tabs(&self, cx: &Context<Self>) -> Div {
        let tabs = div()
            .id("request-tabs")
            .flex()
            .h_full()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tabs)
            .children(self.drafts.iter().enumerate().map(|(index, draft)| {
                let method = draft.editor.read(cx).method;
                button(("request", index))
                    .h_full()
                    .rounded_none()
                    .px(px(20.))
                    .border_r_1()
                    .border_color(rgb(BORDER))
                    .when(index == self.active, |tab| {
                        tab.bg(rgb(PAPER)).border_t_2().border_color(rgb(FOCUS))
                    })
                    .child(
                        div()
                            .font_family(MONO)
                            .text_color(rgb(method_color(method)))
                            .text_size(px(12.))
                            .child(method.label()),
                    )
                    .child(div().max_w(px(240.)).truncate().child(draft.name.clone()))
                    .on_click(
                        cx.listener(move |shell, _, window, cx| shell.select(index, window, cx)),
                    )
            }));
        bar(44.)
            .pl_0()
            .bg(rgb(CANVAS))
            .child(tabs)
            .when(!self.demo, |bar| {
                bar.child(
                    button("new-request")
                        .aria_label("New request")
                        .child(icon('\u{e145}'))
                        .on_click(
                            cx.listener(|shell, _, window, cx| shell.new_request(window, cx)),
                        ),
                )
            })
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let client_title = cfg!(target_os = "linux")
            && matches!(window.window_decorations(), Decorations::Client { .. });
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .key_context("Packet")
            .on_action(
                cx.listener(|shell, _: &NewRequest, window, cx| shell.new_request(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &NextRequest, window, cx| {
                if shell.drafts.len() > 1 {
                    shell.select((shell.active + 1) % shell.drafts.len(), window, cx);
                }
            }))
            .bg(rgb(PAPER))
            .font_family(INTER)
            .text_size(px(14.))
            .text_color(rgb(INK))
            .when(client_title, |page| page.child(TitleBar::new()))
            .child(
                bar(56.).justify_between().child(signature()).child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(MUTED))
                        .child(if self.demo {
                            "Offline example"
                        } else {
                            "Session only  ·  Local HTTP"
                        }),
                ),
            );
        if let Some(draft) = self.drafts.get(self.active) {
            page.child(self.request_tabs(cx))
                .child(div().flex_1().min_h_0().child(draft.editor.clone()))
        } else {
            page.child(self.welcome(cx))
        }
    }
}

fn primary(id: &'static str) -> Stateful<Div> {
    button_base(id)
        .h(px(40.))
        .px(px(18.))
        .gap(px(12.))
        .bg(rgb(0x202829))
        .text_color(rgb(PAPER))
        .rounded(px(6.))
        .hover(|style| style.bg(rgb(0x354041)))
}

struct CreateRequest {
    name: Entity<InputState>,
    shell: WeakEntity<Shell>,
    error: Option<&'static str>,
}

impl CreateRequest {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let value = self.name.read(cx).value();
        let name = value.trim();
        self.error = if name.is_empty() {
            Some("Enter a request name.")
        } else if shell.read(cx).drafts.iter().any(|draft| draft.name == name) {
            Some("A request already uses that name.")
        } else {
            None
        };
        if self.error.is_some() {
            self.name.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        }
        window.close_dialog(cx);
        shell.update(cx, |shell, cx| {
            shell.create(name.to_owned().into(), window, cx)
        });
    }
}

impl Render for CreateRequest {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .capture_action(cx.listener(|form, _: &Enter, window, cx| {
                cx.stop_propagation();
                form.submit(window, cx);
            }))
            .child("Request name")
            .child(Input::new(&self.name).aria_label("Request name"))
            .when_some(self.error, |form, error| {
                form.child(div().text_color(rgb(ERROR)).child(error))
            })
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(MUTED))
                    .child("This POST request will stay open for this session."),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(12.))
                    .mt(px(8.))
                    .child(
                        button("cancel")
                            .child("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        primary("create")
                            .child("Create request")
                            .on_click(cx.listener(|form, _, window, cx| form.submit(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_component::Root;

    #[gpui::test]
    fn keyboard_can_create_and_switch_local_drafts(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            bind_keys(cx);
            crate::workspace::bind_keys(cx);
        });
        let mut shell = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let page = cx.new(|cx| Shell::new(false, window, cx));
            shell = Some(page.clone());
            Root::new(page, window, cx)
        });
        let shell = shell.unwrap();
        let new = if cfg!(target_os = "macos") {
            "cmd-n"
        } else {
            "ctrl-n"
        };
        for name in ["First", "Second"] {
            cx.simulate_keystrokes(new);
            cx.simulate_input(name);
            cx.simulate_keystrokes(if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "ctrl-enter"
            });
            cx.update(|_, cx| {
                let page = shell.read(cx);
                assert_eq!(page.drafts[page.active].name.as_ref(), name);
                assert!(page.client.get().is_none());
            });
        }
        cx.simulate_keystrokes("ctrl-tab");
        cx.update(|_, cx| assert_eq!(shell.read(cx).active, 0));
    }
}
