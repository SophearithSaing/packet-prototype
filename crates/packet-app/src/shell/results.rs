use super::targets::Snapshot;
use super::*;
use crate::workspace::{
    Response,
    response::{Command, Inspect},
};
use gpui::{Action, Focusable, Task};
use gpui_component::input::Escape;
use packet_services::{Authorized, Reply, review::Destination};
use std::time::Instant;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Action)]
#[action(no_json)]
struct FocusResult(usize);
actions!(packet, [CancelResult, BackToRequest]);

pub(super) fn bind_keys(cx: &mut App) {
    let scope = Some("Results");
    cx.bind_keys(
        ["alt-1", "alt-2", "alt-3"]
            .into_iter()
            .enumerate()
            .map(|(i, key)| KeyBinding::new(key, FocusResult(i), scope)),
    );
    cx.bind_keys([
        KeyBinding::new("alt-escape", CancelResult, scope),
        KeyBinding::new("escape", BackToRequest, scope),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-f"
            } else {
                "ctrl-f"
            },
            Inspect(Command::Find),
            scope,
        ),
    ]);
}

pub(super) struct Run {
    pub request_id: Id,
    pub snapshot: Snapshot,
    id: Id,
    origin: Option<FocusHandle>,
    columns: Vec<Column>,
    active: usize,
    expanded: bool,
    scroll: ScrollHandle,
}

struct Column {
    target: Destination,
    focus: FocusHandle,
    started: Instant,
    pending: Option<Task<()>>,
    outcome: Outcome,
}

enum Outcome {
    Pending,
    Reply(Box<Response>),
    Failed(&'static str, u128),
    Cancelled(u128),
}

impl Column {
    fn cancel(&mut self) {
        if self.pending.take().is_some() {
            self.outcome = Outcome::Cancelled(self.started.elapsed().as_millis());
        }
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Outcome::Reply(response) = &self.outcome {
            response.body.focus_handle(cx).focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
    }
}

impl Run {
    pub fn ids(&self) -> Vec<Id> {
        self.columns.iter().map(|c| c.target.id).collect()
    }
    pub fn pending(&self) -> usize {
        self.columns.iter().filter(|c| c.pending.is_some()).count()
    }
    pub fn target(&self) -> Id {
        self.columns[self.active].target.id
    }

    fn summary(&self) -> String {
        let mut counts = [0; 4];
        for column in &self.columns {
            let i = match &column.outcome {
                Outcome::Reply(reply) if reply.reply.status.starts_with('2') => 0,
                Outcome::Reply(_) | Outcome::Failed(..) => 1,
                Outcome::Pending => 2,
                Outcome::Cancelled(_) => 3,
            };
            counts[i] += 1;
        }
        counts
            .into_iter()
            .zip(["succeeded", "failed", "pending", "cancelled"])
            .filter(|(n, _)| *n > 0)
            .map(|(n, label)| format!("{n} {label}"))
            .collect::<Vec<_>>()
            .join("   ·   ")
    }

    fn focus(&mut self, index: usize, window: &mut Window, cx: &mut App) {
        if let Some(column) = self.columns.get(index) {
            self.active = index;
            column.focus(window, cx);
            if !self.expanded {
                self.scroll.scroll_to_item(index);
            }
        }
    }

    fn follow_focus(&mut self, window: &Window, cx: &App) {
        if let Some(index) = self
            .columns
            .iter()
            .position(|column| column.focus.contains_focused(window, cx))
        {
            self.active = index;
        }
    }
}

impl Shell {
    pub(super) fn start_run(
        &mut self,
        snapshot: Snapshot,
        origin: Option<FocusHandle>,
        approved: Vec<(Destination, Authorized)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.get().unwrap().as_ref().unwrap();
        let jobs = approved
            .into_iter()
            .map(|(dest, auth)| (dest, client.send(auth)))
            .collect();
        self.watch(snapshot, origin, jobs, window, cx);
    }

