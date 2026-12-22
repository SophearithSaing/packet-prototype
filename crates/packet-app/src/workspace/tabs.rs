use gpui::{Context, Div, Entity, FontWeight, Window, div, prelude::*, px, rgb};
use gpui_component::input::{Enter, Escape, Input, InputState};

use super::{Workspace, bar, button};
use crate::theme::*;

pub(super) struct Rename {
    input: Entity<InputState>,
    error: Option<&'static str>,
}

impl Workspace {
    pub(super) fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.payloads[self.active].name.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        input.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        self.rename = Some(Rename { input, error: None });
        cx.notify();
    }

    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.rename.as_mut() else {
            return;
        };
        let value = edit.input.read(cx).value();
        let name = value.trim();
        edit.error = if name.is_empty() {
            Some("Enter a name.")
        } else if self
            .payloads
            .iter()
            .enumerate()
            .any(|(i, p)| i != self.active && p.name == name)
        {
            Some("Name already in use.")
        } else {
            None
        };
        if edit.error.is_some() {
            edit.input.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        }
        self.payloads[self.active].name = name.to_owned().into();
        self.select(self.active, window, cx);
    }

    pub(super) fn payload_tabs(&self, cx: &Context<Self>) -> Div {
        let row = bar(52.).gap(px(4.)).pl(px(12.)).text_size(px(13.));
        if let Some(edit) = &self.rename {
            return row
                .capture_action(cx.listener(|view, _: &Enter, window, cx| {
                    cx.stop_propagation();
                    view.save_name(window, cx);
                }))
                .capture_action(cx.listener(|view, _: &Escape, window, cx| {
                    cx.stop_propagation();
                    view.select(view.active, window, cx);
                }))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Input::new(&edit.input).aria_label("Payload name")),
                )
                .when_some(edit.error, |row, error| {
                    row.child(div().text_color(rgb(ERROR)).child(error))
                })
                .child(button("cancel-name").child("Cancel").on_click(
                    cx.listener(|view, _, window, cx| view.select(view.active, window, cx)),
                ))
                .child(
                    button("save-name")
                        .text_color(rgb(ACTIVE))
                        .bg(rgb(SELECTED))
                        .child("Save")
                        .on_click(cx.listener(|view, _, window, cx| view.save_name(window, cx))),
                );
        }
        let tabs = div()
            .id("payloads")
            .flex()
            .items_center()
            .gap(px(3.))
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll)
            .children(self.payloads.iter().enumerate().map(|(i, payload)| {
                button(("case", i))
                    .child(div().max_w(px(180.)).truncate().child(payload.name.clone()))
                    .when(self.active == i, |tab| {
                        tab.bg(rgb(SELECTED))
                            .text_color(rgb(ACTIVE))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |view, _, window, cx| view.select(i, window, cx)))
            }));
        row.child(tabs)
            .child(
                button("add")
                    .aria_label("New payload")
                    .child(icon('\u{e145}'))
                    .on_click(cx.listener(|view, _, window, cx| view.add(false, window, cx))),
            )
            .child(
                button("rename")
                    .aria_label("Rename payload")
                    .child(icon('\u{f097}'))
                    .on_click(cx.listener(|view, _, window, cx| view.begin_rename(window, cx))),
            )
            .child(div().ml_auto().child("JSON"))
    }
}
