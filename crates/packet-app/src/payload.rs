use gpui::{Context, Entity, SharedString, Subscription, Task, Window, prelude::*};
use gpui_component::input::{EditorState, InputEvent};
use packet_core::{Case, Format, Id};
use packet_services::Reply;

use crate::workspace::{Response, Workspace, vim::Vim};

pub struct Payload {
    pub id: Id,
    pub format: Format,
    pub name: SharedString,
    pub body: Entity<EditorState>,
    pub vim: Entity<Vim>,
    pub response: Option<Response>,
    pub inactive: std::collections::HashMap<Option<Id>, Response>,
    pub pending: Option<Pending>,
    pub notice: Option<&'static str>,
    pub error: Option<JsonError>,
    _changes: Subscription,
}

pub struct Pending {
    pub dispatched: bool,
    pub scope: Option<Id>,
    pub run_id: u64,
    pub edited: bool,
    pub task: Task<()>,
}

fn buffer(text: String, window: &mut Window, cx: &mut Context<Workspace>) -> Entity<EditorState> {
    cx.new(|cx| {
        EditorState::new(window, cx)
            .language("json")
            .searchable(true)
            .soft_wrap(false)
            .default_value(text)
    })
}

pub struct JsonError {
    pub label: String,
    pub offset: usize,
}

fn validate(body: &str, format: Format) -> Option<JsonError> {
    if body.is_empty() || format != Format::Json {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(body)
        .err()
        .map(|e| {
            let start: usize = body
                .split_inclusive('\n')
                .take(e.line().saturating_sub(1))
                .map(str::len)
                .sum();
            let offset = if e.is_eof() {
                body.len()
            } else {
                body.floor_char_boundary(start + e.column().saturating_sub(1))
            };
            let column = body[start..offset].chars().count() + 1;
            JsonError {
                label: format!("Invalid JSON · Ln {}, Col {column}", e.line()),
                offset,
            }
        })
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
        if format != Format::Json {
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
            vim: Vim::attach(&body, cx),
            body,
            response: None,
            inactive: Default::default(),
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
        for response in self.inactive.values_mut() {
            response.previous = true;
        }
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
        self.response = Some(Response::new(reply, previous, window, cx));
    }
}
