use super::*;
use packet_core::{CaptureRule, Check, Value};
use packet_services::credentials::Vault;
use std::{
    collections::{HashMap, VecDeque},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct Queue {
    latest: HashMap<(Id, String), Id>,
    writes: VecDeque<(Ticket, Check<String>)>,
    errors: HashMap<(Id, Id), &'static str>,
}

pub(crate) struct Ticket {
    request: Id,
    destination: (Id, String),
    run: Id,
}

impl Queue {
    pub(super) fn error(&self, request: Id, scope: Id) -> Option<&'static str> {
        self.errors.get(&(request, scope)).copied()
    }

    pub(super) fn invalidate_changes(&mut self, old: &Library, new: &Library) {
        self.latest.retain(|(scope, name), _| {
            let find = |lib: &Library| {
                lib.environments
                    .iter()
                    .find(|env| env.id == *scope)
                    .and_then(|env| env.variables.iter().find(|v| v.name == *name))
                    .cloned()
            };
            find(old) == find(new)
        });
        self.errors.retain(|(id, scope), _| {
            new.get(*id)
                .and_then(Entry::request)
                .is_some_and(|r| r.fields.capture.is_some())
                && new.environments.iter().any(|e| e.id == *scope)
        });
    }
}

impl Shell {
    pub(crate) fn begin_capture(&mut self, request: Id, scope: Id, rule: &CaptureRule) -> Ticket {
        let destination = (scope, rule.variable.clone());
        let run = Id::new_v4();
        self.captures.latest.insert(destination.clone(), run);
        self.captures.errors.remove(&(request, scope));
        Ticket {
            request,
            destination,
            run,
        }
    }

    pub(crate) fn finish_capture(
        &mut self,
        ticket: Ticket,
        result: Check<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.captures.writes.push_back((ticket, result));
        self.flush_captures(window, cx);
    }