    fn watch<F>(
        &mut self,
        snapshot: Snapshot,
        origin: Option<FocusHandle>,
        jobs: Vec<(Destination, F)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<Reply, &'static str>> + 'static,
    {
        let id = Id::new_v4();
        let request_id = self.drafts[self.active].id;
        let origin = self
            .run
            .as_ref()
            .map(|r| r.origin.clone())
            .unwrap_or(origin);
        let columns = jobs
            .into_iter()
            .enumerate()
            .map(|(index, (target, job))| {
                let ticket = snapshot
                    .request
                    .fields
                    .capture
                    .as_ref()
                    .map(|rule| self.begin_capture(request_id, target.id, rule));
                let pending = cx.spawn_in(window, async move |shell, cx| {
                    let mut result = job.await;
                    let _ = shell.update_in(cx, |shell, window, cx| {
                        let Some(run) = shell.run.as_mut().filter(|r| r.id == id) else {
                            return;
                        };
                        let column = &mut run.columns[index];
                        if column.pending.take().is_none() {
                            return;
                        }
                        let update = ticket.map(|ticket| {
                            (
                                ticket,
                                packet_services::captures::Captures::take(&mut result),
                            )
                        });
                        column.outcome = match result {
                            Ok(reply) => {
                                Outcome::Reply(Box::new(Response::new(reply, false, window, cx)))
                            }
                            Err(message) => {
                                Outcome::Failed(message, column.started.elapsed().as_millis())
                            }
                        };
                        if column.focus.is_focused(window) && !window.has_active_dialog(cx) {
                            column.focus(window, cx);
                        }
                        if let Some((ticket, value)) = update {
                            shell.finish_capture(ticket, value, window, cx);
                        }
                        cx.notify();
                    });
                });
                Column {
                    target,
                    focus: cx.focus_handle(),
                    started: Instant::now(),
                    pending: Some(pending),
                    outcome: Outcome::Pending,
                }
            })
            .collect();
        let mut run = Run {
            id,
            request_id,
            snapshot,
            origin,
            columns,
            active: 0,
            expanded: false,
            scroll: ScrollHandle::new(),
        };
        run.focus(0, window, cx);
        self.last_run = None;
        self.run = Some(run);
        cx.notify();
    }

    pub(super) fn restore_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut run) = self.last_run.take() {
            run.origin = window.focused(cx);
            run.focus(run.active, window, cx);
            self.run = Some(run);
            cx.notify();
        }
    }

    fn inspect_result(
        &mut self,
        index: usize,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = &mut self.run else { return };
        run.active = index;
        if command == Command::Expand {
            run.expanded = !run.expanded;
            run.focus(index, window, cx);
        } else if let Outcome::Reply(response) = &mut run.columns[index].outcome {
            response.apply(command, window, cx);
        }
        cx.notify();
    }

    fn cancel_result(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.run {
            run.columns[index].cancel();
            run.focus(index, window, cx);
            cx.notify();
        }
    }

    fn escape_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else { return };
        run.follow_focus(window, cx);
        let i = run.active;
        if let Outcome::Reply(response) = &run.columns[i].outcome
            && response.body.read(cx).search_session().is_active()
        {
            response
                .body
                .update(cx, |editor, cx| editor.close_search(cx));
            run.focus(i, window, cx);
        } else if run.expanded {
            self.inspect_result(i, Command::Expand, window, cx);
        } else {
            self.leave_results(false, window, cx);
        }
    }

