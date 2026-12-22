use gpui::{Context, Focusable, Window};
use packet_services::{LocalClient, LocalRequest, Reply};

use super::Workspace;
use crate::payload::Pending;

impl Workspace {
    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let case = &mut self.payloads[self.active];
        if self.demo || case.pending.is_some() {
            return;
        }
        if case.error.is_some() {
            self.expanded = false;
            case.body.focus_handle(cx).focus(window, cx);
            cx.notify();
            return;
        }
        self.expanded = false;
        let address = self.url.read(cx).value();
        let body = case.body.read(cx).value().to_string();
        let request = match LocalRequest::new(&address, self.method, case.format, body) {
            Ok(post) => post,
            Err(message) => {
                case.notice = Some(message);
                self.url.focus_handle(cx).focus(window, cx);
                cx.notify();
                return;
            }
        };
        let client = match self.client.get_or_init(LocalClient::new) {
            Ok(client) => client,
            Err(message) => {
                case.notice = Some(message);
                cx.notify();
                return;
            }
        };
        let reply = client.send(request);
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
