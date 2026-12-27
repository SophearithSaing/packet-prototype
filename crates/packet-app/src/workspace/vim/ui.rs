use super::*;
use crate::shell::{ReviewTargets, ShowShortcuts};
use gpui::{canvas, fill, rgba};
use gpui_base::input::InputEditorStyle;
use gpui_component::Theme;

impl Vim {
    pub(crate) fn badge(&self) -> Stateful<Div> {
        let label = if let Some(prompt) = &self.prompt {
            if prompt.prefix == ':' {
                "COMMAND"
            } else {
                "SEARCH"
            }
        } else if self.insertion.is_some() {
            "INSERT"
        } else if let Some(v) = &self.visual {
            if v.lines { "V-LINE" } else { "VISUAL" }
        } else {
            "NORMAL"
        };
        div()
            .id("vim-mode")
            .role(Role::Status)
            .aria_label(format!("Vim {label}"))
            .a11y_synthetic_children(|tree| tree.parent_node().set_live(accesskit::Live::Polite))
            .font_family(MONO)
            .font_weight(FontWeight::SEMIBOLD)
            .flex_shrink_0()
            .text_size(px(12.))
            .px(px(8.))
            .py(px(2.))
            .bg(rgb(ACTIVE))
            .text_color(rgb(PAPER))
            .child(label)
    }

    pub(crate) fn message(&self) -> Option<Div> {
        if let Some(prompt) = &self.prompt {
            return Some(
                div()
                    .flex()
                    .items_center()
                    .font_family(MONO)
                    .text_color(rgb(INK))
                    .child(prompt.prefix.to_string())
                    .child(
                        Input::new(&prompt.input)
                            .appearance(false)
                            .bordered(false)
                            .aria_label(if prompt.prefix == ':' {
                                "Vim command"
                            } else {
                                "Find in buffer"
                            }),
                    ),
            );
        }
        if let Some(error) = self.error {
            return Some(div().text_color(rgb(ERROR)).child(error));
        }
        if !self.pending.is_empty() {
            return Some(
                div()
                    .font_family(MONO)
                    .text_color(rgb(ACTIVE))
                    .child(self.pending.clone()),
            );
        }
        None
    }

    pub(crate) fn position(&self, bar: Div, cx: &App) -> Div {
        if self.prompt.is_some() {
            return bar;
        }
        let t = self.editor.read(cx).text();
        let p = self.cursor(cx);
        let line = row(t, p);
        let column = t.slice(t.line_start_offset(line)..p).len_chars();
        bar.child(format!("Ln {}, Col {}", line + 1, column + 1))
    }

    pub(crate) fn decorate(&self, body: Div) -> Div {
        if self.insertion.is_some() || self.prompt.is_some() {
            return body;
        }
        let editor = self.editor.clone();
        let head = self.visual.as_ref().map(|v| v.head);
        body.relative().child(
            canvas(
                move |_, window, cx| {
                    if !editor.focus_handle(cx).is_focused(window) {
                        return None;
                    }
                    // Editor installs the theme during layout. Override only this
                    // editor's paint colors afterwards, before it draws the caret.
                    // The next ordinary render restores the native Insert caret.
                    editor.update(cx, |state, cx| {
                        let theme = Theme::global(cx);
                        let colors = &theme.highlight_theme.style;
                        state.set_editor_style(InputEditorStyle {
                            caret: gpui::transparent_black(),
                            foreground: theme.foreground,
                            muted_foreground: theme.muted_foreground,
                            background: colors.editor_background.unwrap_or(theme.background),
                            border: theme.border,
                            selection: theme.selection,
                            editor_active_line: colors.editor_active_line,
                            editor_gutter_background: colors.editor_gutter_background,
                            highlight_styles: theme.highlight_theme.clone(),
                            ..Default::default()
                        });
                    });
                    Some(editor)
                },
                move |_, editor, window, cx| {
                    let Some(editor) = editor else { return };
                    let e = editor.read(cx);
                    let t = e.text();
                    let p = head.unwrap_or_else(|| normal(t, e.cursor()));
                    let Some(mut bounds) = e.range_to_bounds(&(p..p)) else {
                        return;
                    };
                    bounds.size.width = e
                        .range_to_bounds(&(p..next(t, p)))
                        .filter(|cell| {
                            cell.size.height == bounds.size.height && cell.size.width > px(0.)
                        })
                        .map_or_else(
                            || Theme::global(cx).mono_font_size * 0.6,
                            |cell| cell.size.width,
                        );
                    bounds.origin.y += px(3.);
                    bounds.size.height -= px(6.);
                    window.paint_quad(fill(bounds, rgba(0x007e7677)));
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(crate) fn footer(&self, demo: bool, w: &Window, cx: &App) -> Div {
        let hints: &[(&str, &str)] = if self.prompt.is_some() {
            &[("Confirm", "Enter"), ("Cancel", "Esc")]
        } else if self.insertion.is_some() {
            &[("Normal", "Esc"), ("Indent", "Tab"), ("Leave editor", "F6")]
        } else if self.visual.is_some() {
            &[
                ("Copy", "y"),
                ("Cut", "d"),
                ("Change", "c"),
                ("Cancel", "Esc"),
            ]
        } else if !self.pending.is_empty() {
            &[("Cancel", "Esc"), ("Move", "h j k l"), ("Word", "w b e")]
        } else {
            &[
                ("Move", "h j k l"),
                ("Insert", "i"),
                ("Visual", "v"),
                ("Find", "/"),
                ("Command", ":"),
            ]
        };
        let cap = |key: String| {
            div()
                .bg(rgb(PAPER))
                .text_color(rgb(TEXT))
                .border_1()
                .border_color(rgb(BORDER))
                .rounded(px(3.))
                .px(px(5.))
                .child(key)
        };
        let mut footer = bar(36.)
            .bg(rgb(CANVAS))
            .text_size(px(12.))
            .text_color(rgb(MUTED))
            .gap(px(8.))
            .overflow_hidden()
            .child(icon('\u{e312}'))
            .child("Vim shortcuts")
            .child(cap(keys::hint(&ShowShortcuts, cx)));
        for &(label, keys) in hints {
            footer = footer
                .child(div().ml(px(10.)).child(label))
                .children(keys.split_whitespace().map(|key| cap(key.into())));
        }
        footer.when(w.viewport_size().width >= px(1050.), |bar| {
            bar.child(div().ml_auto().child("Switch payload"))
                .child(cap(if cfg!(target_os = "macos") {
                    "⌥ 1–9"
                } else {
                    "Alt 1–9"
                }
                .into()))
                .when(!demo && self.prompt.is_none(), |b| {
                    b.child("Send to multiple")
                        .child(cap(keys::hint(&ReviewTargets, cx)))
                })
        })
    }
}
