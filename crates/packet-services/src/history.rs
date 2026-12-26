//! Only the redacted template and outcome cross the SQLite boundary. A small
//! in-memory cache keeps richer previews until eviction or application exit.
use crate::{Authorized, Check, Reply};
use packet_core::{Auth, Environment, Id, Request, sensitive};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const ERROR: &str = "Could not access request history.";
const CAP: i64 = 200;
const MAX_PREVIEW: usize = 128 * 1024;

#[derive(Clone)]
pub struct History(Arc<Mutex<Database>>);

struct Database {
    path: PathBuf,
    cache: VecDeque<Arc<Record>>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: Id,
    pub name: String,
    pub environment: Option<Id>,
    pub target: String,
    pub origin: String,
    #[serde(default)]
    pub redacted_url: String,
    pub request: Request,
    pub status: String,
    pub elapsed_ms: u128,
    pub bytes: usize,
    pub headers: Vec<(String, String)>,
    pub media_type: String,
    pub request_omission: Option<String>,
    pub response_omission: String,
    #[serde(skip)]
    pub response: Option<String>,
    #[serde(skip)]
    pub day: String,
    #[serde(skip)]
    pub time: String,
}

pub struct Capture {
    started: Instant,
    timestamp: i64,
    record: Record,
    private: bool,
}

fn reference(text: &str) -> bool {
    text.strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .is_some_and(|s| !s.is_empty() && !s.contains(['{', '}']))
}

fn mask_json(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            for (key, value) in fields {
                if sensitive(key)
                    || matches!(
                        key.to_ascii_lowercase().as_str(),
                        "key" | "session" | "pwd" | "pass"
                    )
                {
                    if !value.as_str().is_some_and(reference) {
                        *value = "REDACTED".into();
                    }
                } else {
                    mask_json(value);
                }
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(mask_json),
        _ => {}
    }
}

fn masked_json(text: &str) -> Option<String> {
    if text.len() > MAX_PREVIEW {
        return None;
    }
    let mut value = serde_json::from_str(text).ok()?;
    mask_json(&mut value);
    serde_json::to_string(&value).ok()
}

impl Capture {
    pub fn new(
        name: String,
        mut request: Request,
        inherited: &Auth,
        env: Option<&Environment>,
        approved: &Authorized,
    ) -> Self {
        let prepared = &approved.0;
        request.cases.retain(|case| case.id == request.selected);
        request.fields.auth = request.fields.effective_auth(inherited).clone();
        request.fields.sync_url(&request.url);
        let mut removed = false;
        if request.fields.auth.scheme == packet_core::Scheme::Jwt {
            request.fields.auth.credential = packet_core::Credential::Missing;
            request.fields.auth.jwt = None;
            removed = true;
        }
        if request.fields.auth.scheme == packet_core::Scheme::Basic
            && !reference(&request.fields.auth.name)
        {
            request.fields.auth.name.clear();
            removed = true;
        }
        for rows in [&mut request.fields.headers, &mut request.fields.params] {
            rows.retain(|row| row.enabled);
            for row in rows {
                if !row.value.is_empty() && !reference(&row.value) {
                    row.value.clear();
                    removed = true;
                }
            }
        }
        let base = request.url.split(['?', '#']).next().unwrap_or_default();
        request.url = request.fields.display_url(base);
        // The destination resolver forbids secrets in the origin and path.
        // Query names as well as values can contain secret substitutions.
        let mut display = request.fields.clone();
        for row in &mut display.params {
            if row.equals {
                row.value = "REDACTED".into();
            }
        }
        if display.auth.scheme == packet_core::Scheme::QueryKey {
            display
                .params
                .push(packet_core::Field::new(&display.auth.name, "REDACTED"));
        }
        let redacted_url =
            display.display_url(&prepared.resolved.url[..url::Position::BeforeQuery]);
        let private = request.fields.capture.take().is_some()
            || prepared.resolved.query_credentials
            || prepared.cookies.as_ref().is_some_and(|s| !s.is_empty())
            || request.fields.auth.header().is_some()
            || request
                .fields
                .headers
                .iter()
                .any(|h| sensitive(&h.name) || h.value.contains("{{"))
            || request.cases[0].body.contains("{{");
        let mut omission = removed.then(|| {
            "Literal query, header or sign-in values were omitted for privacy.".to_owned()
        });
        let case = &mut request.cases[0];
        if !case.body.is_empty() {
            if case.body.len() > MAX_PREVIEW {
                case.body.clear();
                omission = Some("Request body exceeded the 128 KiB history limit.".into());
            } else if let Some(masked) = masked_json(&case.body) {
                if serde_json::from_str::<serde_json::Value>(&case.body).ok()
                    != serde_json::from_str(&masked).ok()
                {
                    case.body = masked;
                    omission = Some("Sensitive JSON fields were masked.".into());
                }
            } else {
                case.body.clear();
                omission = Some("Unstructured request body omitted for privacy.".into());
            }
        }
        Self {
            started: Instant::now(),
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64,
            private,
            record: Record {
                id: Id::new_v4(),
                name,
                request,
                environment: env.map(|e| e.id),
                target: env.map_or("No environment", |e| &e.name).into(),
                origin: prepared.resolved.url.origin().ascii_serialization(),
                redacted_url,
                status: String::new(),
                elapsed_ms: 0,
                bytes: 0,
                headers: vec![],
                media_type: String::new(),
                request_omission: omission,
                response_omission: "Response bodies are kept only in memory.".into(),
                response: None,
                day: String::new(),
                time: String::new(),
            },
        }
    }

