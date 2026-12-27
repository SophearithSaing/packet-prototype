use super::*;
use gpui::ClipboardItem;
use packet_services::Reply;

actions!(packet, [CancelSend]);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tab {
    Body,
    Headers,
    Cookies,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    Tab(Tab),
    Pretty,
    Reveal,
    Wrap,
    Copy,
    Find,
    Expand,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(no_json)]
pub(crate) struct Inspect(pub Command);

pub(super) fn bind_keys(cx: &mut App) {
    let scope = Some("Workspace || Results");
    cx.bind_keys([KeyBinding::new("alt-escape", CancelSend, Some("Workspace"))]);
    cx.bind_keys(
        [
            ("alt-b", Command::Tab(Tab::Body)),
            ("alt-h", Command::Tab(Tab::Headers)),
            ("alt-c", Command::Tab(Tab::Cookies)),
            ("alt-p", Command::Pretty),
            ("alt-w", Command::Wrap),
            ("alt-f", Command::Find),
            ("alt-x", Command::Expand),
            (
                if cfg!(target_os = "macos") {
                    "cmd-shift-c"
                } else {
                    "ctrl-shift-c"
                },
                Command::Copy,
            ),
        ]
        .map(|(key, command)| KeyBinding::new(key, Inspect(command), scope)),
    );
}

pub struct Response {
    pub(crate) reply: Reply,
    pub body: Entity<EditorState>,
    pub previous: bool,
    tab: Tab,
    pretty: Option<String>,
    show_pretty: bool,
    revealed: bool,
    wrap: bool,
}

fn pretty_json(reply: &Reply) -> Option<String> {
    let text = reply.text()?;
    if !reply.media_type.ends_with("json") {
        return None;
    }
    let json = serde_json::from_str::<serde_json::Value>(text).ok()?;
    // Deep indentation can turn a small response into a very large preview.
    let mut output = vec![0; (text.len().saturating_mul(8) + 256).min(2 * 1024 * 1024)];
    let mut writer = std::io::Cursor::new(output.as_mut_slice());
    serde_json::to_writer_pretty(&mut writer, &json).ok()?;
    let len = writer.position() as usize;
    output.truncate(len);
    String::from_utf8(output).ok()
}

fn sensitive(name: &str) -> bool {
    packet_core::sensitive(name)
        || matches!(name, "location" | "content-location" | "link" | "refresh")
}

