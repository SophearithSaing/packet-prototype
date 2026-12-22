use gpui::{Context, Div, Entity, FontWeight, Window, div, prelude::*, px, rgb};
use gpui_component::input::{Enter, Escape, Input, InputState};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};
use packet_core::Format;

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
        self.edited(cx);
        self.select(self.active, window, cx);
    }

    pub(super) fn move_case(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self
            .active
            .checked_add_signed(step)
            .filter(|&i| i < self.payloads.len())
        {
            self.payloads.swap(self.active, index);
            self.edited(cx);
            self.select(index, window, cx);
        }
    }

    pub(super) fn delete_case(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.payloads.len() <= 1 {
            return;
        }
        let case = &self.payloads[self.active];
        let id = case.id;
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &format!("Delete “{}”?", case.name),
            Some("The payload, its edits and its response will be removed."),
            &["Cancel", "Delete"],
            cx,
        );
        cx.spawn_in(window, async move |view, cx| {
            if answer.await == Ok(1) {
                let _ = view.update_in(cx, |view, window, cx| {
                    if view.payloads.len() > 1 && view.payloads[view.active].id == id {
                        view.payloads.remove(view.active);
                        view.edited(cx);
                        view.select(view.active.min(view.payloads.len() - 1), window, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let index = self.active;
        let count = self.payloads.len();
        Button::new("case-menu")
            .ghost()
            .small()
            .label("•••")
            .tooltip("Payload actions")
            .dropdown_menu(move |mut menu, _, _| {
                for (label, enabled) in [
                    ("Duplicate", true),
                    ("Rename", true),
                    ("Move left", index > 0),
                    ("Move right", index + 1 < count),
                    ("Delete", count > 1),
                ] {
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(label).disabled(!enabled).on_click(
                        move |_, window, cx| {
                            let _ = view.update(cx, |view, cx| match label {
                                "Duplicate" => view.add(true, window, cx),
                                "Rename" => view.begin_rename(window, cx),
                                "Move left" => view.move_case(-1, window, cx),
                                "Move right" => view.move_case(1, window, cx),
                                "Delete" => view.delete_case(window, cx),
                                _ => unreachable!(),
                            });
                        },
                    ));
                }
                menu
            })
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
            .track_focus(&self.tab_focus)
            .focus_visible(|style| style.border_b_2().border_color(rgb(FOCUS)))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if let Some(index) = super::tab_index(event, view.active, view.payloads.len()) {
                    view.select(index, window, cx);
                    view.tab_focus.focus(window, cx);
                } else if event.keystroke.key == "enter" {
                    view.select(view.active, window, cx);
                } else {
                    return;
                }
                cx.stop_propagation();
            }))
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
        let view = cx.weak_entity();
        let json = self.payloads[self.active].format == Format::Json;
        row.child(tabs)
            .child(
                button("add")
                    .aria_label("New payload")
                    .child(icon('\u{e145}'))
                    .on_click(cx.listener(|view, _, window, cx| view.add(false, window, cx))),
            )
            .child(
                div().ml_auto().child(
                    Button::new("format-menu")
                        .ghost()
                        .small()
                        .label(if json { "JSON" } else { "Text" })
                        .dropdown_caret(true)
                        .dropdown_menu(move |mut menu, _, _| {
                            for (label, format) in [("JSON", Format::Json), ("Text", Format::Text)]
                            {
                                let view = view.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(label)
                                        .checked(json == (format == Format::Json))
                                        .on_click(move |_, _, cx| {
                                            let _ = view.update(cx, |view, cx| {
                                                if view.payloads[view.active].format != format {
                                                    view.payloads[view.active]
                                                        .set_format(format, cx);
                                                    view.edited(cx);
                                                }
                                            });
                                        }),
                                );
                            }
                            menu
                        }),
                ),
            )
            .child(self.menu(cx))
    }
}
