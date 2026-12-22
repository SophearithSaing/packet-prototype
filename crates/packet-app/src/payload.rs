use gpui::{Context, Entity, SharedString, Subscription, Task, Window, prelude::*};
use gpui_component::input::{EditorState, InputEvent};
use packet_core::{Case, Format, Id};
use packet_services::Reply;

use crate::workspace::Workspace;

pub struct Payload {
    pub id: Id,
    pub format: Format,
    pub name: SharedString,
    pub body: Entity<EditorState>,
    pub response: Option<Response>,
    pub pending: Option<Pending>,
    pub notice: Option<&'static str>,
    pub error: Option<String>,
    _changes: Subscription,
}

pub struct Pending {
    pub run_id: u64,
    pub edited: bool,
    pub task: Task<()>,
}

pub struct Response {
    pub status: SharedString,
    pub media_type: SharedString,
    pub elapsed_ms: u128,
    pub bytes: usize,
    pub body: Entity<EditorState>,
    pub previous: bool,
    pub wrap: bool,
}

fn buffer(text: String, window: &mut Window, cx: &mut Context<Workspace>) -> Entity<EditorState> {
    cx.new(|cx| {
        EditorState::new(window, cx)
            .language("json")
            .soft_wrap(false)
            .default_value(text)
    })
}

fn validate(body: &str, format: Format) -> Option<String> {
    if body.is_empty() || format == Format::Text {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(body)
        .err()
        .map(|e| format!("Invalid JSON · Ln {}, Col {}", e.line(), e.column()))
}

impl Payload {
    pub fn new(
        name: impl Into<SharedString>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        Self::restore(
            Case {
                id: Id::new_v4(),
                name: name.into().to_string(),
                body: text,
                format: Format::Json,
            },
            window,
            cx,
        )
    }

    pub fn restore(case: Case, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let Case {
            id,
            name,
            body: text,
            format,
        } = case;
        let error = validate(&text, format);
        let body = buffer(text, window, cx);
        if format == Format::Text {
            body.update(cx, |body, cx| body.set_highlighter("plaintext", cx));
        }
        let changes = cx.subscribe(&body, |workspace, body, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(case) = workspace.payloads.iter_mut().find(|p| p.body == body)
            {
                case.error = validate(&body.read(cx).value(), case.format);
                case.changed();
                workspace.edited(cx);
            }
        });
        Self {
            id,
            format,
            name: name.into(),
            body,
            response: None,
            pending: None,
            notice: None,
            error,
            _changes: changes,
        }
    }

    pub fn set_format(&mut self, format: Format, cx: &mut Context<Workspace>) {
        self.format = format;
        self.error = validate(&self.body.read(cx).value(), format);
        self.body.update(cx, |body, cx| {
            body.set_highlighter(
                if format == Format::Json {
                    "json"
                } else {
                    "plaintext"
                },
                cx,
            )
        });
        self.changed();
    }

    pub fn changed(&mut self) {
        self.notice = None;
        if let Some(pending) = &mut self.pending {
            pending.edited = true;
        }
        if let Some(result) = &mut self.response {
            result.previous = true;
        }
    }

    pub fn set_response(
        &mut self,
        reply: Reply,
        previous: bool,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        self.response = Some(Response {
            status: reply.status.into(),
            media_type: reply.media_type.into(),
            elapsed_ms: reply.elapsed_ms,
            bytes: reply.bytes,
            body: buffer(reply.text, window, cx),
            previous,
            wrap: false,
        });
    }
}