impl Response {
    pub(crate) fn history_content(
        &self,
        header: Div,
        request: bool,
        control: impl Fn(&'static str, Command) -> Stateful<Div>,
    ) -> Div {
        let tools = bar(42.)
            .px(px(8.))
            .gap(px(2.))
            .children(
                [
                    ("Body", Tab::Body),
                    ("Headers", Tab::Headers),
                    ("Cookies", Tab::Cookies),
                ]
                .into_iter()
                .filter(|(_, tab)| !request || *tab != Tab::Cookies)
                .map(|(name, tab)| {
                    control(name, Command::Tab(tab))
                        .child(name)
                        .when(self.tab == tab, |b| {
                            b.text_color(rgb(ACTIVE))
                                .border_b_2()
                                .border_color(rgb(FOCUS))
                        })
                }),
            )
            .child(div().flex_1())
            .child(
                control("find", Command::Find)
                    .aria_label("Find")
                    .child(icon('\u{ef7a}')),
            )
            .child(
                control("copy", Command::Copy)
                    .aria_label("Copy")
                    .child(icon('\u{e14d}')),
            );
        pane()
            .child(header)
            .child(tools)
            .child(code(&self.body, "History preview", true))
            .child(metadata().child(self.reply.media_type.clone()))
    }
    pub(crate) fn remask(&mut self, window: &mut Window, cx: &mut App) {
        if self.revealed {
            self.revealed = false;
            self.refresh(window, cx);
        }
    }

    pub fn new(reply: Reply, previous: bool, window: &mut Window, cx: &mut App) -> Self {
        let pretty = pretty_json(&reply);
        let text = pretty
            .as_deref()
            .or_else(|| reply.text())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                format!(
                    "Binary response · {} bytes · Preview unavailable",
                    reply.data.len()
                )
            });
        let json = pretty.is_some();
        let body = Self::editor(text, json, false, window, cx);
        Self {
            reply,
            body,
            previous,
            pretty,
            show_pretty: json,
            tab: Tab::Body,
            revealed: false,
            wrap: false,
        }
    }

    fn editor(
        text: String,
        json: bool,
        wrap: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<EditorState> {
        cx.new(|cx| {
            EditorState::new(window, cx)
                .language(if json { "json" } else { "plaintext" })
                .searchable(true)
                .replaceable(false)
                .soft_wrap(wrap)
                .default_value(text)
        })
    }

    fn fields(&self) -> String {
        let mut lines = Vec::new();
        for (name, value) in &self.reply.headers {
            if self.tab == Tab::Cookies && name != "set-cookie" {
                continue;
            }
            let value = if !self.revealed && sensitive(name) {
                if name == "set-cookie"
                    && let Some((key, _)) = value.split_once('=')
                {
                    format!("{key}=••••")
                } else {
                    "••••".to_owned()
                }
            } else {
                value.clone()
            };
            lines.push(if self.tab == Tab::Cookies {
                value
            } else {
                format!("{name}: {value}")
            });
        }
        lines.join("\n")
    }

    fn original(&self) -> Option<String> {
        match self.tab {
            Tab::Body => self.reply.text().map(str::to_owned),
            _ => Some(self.fields()).filter(|text| !text.is_empty()),
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut App) {
        let json = self.tab == Tab::Body && self.show_pretty;
        let text = if json {
            self.pretty.clone()
        } else {
            self.original()
        };
        let text = text.unwrap_or_else(|| match self.tab {
            Tab::Body => format!(
                "Binary response · {} bytes · Preview unavailable",
                self.reply.data.len()
            ),
            Tab::Headers => "No response headers".into(),
            Tab::Cookies => "No cookies received".into(),
        });
        self.body = Self::editor(text, json, self.wrap, window, cx);
    }

    pub(crate) fn apply(&mut self, command: Command, window: &mut Window, cx: &mut App) {
        match command {
            Command::Tab(tab) => {
                if self.tab != tab {
                    self.tab = tab;
                    self.revealed = false;
                    self.refresh(window, cx);
                }
            }
            Command::Pretty if self.tab == Tab::Body && self.pretty.is_some() => {
                self.show_pretty = !self.show_pretty;
                self.refresh(window, cx);
            }
            Command::Pretty => return,
            Command::Reveal => {
                self.revealed = !self.revealed;
                self.refresh(window, cx);
            }
            Command::Wrap => {
                self.wrap = !self.wrap;
                self.body
                    .update(cx, |editor, cx| editor.set_soft_wrap(self.wrap, window, cx));
            }
            Command::Find => {
                self.body
                    .update(cx, |editor, cx| editor.open_search(false, cx));
                return;
            }
            Command::Copy => {
                if let Some(text) = self.original() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                return;
            }
            Command::Expand => {}
        }
        self.body.focus_handle(cx).focus(window, cx);
    }
}

impl Workspace {
    pub(super) fn inspect(
        &mut self,
        action: &Inspect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let case = &mut self.payloads[self.active];
        if case.pending.is_some() || case.notice.is_some() {
            return;
        }
        let Some(response) = &mut case.response else {
            return;
        };
        if action.0 == Command::Expand {
            self.expanded = !self.expanded;
        }
        response.apply(action.0, window, cx);
        cx.notify();
    }

    pub(super) fn response_pane(&self, cx: &Context<Self>) -> Div {
        let header = bar(48.)
            .gap(px(8.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Response"));
        let case = &self.payloads[self.active];
        let Some(response) = case
            .response
            .as_ref()
            .filter(|_| case.pending.is_none() && case.notice.is_none())
        else {
            let message = if case.pending.is_some() {
                "Sending…"
            } else {
                case.notice.unwrap_or("No response yet")
            };
            return pane()
                .track_focus(&self.response_focus)
                .focus_visible(|style| style.border_1().border_color(rgb(FOCUS)))
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .px(px(20.))
                        .text_color(rgb(if case.notice.is_some() { ERROR } else { MUTED }))
                        .child(message)
                        .when(case.pending.is_none() && !self.demo, |area| {
                            area.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTED))
                                    .child(format!("{} to send", keys::hint(&SendRequest, cx))),
                            )
                        }),
                );
        };
        let reply = &response.reply;
        let success = reply.status.starts_with('2');
        let control = |id: &'static str, command| {
            button(id).px(px(5.)).on_click(
                cx.listener(move |view, _, window, cx| view.inspect(&Inspect(command), window, cx)),
            )
        };
        let header = header
            .child(
                div()
                    .rounded(px(4.))
                    .px(px(9.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .bg(rgb(if success { 0xe2f4e5 } else { 0xffede9 }))
                    .text_color(rgb(if success { SUCCESS } else { ERROR }))
                    .child(reply.status.clone()),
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
                    .child(format!("{} ms  ·  {} B", reply.elapsed_ms, reply.bytes())),
            )
            .child(
                control("expand", Command::Expand)
                    .aria_label("Toggle expanded response")
                    .child(icon('\u{f1ce}')),
            );
        response.content(header, false, control)
    }
}

