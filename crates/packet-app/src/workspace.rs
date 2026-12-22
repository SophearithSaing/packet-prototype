use gpui::{
    Decorations, Entity, Focusable, FontFeatures, FontWeight, Window, div, prelude::*, px,
    relative, rgb,
};
use gpui_component::{
    TitleBar, h_resizable,
    input::{Editor, EditorState, GutterStyle, Input, InputState},
    resizable_panel, v_resizable,
};

use crate::theme::*;

pub struct Workspace {
    url: Entity<InputState>,
    body: Entity<EditorState>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url = cx.new(|cx| InputState::new(window, cx).placeholder("Enter request URL"));
        let body = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .soft_wrap(false)
        });
        url.focus_handle(cx).focus(window, cx);
        Self { url, body }
    }
}

fn bar(height: f32) -> gpui::Div {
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

fn pane(title: &'static str) -> gpui::Div {
    div().flex().flex_col().size_full().overflow_hidden().child(
        bar(48.)
            .text_color(rgb(ACTIVE))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title),
    )
}

fn editor(state: &Entity<EditorState>, label: &'static str) -> Editor {
    Editor::new(state)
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
        )
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let panes = if window.viewport_size().width < px(940.) {
            v_resizable("stack")
        } else {
            h_resizable("split")
        };
        let client_title = cfg!(target_os = "linux")
            && matches!(window.window_decorations(), Decorations::Client { .. });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAPER))
            .font_family(INTER)
            .text_size(px(14.))
            .text_color(rgb(TEXT))
            .when(client_title, |view| view.child(TitleBar::new()))
            .child(
                bar(56.).justify_between().child(signature()).child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(MUTED))
                        .child("No environment"),
                ),
            )
            .child(
                bar(82.).child(
                    div()
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(42.))
                        .px(px(16.))
                        .gap(px(14.))
                        .border_1()
                        .rounded(px(6.))
                        .border_color(rgb(0xc6cecb))
                        .font_family(MONO)
                        .child(
                            div()
                                .text_color(rgb(0x904b0c))
                                .font_weight(FontWeight::BOLD)
                                .child("POST"),
                        )
                        .child(div().h(px(22.)).w(px(1.)).bg(rgb(BORDER)))
                        .child(
                            Input::new(&self.url)
                                .aria_label("Request URL")
                                .appearance(false)
                                .bordered(false),
                        ),
                ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    panes
                        .child(
                            resizable_panel()
                                .child(pane("Body").child(editor(&self.body, "Request body"))),
                        )
                        .child(
                            resizable_panel().child(
                                pane("Response").child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_color(rgb(MUTED))
                                        .child("No response yet"),
                                ),
                            ),
                        ),
                ),
            )
            .child(
                bar(36.)
                    .bg(rgb(CANVAS))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(icon('\u{e312}'))
                    .child("Find in editor")
                    .child(if cfg!(target_os = "macos") {
                        "⌘ F"
                    } else {
                        "Ctrl F"
                    }),
            )
    }
}
