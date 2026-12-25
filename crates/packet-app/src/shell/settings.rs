use super::*;
use gpui::{Keystroke, Subscription};
use gpui_component::input::InputEvent;
use packet_core::Preferences;

struct Sheet {
    shell: WeakEntity<Shell>,
    origin: Option<FocusHandle>,
    scope: FocusHandle,
    first: FocusHandle,
    original: Preferences,
    draft: Preferences,
    timeout: Entity<InputState>,
    host: Entity<InputState>,
    search: Entity<InputState>,
    all: bool,
    recording: Option<usize>,
    error: Option<String>,
    saving: bool,
    _keys: Subscription,
}

impl Shell {
    pub(super) fn settings_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        button("settings")
            .aria_label("Settings")
            .child(icon('\u{e8b8}'))
            .on_click(cx.listener(|s, _, w, cx| s.settings(false, w, cx)))
    }

    pub(super) fn settings(&self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.demo || self.phase != Phase::Ready || window.has_active_dialog(cx) {
            return;
        }
        let shell = cx.weak_entity();
        let original = self.library.preferences.clone();
        let vim = all
            && self
                .drafts
                .get(self.active)
                .is_some_and(|draft| draft.editor.read(cx).vim_origin(window, cx).is_some());
        let sheet = cx.new(|cx: &mut Context<Sheet>| {
            let timeout = cx.new(|cx| {
                InputState::new(window, cx).default_value(original.network.timeout.to_string())
            });
            let host = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("https://localhost:8443")
                    .default_value(
                        original
                            .network
                            .local_tls_exception
                            .clone()
                            .unwrap_or_default(),
                    )
            });
            let search = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Search shortcuts")
                    .default_value(if vim { "Vim" } else { "" })
            });
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            let weak = cx.weak_entity();
            let keys = cx.intercept_keystrokes(move |event, window, cx| {
                let Some(sheet) = weak.upgrade() else { return };
                if !sheet.read(cx).scope.contains_focused(window, cx) {
                    return;
                }
                sheet.update(cx, |sheet, cx| sheet.key(&event.keystroke, window, cx));
            });
            Sheet {
                shell,
                origin: self.overlay_origin(window, cx),
                scope: cx.focus_handle(),
                first: cx.focus_handle(),
                original: original.clone(),
                draft: original,
                timeout,
                host,
                search,
                all,
                recording: None,
                error: None,
                saving: false,
                _keys: keys,
            }
        });
        let view = sheet.clone();
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title("Settings")
                .centered()
                .w(px(680.).min(window.viewport_size().width - px(32.)))
                .keyboard(false)
                .overlay_closable(false)
                .close_button(false)
                .child(view.clone())
        });
        sheet.update(cx, |s, cx| s.show(all, window, cx));
    }
}