    pub(super) fn leave_results(
        &mut self,
        close: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = &self.run else { return };
        if self.prompting {
            return;
        }
        if run.pending() == 0 {
            self.finish_results(close, window, cx);
            return;
        }
        let shell = cx.weak_entity();
        confirm_run(
            "Cancel pending requests and leave?",
            "Stopping local work cannot undo changes on a server.".into(),
            "Stay",
            "Cancel requests and leave".into(),
            window,
            cx,
            move |window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.finish_results(close, window, cx));
            },
        );
    }

    fn finish_results(&mut self, close: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut run) = self.run.take() {
            for column in &mut run.columns {
                column.cancel();
                if let Outcome::Reply(response) = &mut column.outcome {
                    response.remask(window, cx);
                }
            }
            if let Some(focus) = run.origin.take() {
                focus.focus(window, cx);
            } else {
                self.drafts[self.active]
                    .editor
                    .update(cx, |editor, cx| editor.focus_url(window, cx));
            }
            self.last_run = Some(run);
        }
        cx.notify();
        if close {
            self.close_window(window, cx);
        }
    }

    fn column(
        &self,
        request_id: Id,
        index: usize,
        column: &Column,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let target = &column.target;
        let control = |id: &'static str, cmd| {
            button(id).px(px(5.)).on_click(
                cx.listener(move |shell, _, window, cx| {
                    shell.inspect_result(index, cmd, window, cx)
                }),
            )
        };
        let header = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .px(px(20.))
            .pt(px(14.))
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div()
                            .text_color(rgb(if target.production { ERROR } else { SUCCESS }))
                            .child("●"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(target.name.clone()),
                    )
                    .when(target.production, |row| {
                        row.child(
                            div()
                                .text_color(rgb(ERROR))
                                .text_size(px(11.))
                                .child("PROD"),
                        )
                    })
                    .when(matches!(column.outcome, Outcome::Reply(_)), |row| {
                        row.child(
                            control("copy", Command::Copy)
                                .aria_label("Copy response")
                                .child(icon('\u{e14d}')),
                        )
                    })
                    .when(column.pending.is_some(), |row| {
                        row.child(button("cancel").child("Cancel").on_click(cx.listener(
                            move |shell, _, window, cx| shell.cancel_result(index, window, cx),
                        )))
                    })
                    .child(
                        control("expand", Command::Expand)
                            .aria_label("Toggle expanded pane")
                            .child(icon('\u{f1ce}')),
                    ),
            )
            .child(
                div()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .truncate()
                    .child(target.origin.clone()),
            );
        let header = header.when_some(
            self.captures.error(request_id, target.id),
            |row, message| {
                row.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(ERROR))
                        .child(message),
                )
            },
        );
        let content = if let Outcome::Reply(response) = &column.outcome {
            let reply = &response.reply;
            let success = reply.status.starts_with('2');
            let header = header.child(
                div()
                    .flex()
                    .gap(px(12.))
                    .items_center()
                    .h(px(34.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .rounded(px(4.))
                            .px(px(8.))
                            .py(px(4.))
                            .bg(rgb(if success { 0xe2f4e5 } else { 0xffede9 }))
                            .text_color(rgb(if success { SUCCESS } else { ERROR }))
                            .child(reply.status.clone()),
                    )
                    .child(
                        div()
                            .font_family(MONO)
                            .text_color(rgb(MUTED))
                            .child(format!("{} ms  ·  {} B", reply.elapsed_ms, reply.bytes())),
                    ),
            );
            response.content(header, true, control)
        } else {
            let message = match &column.outcome {
                Outcome::Pending => "Sending…".into(),
                Outcome::Failed(err, ms) => format!("{err} · {ms} ms"),
                Outcome::Cancelled(ms) => {
                    format!("Cancelled · {ms} ms. The server may have received this request.")
                }
                _ => unreachable!(),
            };
            div().size_full().child(header).child(
                div()
                    .p(px(20.))
                    .text_color(rgb(if matches!(column.outcome, Outcome::Failed(..)) {
                        ERROR
                    } else {
                        MUTED
                    }))
                    .child(message),
            )
        };
        div()
            .id(("result", index))
            .track_focus(&column.focus)
            .flex_1()
            .flex_shrink_0()
            .min_w(px(420.))
            .h_full()
            .border_r_1()
            .border_color(rgb(BORDER))
            .overflow_hidden()
            .focus_visible(|s| s.border_t_2().border_color(rgb(FOCUS)))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |shell, _, _, _| {
                    if let Some(run) = &mut shell.run {
                        run.active = index;
                    }
                }),
            )
            .child(content)
    }

    pub(super) fn results(&self, run: &Run, window: &Window, cx: &Context<Self>) -> Div {
        let review = |id: &'static str| {
            button(id).on_click(cx.listener(|shell, _, window, cx| shell.review(window, cx)))
        };
        let request = &run.snapshot.request;
        let wide = window.viewport_size().width >= px(940.);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAPER))
            .font_family(INTER)
            .text_size(px(14.))
            .text_color(rgb(TEXT))
            .key_context("Results")
            .on_action(cx.listener(|s, _: &ShowPalette, w, cx| s.palette(w, cx)))
            .on_action(cx.listener(|s, _: &ShowSettings, w, cx| s.settings(false, w, cx)))
            .on_action(cx.listener(|s, _: &ShowShortcuts, w, cx| s.settings(true, w, cx)))
            .on_action(cx.listener(|shell, _: &ReviewTargets, window, cx| shell.review(window, cx)))
            .on_action(
                cx.listener(|shell, _: &ManageCookies, window, cx| shell.cookies(window, cx)),
            )
            .on_action(cx.listener(|shell, action: &FocusResult, window, cx| {
                if let Some(run) = &mut shell.run {
                    run.focus(action.0, window, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|shell, action: &Inspect, window, cx| {
                if let Some(run) = &mut shell.run {
                    run.follow_focus(window, cx);
                    let i = run.active;
                    shell.inspect_result(i, action.0, window, cx);
                }
            }))
            .on_action(cx.listener(|shell, _: &CancelResult, window, cx| {
                if let Some(run) = &mut shell.run {
                    run.follow_focus(window, cx);
                    let i = run.active;
                    shell.cancel_result(i, window, cx);
                }
            }))
            .on_action(
                cx.listener(|shell, _: &BackToRequest, window, cx| shell.escape_result(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &Escape, window, cx| shell.escape_result(window, cx)))
            .when(
                cfg!(target_os = "linux")
                    && matches!(window.window_decorations(), Decorations::Client { .. }),
                |page| {
                    page.child(TitleBar::new().on_close_window(
                        cx.listener(|shell, _, window, cx| shell.close_window(window, cx)),
                    ))
                },
            )
            .child(
                bar(56.)
                    .child(signature())
                    .child(self.search_button(window, cx))
                    .child(div().flex_1())
                    .child(
                        button("cookies")
                            .child(icon('\u{eaac}'))
                            .child("Cookies")
                            .on_click(
                                cx.listener(|shell, _, window, cx| shell.cookies(window, cx)),
                            ),
                    )
                    .child(
                        review("targets")
                            .border_1()
                            .border_color(rgb(BORDER))
                            .child(format!("{} environments  ▾", run.columns.len())),
                    )
                    .child(self.settings_button(cx)),
            )
            .child(
                div()
                    .p(px(20.))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .items_center()
                            .child(
                                button("back")
                                    .aria_label("Back to request")
                                    .child("←")
                                    .on_click(cx.listener(|shell, _, window, cx| {
                                        shell.leave_results(false, window, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .text_color(rgb(INK))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Environment responses"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(rgb(MUTED))
                                    .when(wide, |d| d.child(self.drafts[self.active].name.clone())),
                            )
                            .child(
                                review("edit")
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .h(px(38.))
                                    .child("Edit targets"),
                            )
                            .child(primary("rerun").child("Run again").on_click(
                                cx.listener(|shell, _, window, cx| shell.review(window, cx)),
                            )),
                    )
                    .child(
                        div()
                            .mt(px(14.))
                            .h(px(50.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(14.))
                            .bg(rgb(CANVAS))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_size(px(13.))
                                    .text_color(rgb(method_color(request.method)))
                                    .child(request.method.label()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .max_w(px(430.))
                                    .font_family(MONO)
                                    .child(
                                        request
                                            .url
                                            .split(['?', '#'])
                                            .next()
                                            .unwrap_or_default()
                                            .to_owned(),
                                    ),
                            )
                            .when(wide, |row| row.child("Payload"))
                            .child(
                                review("payload").max_w(px(190.)).child(
                                    div()
                                        .truncate()
                                        .child(format!("{}  ▾", run.snapshot.payload())),
                                ),
                            )
                            .child(div().ml_auto().text_size(px(13.)).child(run.summary())),
                    ),
            )
            .child(
                div()
                    .id("columns")
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_x_scroll()
                    .track_scroll(&run.scroll)
                    .children(
                        run.columns
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| !run.expanded || *i == run.active)
                            .map(|(i, c)| self.column(run.request_id, i, c, cx)),
                    ),
            )
            .child(
                bar(36.)
                    .border_t_1()
                    .bg(rgb(CANVAS))
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(if cfg!(target_os = "macos") {
                        "Focus response  ⌥ 1–3"
                    } else {
                        "Focus response  Alt 1–3"
                    })
                    .child(if cfg!(target_os = "macos") {
                        "Find  ⌘ F"
                    } else {
                        "Find  Ctrl F"
                    })
                    .child(div().ml_auto())
                    .child(if run.expanded {
                        "Restore panes  Esc"
                    } else {
                        "Back to request  Esc"
                    }),
            )
    }
}
