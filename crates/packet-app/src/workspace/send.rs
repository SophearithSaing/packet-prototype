use gpui::{AppContext, Context, Focusable, PromptButton, PromptLevel, Window};
use packet_core::Target;
use packet_services::{HttpClient, Prepared, Reply, credentials::Vault};

use super::Workspace;
use crate::payload::Pending;

impl Workspace {
    pub(super) fn verify_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.history_warning.clone() else {
            return;
        };
        let origin = match self.target().destination(&self.address(cx)) {
            Ok(url) => url.origin().ascii_serialization(),
            Err(error) => {
                self.history_error = Some(error);
                cx.notify();
                return;
            }
        };
        let env = self
            .environment
            .as_ref()
            .map_or("No environment", |e| &e.name);
        let editor = cx.weak_entity();
        crate::shell::confirm_run(
            "Verify the target for this draft",
            format!(
                "{message}\nCurrent target: {env} · {origin}. Check omitted values before sending."
            ),
            "Cancel",
            "Use current target".into(),
            window,
            cx,
            move |window, cx| {
                let _ = editor.update(cx, |view, cx| {
                    view.history_warning = None;
                    view.history_error = None;
                    view.focus_url(window, cx);
                    view.edited(cx);
                });
            },
        );
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_warning.is_some() {
            self.verify_history(window, cx);
            return;
        }
        let case = &mut self.payloads[self.active];
        if self.demo || self.target_pending || case.pending.is_some() {
            return;
        }
        if case.error.is_some() {
            self.expanded = false;
            case.body.focus_handle(cx).focus(window, cx);
            cx.notify();
            return;
        }
        self.expanded = false;
        let mut request = self.snapshot(cx);
        request.cases.retain(|case| case.id == request.selected);
        let selected = request.selected;
        let environment = self.environment.clone();
        let inherited = self.inherited.clone();
        let jars = self.jars.clone();
        let history = self.history.clone();
        let network = self.preferences.network.clone();
        let executor = cx.background_executor().clone();
        let prepare = cx.background_spawn(async move {
            let prepared = Prepared::with_network(
                &request,
                Target {
                    environment: environment.as_ref(),
                    credentials: &Vault,
                },
                &inherited,
                jars,
                &network,
            )?;
            Ok::<_, &'static str>((prepared, request, environment, inherited))
        });
        let client = self.client.clone();
        let mut ui = window.to_async(cx);
        let view = cx.weak_entity();
        let revision = self.revision;
        let reply = async move {
            let (prepared, request, environment, inherited) = prepare.await?;
            let confirmed = if let Some(message) = prepared.confirmation() {
                let answer = ui
                    .update(|window, cx| {
                        window.prompt(
                            PromptLevel::Warning,
                            message,
                            Some("This sends the selected payload. Cross-origin redirects are blocked."),
                            &[PromptButton::cancel("Cancel"), PromptButton::new("Send")],
                            cx,
                        )
                    })
                    .map_err(|_| "Window closed.")?;
                answer.await == Ok(1)
            } else {
                false
            };
            let authorized = prepared.authorize(confirmed)?;
            if !ui
                .update(|_, cx| {
                    view.upgrade().is_some_and(|v| {
                        let current = v.read(cx);
                        current.revision == revision
                            && !current.target_pending
                            && current.payloads[current.active].id == selected
                    })
                })
                .unwrap_or(false)
            {
                return Err("Inputs changed. Review and send again.");
            }
            let client = client
                .get_or_init(HttpClient::new)
                .as_ref()
                .map_err(|e| *e)?;
            let capture = history.map(|(db, name)| {
                (
                    db,
                    packet_services::history::Capture::new(
                        name,
                        request,
                        &inherited,
                        environment.as_ref(),
                        &authorized,
                    ),
                )
            });
            let result = client.send(authorized).await;
            if let Some((db, capture)) = capture {
                let (result, error) = executor
                    .spawn(async move {
                        let error = capture.finish(&db, &result).err();
                        (result, error)
                    })
                    .await;
                let _ =
                    ui.update(|_, cx| view.update(cx, |editor, _| editor.history_error = error));
                result
            } else {
                result
            }
        };
        self.start(reply, window, cx);
    }

    pub(super) fn start(
        &mut self,
        reply: impl Future<Output = Result<Reply, &'static str>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.next_run += 1;
        let run_id = self.next_run;
        let case = &mut self.payloads[self.active];
        case.notice = None;
        case.pending = Some(Pending {
            run_id,
            edited: false,
            task: cx.spawn_in(window, async move |workspace, cx| {
                let result = reply.await;
                let _ = workspace.update_in(cx, |view, window, cx| {
                    view.complete(run_id, result, window, cx);
                });
            }),
        });
        cx.notify();
    }

    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) {
        let case = &mut self.payloads[self.active];
        if let Some(run) = case.pending.take() {
            drop(run.task);
            case.notice = Some("Cancelled · The server may have received this request.");
            cx.notify();
        }
    }

    fn complete(
        &mut self,
        run_id: u64,
        result: Result<Reply, &'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A case can be switched, reordered or closed while the worker runs.
        let Some(case) = self.payloads.iter_mut().find(|case| {
            case.pending
                .as_ref()
                .is_some_and(|run| run.run_id == run_id)
        }) else {
            return;
        };
        let run = case.pending.take().unwrap();
        match result {
            Ok(reply) => case.set_response(reply, run.edited, window, cx),
            Err(message) => case.notice = Some(message),
        }
        cx.notify();
    }
}