impl Sheet {
    fn show(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.all = all;
        self.recording = None;
        if all {
            self.search.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(window, cx);
            });
        } else {
            self.first.focus(window, cx);
        }
        cx.notify();
    }

    fn key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            cx.stop_propagation();
            return;
        }
        if let Some(index) = self.recording {
            cx.stop_propagation();
            self.error = None;
            if key.key == "escape" {
                self.recording = None;
            } else {
                let mut draft = self.draft.clone();
                let chord = key.unparse(cx.platform_info().os);
                if index == 0 {
                    draft.send_key = Some(chord)
                } else {
                    draft.review_key = Some(chord)
                }
                match keys::validate(&draft, cx) {
                    Ok(()) => {
                        self.draft = draft;
                        self.recording = None;
                    }
                    Err(msg) => self.error = Some(msg),
                }
            }
            cx.notify();
        } else if key.key == "escape" {
            cx.stop_propagation();
            if self.all {
                self.show(false, window, cx);
            } else {
                self.cancel(window, cx);
            }
        } else if key.modifiers.secondary(cx) && key.key == "s" {
            cx.stop_propagation();
            self.save(window, cx);
        } else if key.modifiers.secondary(cx) && key.key == "/" {
            cx.stop_propagation();
            self.show(true, window, cx);
        }
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = Preferences::default();
        self.timeout.update(cx, |f, cx| {
            f.set_value(self.draft.network.timeout.to_string(), window, cx)
        });
        self.host.update(cx, |f, cx| f.set_value("", window, cx));
        self.error = None;
        self.show(false, window, cx);
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        window.close_dialog(cx);
        if let Some(origin) = &self.origin {
            origin.focus(window, cx);
        }
    }

    fn cancel(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if self.draft == self.original
            && self.timeout.read(cx).value() == self.original.network.timeout.to_string()
            && self.host.read(cx).value().as_ref()
                == self
                    .original
                    .network
                    .local_tls_exception
                    .as_deref()
                    .unwrap_or_default()
        {
            self.close(window, cx);
            return;
        }
        let weak = cx.weak_entity();
        confirm_run(
            "Discard settings changes?",
            "Your saved preferences will stay as they are.".into(),
            "Keep editing",
            "Discard".into(),
            window,
            cx,
            move |w, cx| {
                let _ = weak.update(cx, |s, cx| s.close(w, cx));
            },
        );
    }

    fn checked(&self, cx: &App) -> Result<Preferences, String> {
        let mut prefs = self.draft.clone();
        prefs.network.timeout = self
            .timeout
            .read(cx)
            .value()
            .trim()
            .parse()
            .map_err(|_| "Timeout must be 1–300 seconds.")?;
        prefs.network.validate()?;
        if prefs.network.local_tls_exception.is_some() {
            prefs.network.local_tls_exception =
                Some(packet_services::local_origin(&self.host.read(cx).value())?);
        }
        keys::validate(&prefs, cx)?;
        Ok(prefs)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let prefs = match self.checked(cx) {
            Ok(prefs) => prefs,
            Err(message) => {
                self.error = Some(message);
                self.show(false, window, cx);
                return;
            }
        };
        if let Some(host) = &prefs.network.local_tls_exception
            && self.original.network.local_tls_exception.as_ref() != Some(host)
        {
            let weak = cx.weak_entity();
            confirm_run(
                "Allow a local TLS exception?",
                format!(
                    "Skip certificate verification for {host} this session? Only use this for local development. Production always verifies certificates."
                ),
                "Cancel",
                "Allow for session".into(),
                window,
                cx,
                move |w, cx| {
                    let _ = weak.update(cx, |s, cx| s.persist(prefs.clone(), w, cx));
                },
            );
        } else {
            self.persist(prefs, window, cx);
        }
    }

    fn persist(&mut self, prefs: Preferences, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.saving = true;
        self.error = None;
        let started = self.shell.update(cx, |shell, cx| {
            if shell.store.is_none() || shell.phase != Phase::Ready {
                return false;
            }
            let mut next = shell.library.clone();
            next.preferences = prefs;
            shell.write(next, window, cx, move |s, result, w, cx| {
                let _ = weak.update(cx, |sheet, cx| {
                    sheet.saving = false;
                    match result {
                        Err(msg) => sheet.error = Some(format!("Settings were not saved. {msg}")),
                        Ok(()) => {
                            keys::apply(&s.library.preferences, cx);
                            sheet.close(w, cx);
                        }
                    }
                    cx.notify();
                });
            });
            true
        });
        if !matches!(started, Ok(true)) {
            self.saving = false;
            self.error = Some("Settings could not be saved. Try again.".into());
        }
        cx.notify();
    }

    fn choice(&self, startup: bool, cx: &Context<Self>) -> Stateful<Div> {
        let text = if startup {
            if self.draft.restore_tabs {
                "Restore open requests"
            } else {
                "Start empty"
            }
            .to_owned()
        } else {
            format!("{} px", self.draft.font_size)
        };
        let change = move |sheet: &mut Self, next: bool, cx: &mut Context<Self>| {
            if startup {
                sheet.draft.restore_tabs = !sheet.draft.restore_tabs;
            } else {
                sheet.draft.font_size = if next {
                    (sheet.draft.font_size + 1).min(22)
                } else {
                    (sheet.draft.font_size - 1).max(12)
                };
            }
            cx.notify();
        };
        button(if startup { "launch" } else { "font" })
            .when(startup, |b| b.track_focus(&self.first))
            .border_1()
            .border_color(rgb(BORDER))
            .min_w(px(126.))
            .justify_between()
            .child(
                div()
                    .id("decrease")
                    .px(px(6.))
                    .child("‹")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        change(s, false, cx);
                    })),
            )
            .child(text)
            .child("›")
            .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, _, cx| {
                match e.keystroke.key.as_str() {
                    "left" | "down" => change(s, false, cx),
                    "right" | "up" => change(s, true, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_click(cx.listener(move |s, _, _, cx| change(s, true, cx)))
    }

    fn toggle(&self, index: usize, cx: &Context<Self>) -> Stateful<Div> {
        let n = &self.draft.network;
        let active = [
            n.follow_redirects,
            n.send_cookies,
            n.local_tls_exception.is_none(),
            self.draft.vim,
        ][index];
        button_base(("toggle", index))
            .when(index == 3, |b| {
                b.aria_label(if active {
                    "Vim mode on"
                } else {
                    "Vim mode off"
                })
            })
            .w(px(42.))
            .h(px(24.))
            .rounded(px(15.))
            .px(px(3.))
            .bg(rgb(if active { FOCUS } else { MUTED }))
            .hover(|s| s.bg(rgb(ACTIVE)))
            .when(active, |s| s.justify_end())
            .when(!active, |s| s.justify_start())
            .child(div().rounded_full().size(px(16.)).bg(rgb(PAPER)))
            .on_click(cx.listener(move |s, _, w, cx| {
                let n = &mut s.draft.network;
                match index {
                    0 => n.follow_redirects = !active,
                    1 => n.send_cookies = !active,
                    3 => s.draft.vim = !active,
                    _ => {
                        n.local_tls_exception = active.then(String::new);
                        if active {
                            s.host.update(cx, |f, cx| f.focus(w, cx));
                        }
                    }
                }
                cx.notify();
            }))
    }

    fn keyboard(&self, cx: &Context<Self>) -> Div {
        let search = self.search.read(cx).value().to_lowercase();
        let matches = |name: &str, key: &str| {
            !self.all
                || format!("{name} {key}")
                    .to_lowercase()
                    .contains(search.trim())
        };
        let mut rows = div().flex().flex_col();
        let mut found = false;
        for (i, chord) in keys::chords(&self.draft).into_iter().enumerate() {
            let key = keys::display(chord, cx);
            if !matches(keys::NAMES[i], &key) {
                continue;
            }
            found = true;
            rows = rows.child(
                row(keys::NAMES[i]).child(
                    button(("record", i))
                        .child(if self.recording == Some(i) {
                            "Press shortcut · Esc to cancel".into()
                        } else {
                            key
                        })
                        .child(icon('\u{e3c9}'))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.recording = Some(i);
                            s.error = None;
                            cx.notify();
                        })),
                ),
            );
        }
        if self.all {
            for (name, key) in keys::shortcuts(cx) {
                if matches(&name, &key) {
                    found = true;
                    rows = rows.child(row(name).child(key));
                }
            }
        }
        rows.when(!found, |s| s.child(row("No matching shortcuts")))
    }
}