impl Response {
    pub(crate) fn content(
        &self,
        header: Div,
        compact: bool,
        control: impl Fn(&'static str, Command) -> Stateful<Div>,
    ) -> Div {
        let response = self;
        let reply = &self.reply;
        let tools = bar(if compact { 44. } else { 52. })
            .gap(px(4.))
            .px(px(12.))
            .children(
                [
                    ("Body", Tab::Body, 0),
                    ("Headers", Tab::Headers, reply.headers.len()),
                    ("Cookies", Tab::Cookies, reply.cookies().count()),
                ]
                .into_iter()
                .map(|(label, tab, count)| {
                    control(label, Command::Tab(tab))
                        .h_full()
                        .rounded_none()
                        .when(tab == response.tab, |b| {
                            b.text_color(rgb(ACTIVE))
                                .border_b_2()
                                .border_color(rgb(FOCUS))
                        })
                        .child(label)
                        .when(count > 0, |b| {
                            b.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(MUTED))
                                    .child(count.to_string()),
                            )
                        })
                }),
            )
            .child(div().flex_1())
            .when(
                response.tab == Tab::Body && response.pretty.is_some(),
                |row| {
                    row.child(
                        control("pretty", Command::Pretty)
                            .aria_label("Toggle pretty or raw response")
                            .child(if response.show_pretty {
                                "Pretty"
                            } else {
                                "Raw"
                            })
                            .when(!compact, |button| button.child(icon('\u{e5cf}'))),
                    )
                },
            )
            .when(
                response.tab != Tab::Body && reply.headers.iter().any(|(name, _)| sensitive(name)),
                |row| {
                    row.child(
                        control("reveal", Command::Reveal).child(if response.revealed {
                            "Hide"
                        } else {
                            "Reveal"
                        }),
                    )
                },
            )
            .child(
                control("find", Command::Find)
                    .aria_label("Find in response")
                    .child(icon('\u{ef7a}')),
            )
            .when(
                !compact && (response.tab != Tab::Body || reply.text().is_some()),
                |row| {
                    row.child(
                        control("copy", Command::Copy)
                            .aria_label("Copy response")
                            .child(icon('\u{e14d}')),
                    )
                },
            );
        pane()
            .child(header)
            .child(tools)
            .child(code(&response.body, "Response", true))
            .child(
                metadata()
                    .child(div().min_w_0().truncate().child(reply.media_type.clone()))
                    .when(reply.captures.masked > 0, |row| {
                        let count = reply.captures.masked;
                        let unit = if count == 1 { "value" } else { "values" };
                        row.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(icon('\u{e899}'))
                                .child(format!("{count} {unit} masked")),
                        )
                    })
                    .child(
                        control("wrap", Command::Wrap)
                            .child(icon('\u{e25b}'))
                            .child("Wrap lines")
                            .when(response.wrap, |b| {
                                b.bg(rgb(SELECTED)).text_color(rgb(ACTIVE))
                            }),
                    ),
            )
    }
}