    pub fn finish(mut self, history: &History, result: &Check<Reply>) -> Check<()> {
        let row = &mut self.record;
        row.elapsed_ms = self.started.elapsed().as_millis();
        match result {
            Ok(reply) => {
                row.elapsed_ms = reply.elapsed_ms;
                row.status = reply.status.clone();
                row.bytes = reply.bytes();
                row.media_type = match reply.media_type.as_str() {
                    "application/json" | "text/plain" | "text/html" | "application/xml" => {
                        reply.media_type.clone()
                    }
                    _ => "Other".into(),
                };
                row.headers = reply
                    .headers
                    .iter()
                    .map(|(name, _)| (name.clone(), "REDACTED".into()))
                    .collect();
                if reply.data.is_empty() {
                    row.response_omission = "Empty response body.".into();
                } else if row.bytes > MAX_PREVIEW {
                    row.response_omission = "Response exceeded the 128 KiB history limit.".into();
                } else if self.private {
                    row.response_omission = "Response omitted because the request used credentials, cookies or substitutions.".into();
                } else if let Some(text) = reply.text().and_then(masked_json) {
                    row.response = Some(text);
                } else {
                    row.response_omission = "Non-JSON response omitted for privacy.".into();
                }
            }
            Err(message) => {
                row.status = "Failed".into();
                row.response_omission = message.to_string();
            }
        }
        history.insert(self.timestamp, self.record)
    }
}

impl Database {
    fn open(&self) -> Check<Connection> {
        let db = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|_| ERROR)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS history(id TEXT PRIMARY KEY, sent INTEGER NOT NULL, data TEXT NOT NULL)").map_err(|_|ERROR)?;
        Ok(db)
    }
}

impl History {
    pub(crate) fn new(path: &Path) -> Self {
        Self(Arc::new(Mutex::new(Database {
            path: path.to_owned(),
            cache: VecDeque::new(),
        })))
    }

    fn insert(&self, timestamp: i64, record: Record) -> Check<()> {
        let mut disk = record.clone();
        let case = &mut disk.request.cases[0];
        if !case.body.is_empty() {
            case.body.clear();
            disk.request_omission = Some("Request bodies are kept only in memory.".into());
        }
        let data = serde_json::to_string(&disk).map_err(|_| ERROR)?;
        let mut state = self.0.lock().map_err(|_| ERROR)?;
        let mut db = state.open()?;
        let tx = db.transaction().map_err(|_| ERROR)?;
        tx.execute(
            "INSERT INTO history VALUES (?1,?2,?3)",
            params![record.id.to_string(), timestamp, data],
        )
        .map_err(|_| ERROR)?;
        tx.execute("DELETE FROM history WHERE rowid IN (SELECT rowid FROM history ORDER BY sent DESC,rowid DESC LIMIT -1 OFFSET ?1)",[CAP]).map_err(|_|ERROR)?;
        tx.commit().map_err(|_| ERROR)?;
        state.cache.push_front(Arc::new(record));
        state.cache.truncate(20);
        Ok(())
    }