    // Rebase each completion on the most recent committed library. A comparison can
    // finish several columns while another column or a manual edit owns the writer.
    pub(super) fn flush_captures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Ready {
            return;
        }
        while let Some((ticket, result)) = self.captures.writes.pop_front() {
            if self.captures.latest.get(&ticket.destination) != Some(&ticket.run) {
                continue;
            }
            self.captures.latest.remove(&ticket.destination);
            let (scope, name) = ticket.destination;
            let request = ticket.request;
            let mut next = self.library.clone();
            let Some(env) = next.environments.iter_mut().find(|env| env.id == scope) else {
                continue;
            };
            let Some(var) = env.variables.iter_mut().find(|v| v.name == name) else {
                continue;
            };
            let status = env.captures.entry(name.clone()).or_default();
            let mut writes = vec![];
            let mut retire = None;
            match result {
                Ok(text) => {
                    match &mut var.value {
                        Value::Text(value) => *value = text,
                        Value::Secret(key) => {
                            if status.updated.is_some() {
                                retire = Some(*key);
                            }
                            *key = Id::new_v4();
                            writes.push((scope, *key, text));
                        }
                    }
                    status.updated = Some((
                        request,
                        SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs(),
                    ));
                    status.failed = false;
                }
                Err(error) => {
                    status.failed = true;
                    self.captures.errors.insert((request, scope), error);
                }
            }
            self.write_with_secrets(next, writes, window, cx, move |shell, saved, _, cx| {
                if saved.is_err() {
                    shell.captures.errors.insert(
                        (request, scope),
                        "Capture skipped: storage failed. The previous value was kept.",
                    );
                    // Even if SQLite is unavailable, warn on the next use in this session.
                    let before = shell.library.clone();
                    if let Some(env) = shell
                        .library
                        .environments
                        .iter_mut()
                        .find(|env| env.id == scope)
                    {
                        env.captures.entry(name).or_default().failed = true;
                    }
                    for draft in &shell.drafts {
                        draft.editor.update(cx, |editor, cx| {
                            editor.configure(&before, &shell.library, draft.parent, &shell.jars, cx)
                        });
                    }
                } else if let Some(old) = retire {
                    cx.background_spawn(async move { Vault.discard(scope, old) })
                        .detach();
                }
            });
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use gpui_component::Root;
    use packet_core::{CaptureSource, Environment, Variable};

    #[gpui::test]
    fn queued_writes_follow_dispatch_and_reject_superseded_results(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let (mut db, mut library) = Store::open(&path).unwrap();
        let rule = CaptureRule {
            source: CaptureSource::Json,
            field: "data.id".into(),
            variable: "order_id".into(),
            secret: false,
        };
        let mut req = Request::new(Method::Get, "http://localhost".into());
        req.fields.capture = Some(rule.clone());
        let entry = Entry::new("Orders", None, Kind::Request(req.into()));
        let id = entry.id;
        library.upsert(entry);
        let mut env = Environment::new("A");
        env.variables.push(Variable {
            name: rule.variable.clone(),
            value: Value::Text("before".into()),
        });
        let other = env.duplicate("B");
        let (a, b) = (env.id, other.id);
        library.environments = vec![env, other];
        library.active_environment = Some(a);
        db.save(&library).unwrap();
        let mut page = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let shell = cx.new(|cx| {
                let mut shell = Shell::empty(false, cx);
                shell.library = library;
                shell.store = Some(db);
                shell
            });
            page = Some(shell.clone());
            Root::new(shell, window, cx)
        });
        let page = page.unwrap();
        let saved = || Store::open(&path).unwrap().1;
        cx.update(|w, cx| {
            page.update(cx, |s, cx| {
                let old = s.begin_capture(id, a, &rule);
                let current = s.begin_capture(id, a, &rule);
                let second = s.begin_capture(id, b, &rule);
                s.choose_environment(Some(b), w, cx);
                s.finish_capture(current, Ok("0".into()), w, cx);
                s.finish_capture(second, Ok("false".into()), w, cx);
                s.finish_capture(old, Ok("late".into()), w, cx);
            })
        });
        cx.run_until_parked();
        let stored = saved();
        assert_eq!(stored.active_environment, Some(b));
        for (env, value) in stored.environments.iter().zip(["0", "false"]) {
            assert_eq!(env.variables[0].value, Value::Text(value.into()));
            assert_eq!(env.captures["order_id"].updated.unwrap().0, id);
        }
        cx.update(|w, cx| {
            page.update(cx, |s, cx| {
                let older = s.begin_capture(id, a, &rule);
                let error = s.begin_capture(id, b, &rule);
                let mut next = s.library.clone();
                next.environments[0].variables[0].value = Value::Text("edited".into());
                s.write(next, w, cx, |_, result, _, _| result.unwrap());
                s.finish_capture(older, Ok("obsolete".into()), w, cx);
                s.finish_capture(error, Err("Missing path"), w, cx);
            })
        });
        cx.run_until_parked();
        let stored = saved();
        assert_eq!(
            stored.environments[0].variables[0].value,
            Value::Text("edited".into())
        );
        assert_eq!(
            stored.environments[1].variables[0].value,
            Value::Text("false".into())
        );
        assert!(stored.environments[1].captures["order_id"].failed);
        // A different writer owns the next revision.
        Store::open(&path).unwrap().0.save(&stored).unwrap();
        cx.update(|w, cx| {
            page.update(cx, |s, cx| {
                let ticket = s.begin_capture(id, a, &rule);
                s.finish_capture(ticket, Ok("lost".into()), w, cx);
            })
        });
        cx.run_until_parked();
        assert_eq!(saved(), stored);
        cx.update(|_, cx| {
            let s = page.read(cx);
            assert!(s.captures.error(id, a).unwrap().contains("storage"));
            assert!(s.library.environments[0].captures["order_id"].failed);
            assert_eq!(
                s.library.environments[0].variables[0].value,
                Value::Text("edited".into())
            );
        });
    }
}