fn row(name: impl Into<SharedString>) -> Div {
    bar(41.)
        .border_b_0()
        .pl(px(24.))
        .pr_0()
        .text_size(px(13.))
        .child(div().flex_1().child(name.into()))
}

fn heading(symbol: char, name: &'static str) -> Div {
    bar(46.)
        .px_0()
        .gap(px(9.))
        .border_b_0()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.))
        .text_color(rgb(INK))
        .child(div().text_color(rgb(ACTIVE)).child(icon(symbol)))
        .child(name)
}

fn line() -> Div {
    div().flex_shrink_0().my(px(10.)).h(px(1.)).bg(rgb(BORDER))
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div()
            .id("settings-content")
            .max_h(window.viewport_size().height - px(267.))
            .overflow_y_scroll();
        let body = if self.all {
            body.child(
                heading('\u{e312}', "All shortcuts").child(
                    button("return")
                        .ml_auto()
                        .child("Back to settings")
                        .on_click(cx.listener(|s, _, w, cx| s.show(false, w, cx))),
                ),
            )
            .child(Input::new(&self.search).aria_label("Search shortcuts"))
            .child(self.keyboard(cx))
        } else {
            body.child(heading('\u{e429}', "General"))
                .child(row("On launch").child(self.choice(true, cx)))
                .child(row("Editor font size").child(self.choice(false, cx)))
                .child(line())
                .child(
                    heading('\u{e312}', "Keyboard").child(
                        button("all")
                            .ml_auto()
                            .text_color(rgb(ACTIVE))
                            .child("All shortcuts  ›")
                            .on_click(cx.listener(|s, _, w, cx| s.show(true, w, cx))),
                    ),
                )
                .child(
                    bar(53.)
                        .border_b_0()
                        .pl(px(24.))
                        .pr_0()
                        .text_size(px(13.))
                        .child(
                            div().flex_1().child("Vim mode").child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTED))
                                    .child("Use Vim keys in JSON and text bodies and JWT claims."),
                            ),
                        )
                        .child(self.toggle(3, cx)),
                )
                .child(self.keyboard(cx))
                .child(line())
                .child(heading('\u{e894}', "Network"))
                .child(
                    row("Request timeout")
                        .child(
                            div()
                                .w(px(80.))
                                .child(Input::new(&self.timeout).aria_label("Timeout in seconds")),
                        )
                        .child("seconds"),
                )
                .child(
                    row("Follow same-origin redirects for eligible reads")
                        .child(self.toggle(0, cx)),
                )
                .child(row("Send stored cookies").child(self.toggle(1, cx)))
                .child(row("Verify TLS certificates").child(self.toggle(2, cx)))
                .when(self.draft.network.local_tls_exception.is_some(), |body| {
                    body.child(
                        row("Session exception").child(
                            div()
                                .w(px(305.))
                                .child(Input::new(&self.host).aria_label("Local HTTPS origin")),
                        ),
                    )
                })
        };
        div()
            .flex()
            .flex_col()
            .track_focus(&self.scope)
            .font_family(INTER)
            .text_color(rgb(TEXT))
            .child(body)
            .when_some(self.error.clone(), |view, msg| {
                view.child(div().text_color(rgb(ERROR)).text_size(px(13.)).child(msg))
            })
            .child(line())
            .child(
                bar(46.)
                    .px_0()
                    .border_b_0()
                    .child(
                        button("defaults")
                            .child("Restore defaults")
                            .on_click(cx.listener(|s, _, w, cx| s.restore(w, cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        button("cancel")
                            .child("Cancel")
                            .on_click(cx.listener(|s, _, w, cx| s.cancel(w, cx))),
                    )
                    .child(
                        primary("save")
                            .child(if self.saving {
                                "Saving…"
                            } else {
                                "Save changes"
                            })
                            .child(keys::hint(&SaveRequest, cx))
                            .on_click(cx.listener(|s, _, w, cx| s.save(w, cx))),
                    ),
            )
    }
}