    pub fn list(&self) -> Check<Vec<Record>> {
        let state = self.0.lock().map_err(|_| ERROR)?;
        let db = state.open()?;
        let mut stmt=db.prepare("SELECT data, CASE date(sent/1000,'unixepoch','localtime')
          WHEN date('now','localtime') THEN 'Today' WHEN date('now','localtime','-1 day') THEN 'Yesterday'
          ELSE date(sent/1000,'unixepoch','localtime') END, strftime('%H:%M',sent/1000,'unixepoch','localtime')
          FROM history ORDER BY sent DESC,rowid DESC LIMIT ?1").map_err(|_|ERROR)?;
        let mut rows = stmt.query([CAP]).map_err(|_| ERROR)?;
        let mut entries = vec![];
        while let Some(row) = rows.next().map_err(|_| ERROR)? {
            let data: String = row.get(0).map_err(|_| ERROR)?;
            let mut item: Record = serde_json::from_str(&data).map_err(|_| ERROR)?;
            if item.request.cases.len() != 1 || item.request.cases[0].id != item.request.selected {
                return Err(ERROR);
            }
            if let Some(session) = state.cache.iter().find(|s| s.id == item.id) {
                item = (**session).clone();
            }
            item.day = row.get(1).map_err(|_| ERROR)?;
            item.time = row.get(2).map_err(|_| ERROR)?;
            entries.push(item);
        }
        Ok(entries)
    }

    pub fn delete(&self, id: Option<Id>) -> Check<()> {
        let mut state = self.0.lock().map_err(|_| ERROR)?;
        let db = state.open()?;
        db.execute(
            "DELETE FROM history WHERE ?1 IS NULL OR id=?1",
            [id.map(|key| key.to_string())],
        )
        .map_err(|_| ERROR)?;
        state
            .cache
            .retain(|entry| id.is_some_and(|id| id != entry.id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Prepared, credentials::Vault, storage::Store};
    use packet_core::{Field, Method, Target};

    #[test]
    fn history_excludes_private_values_and_deletes_independently() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let (store, library) = Store::open(&path).unwrap();
        let mut request = Request::new(
            Method::Post,
            "http://localhost/orders?q=private-query".into(),
        );
        request
            .fields
            .headers
            .push(Field::new("X-Test", "private-header"));
        request.cases[0].body = r#"{"password":"private-body","qty":1}"#.into();
        let auth = Auth::default();
        let approved = Prepared::new(
            &request,
            Target {
                environment: None,
                credentials: &Vault,
            },
            &auth,
            Default::default(),
        )
        .unwrap()
        .authorize(false)
        .unwrap();
        let result = Ok(Reply {
            captures: Default::default(),
            status: "422 Unprocessable Content".into(),
            elapsed_ms: 5,
            media_type: "application/json".into(),
            data: br#"{"token":"private-token","reason":"invalid"}"#.to_vec(),
            headers: vec![("set-cookie".into(), "sid=private-cookie".into())],
        });
        for _ in 0..2 {
            Capture::new("Orders".into(), request.clone(), &auth, None, &approved)
                .finish(&store.history, &result)
                .unwrap();
        }
        let session = store.history.list().unwrap();
        assert_eq!(session.len(), 2);
        assert_eq!(
            session[0].redacted_url,
            "http://localhost/orders?q=REDACTED"
        );
        assert!(session[0].response.as_ref().unwrap().contains("invalid"));
        assert!(!session[0].response.as_ref().unwrap().contains("private-"));
        let (reopened, saved) = Store::open(&path).unwrap();
        assert_eq!(saved, library);
        let rows = reopened.history.list().unwrap();
        assert!(rows[0].response.is_none() && rows[0].request.cases[0].body.is_empty());
        assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("private-"));
        reopened.history.delete(Some(rows[0].id)).unwrap();
        assert_eq!(reopened.history.list().unwrap().len(), 1);
        reopened.history.delete(None).unwrap();
        assert!(reopened.history.list().unwrap().is_empty());
    }
}
