//! Local collection conversion. The preview owns only sanitized Packet templates.
mod openapi;
mod postman;

use packet_core::{
    Auth, Check, Credential, Entry, Field, Format, Id, Kind, Library, Method, Request, Scheme,
    sensitive,
};
use serde_json::Value as Json;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::Read,
    path::Path,
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const TOO_LARGE: &str = "Choose a collection of at most 8 MiB.";
const READ_ERROR: &str = "Could not read the local file. Check its permissions.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Postman,
    OpenApi,
}

pub struct Preview {
    pub source: Source,
    pub bytes: usize,
    pub requests: usize,
    pub folders: Vec<(String, usize)>,
    pub warnings: BTreeMap<&'static str, usize>,
    pub variables: BTreeSet<String>,
    pub servers: Vec<String>,
    entries: Vec<Entry>,
}

impl Preview {
    pub fn name(&self) -> &str {
        &self.entries[0].name
    }

    pub fn validate(&self, library: &Library, name: &str) -> Check<()> {
        if self.requests == 0 {
            return Err("No usable requests found in this file.");
        }
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("Enter a collection name.");
        }
        if library
            .entries
            .iter()
            .any(|e| e.parent.is_none() && e.name == name)
        {
            return Err("That name is already in use. Choose another name.");
        }
        Ok(())
    }

    pub fn prepare(
        &self,
        library: &Library,
        name: &str,
        server: Option<usize>,
    ) -> Check<(Library, Id)> {
        self.validate(library, name)?;
        let mut next = library.clone();
        let mut root = self.entries[0].clone();
        root.name = name.trim().into();
        let id = root.id;
        next.entries.push(root);
        let base = server
            .map(|i| self.servers.get(i).ok_or("Choose a valid server."))
            .transpose()?;
        for mut entry in self.entries[1..].iter().cloned() {
            if let (Some(base), Kind::Request(request)) = (base, &mut entry.kind) {
                let request = std::sync::Arc::make_mut(request);
                request.url = request.url.replacen("{{base_url}}", base, 1);
            }
            next.entries.push(entry);
        }
        next.validate()?;
        Ok((next, id))
    }
}

pub fn load(path: &Path) -> Result<Preview, String> {
    let metadata = path.metadata().map_err(|_| READ_ERROR)?;
    if !metadata.is_file() {
        return Err("Choose one regular file.".into());
    }
    if metadata.len() > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    let mut text = String::new();
    File::open(path)
        .map_err(|_| READ_ERROR)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Use a UTF-8 JSON or YAML file.")?;
    if text.len() as u64 > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    parse(text.trim_start_matches('\u{feff}'))
}

fn parse(text: &str) -> Result<Preview, String> {
    let json = text.trim_start().starts_with(['{', '[']);
    let doc: Json = if json {
        serde_json::from_str(text).or_else(|e| {
            // YAML flow mappings may also begin with a brace. Postman is JSON only.
            if let Ok(doc) = serde_saphyr::from_str::<Json>(text)
                && doc.get("openapi").is_some()
            {
                return Ok(doc);
            }
            Err(format!(
                "Invalid JSON at line {}, column {}.",
                e.line(),
                e.column()
            ))
        })?
    } else {
        serde_saphyr::from_str(text).map_err(|e| {
            let (line, col) = e.location().map_or((1, 1), |l| (l.line(), l.column()));
            format!("Invalid YAML at line {line}, column {col}.")
        })?
    };
    if doc.get("openapi").is_some() {
        let mut builder = Builder::new(Source::OpenApi, text.len(), string(&doc["info"]["title"]));
        openapi::convert(&doc, &mut builder)?;
        return Ok(builder.finish());
    }
    if !json {
        return Err("Expected OpenAPI 3.0 or 3.1 at openapi. Postman files must use JSON.".into());
    }
    let mut builder = Builder::new(Source::Postman, text.len(), string(&doc["info"]["name"]));
    postman::convert(&doc, &mut builder)?;
    Ok(builder.finish())
}

fn string(value: &Json) -> &str {
    value.as_str().unwrap_or_default()
}

fn array(value: &Json) -> &[Json] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn method(name: &str) -> Option<Method> {
    Method::ALL
        .into_iter()
        .find(|m| m.label().eq_ignore_ascii_case(name))
}

pub(crate) fn reference(value: &str) -> Option<&str> {
    let key = value.trim().strip_prefix("{{")?.strip_suffix("}}")?.trim();
    (!key.is_empty() && !key.contains(['{', '}', '\r', '\n'])).then_some(key)
}

fn valid_address(base: &str) -> bool {
    if base.contains(['@', '\\', '\r', '\n', '?', '#']) {
        return false;
    }
    let address = base
        .strip_prefix("https://")
        .or_else(|| base.strip_prefix("http://"));
    if address.is_none() && !base.starts_with("{{") {
        return false;
    }
    let mut parts = address.unwrap_or(base).split('/');
    let host = parts.next().unwrap_or_default();
    if host.is_empty() || host.contains(' ') || (address.is_none() && !host.contains("}}")) {
        return false;
    }
    if !base.contains("{{") && url::Url::parse(base).is_err() {
        return false;
    }
    let mut redact = false;
    for part in parts {
        if reference(part).is_none()
            && !part.starts_with(':')
            && (redact || literal_secret(part) || part.contains([';', '=']))
        {
            return false;
        }
        redact = private(part);
    }
    true
}

fn safe_text(text: &str) -> bool {
    !text
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-'))
        .any(|word| private(word) || literal_secret(word))
        && !literal_secret(text)
}

pub(crate) fn private(name: &str) -> bool {
    let key = name.to_ascii_lowercase().replace(['-', '_', ' '], "");
    sensitive(name)
        || matches!(
            key.as_str(),
            "key" | "auth" | "pass" | "pwd" | "sig" | "jwt" | "bearer"
        )
        || [
            "credential",
            "privatekey",
            "signingkey",
            "encryptionkey",
            "passphrase",
            "signature",
            "session",
            "accesskey",
            "passwd",
            "apikey",
        ]
        .iter()
        .any(|k| key.contains(k))
}

pub(crate) fn literal_secret(value: &str) -> bool {
    let value = value.trim();
    [
        "bearer ",
        "basic ",
        "sk_",
        "sk-",
        "ghp_",
        "github_pat_",
        "eyJ",
        "-----BEGIN ",
    ]
    .iter()
    .any(|p| {
        value
            .get(..p.len())
            .is_some_and(|v| v.eq_ignore_ascii_case(p))
    })
}

const CREDENTIALS: &str = "Embedded credentials omitted";
const SKIPPED: &str = "Unsupported or invalid requests skipped";
const BODY: &str = "Unsupported or unsafe body data omitted";

struct Builder {
    preview: Preview,
    names: HashMap<(Id, String), usize>,
    remaining: usize,
}

impl Builder {
    fn new(source: Source, bytes: usize, name: &str) -> Self {
        Self {
            preview: Preview {
                source,
                bytes,
                requests: 0,
                folders: vec![],
                warnings: BTreeMap::new(),
                variables: BTreeSet::new(),
                servers: vec![],
                entries: vec![Entry::new(name, None, Kind::Collection)],
            },
            names: HashMap::new(),
            remaining: 32 * 1024 * 1024,
        }
    }

    fn root(&self) -> Id {
        self.preview.entries[0].id
    }

    fn warn(&mut self, warning: &'static str) {
        *self.preview.warnings.entry(warning).or_default() += 1;
    }

    fn add(&mut self, parent: Id, name: &str, kind: Kind) -> Check<Id> {
        if self.preview.entries.len() > 10_000 {
            return Err("A collection may contain at most 10,000 items.");
        }
        let name = name.trim().replace(['\r', '\n'], " ");
        let name = if name.is_empty() { "Untitled" } else { &name };
        let mut label = name.to_string();
        while self.names.contains_key(&(parent, label.clone())) {
            let suffix = self.names.get_mut(&(parent, name.to_string())).unwrap();
            *suffix += 1;
            label = format!("{name} ({suffix})");
        }
        self.names.insert((parent, label.clone()), 1);
        let entry = Entry::new(&label, Some(parent), kind);
        let id = entry.id;
        self.preview.entries.push(entry);
        Ok(id)
    }

    fn track(&mut self, text: &str) {
        for part in text.split("{{").skip(1) {
            if let Some((name, _)) = part.split_once("}}") {
                self.preview.variables.insert(name.trim().into());
            }
        }
    }

    fn request(&mut self, parent: Id, name: &str, mut req: Request) -> Check<()> {
        self.charge(
            serde_json::to_vec(&req)
                .map_err(|_| "Invalid request data.")?
                .len(),
        )?;
        req.needs_target_check = true;
        let auth = &req.fields.auth;
        for rows in [&mut req.fields.headers, &mut req.fields.params] {
            rows.retain(|f| {
                let conflict = matches!(auth.scheme, Scheme::HeaderKey | Scheme::QueryKey)
                    && f.name.eq_ignore_ascii_case(&auth.name);
                if conflict || !self.safe(&f.name, &f.value) {
                    if conflict {
                        self.warn(CREDENTIALS);
                    }
                    return false;
                }
                self.track(&f.value);
                self.track(&f.name);
                true
            });
        }
        req.url = req.fields.display_url(&req.url);
        if req.safe_to_store().is_err() {
            self.warn(SKIPPED);
            return Ok(());
        }
        if self.preview.source == Source::OpenApi {
            self.track(req.url.trim_start_matches("{{base_url}}"));
        } else {
            self.track(&req.url);
        }
        self.track(&auth.name);
        if let Credential::Variable(key) = &auth.credential {
            self.preview.variables.insert(key.clone());
        }
        if let Some(jwt) = &auth.jwt {
            self.track(&jwt.claims);
        }
        for case in &req.cases {
            self.track(&case.body);
        }
        self.add(parent, name, Kind::Request(req.into()))?;
        self.preview.requests += 1;
        Ok(())
    }

    fn charge(&mut self, size: usize) -> Check<()> {
        self.remaining = self
            .remaining
            .checked_sub(size)
            .ok_or("Expanded collection exceeds 32 MiB.")?;
        Ok(())
    }

    fn safe(&mut self, name: &str, value: &str) -> bool {
        if (private(name) || literal_secret(value))
            && !value.is_empty()
            && reference(value).is_none()
        {
            self.warn(CREDENTIALS);
            return false;
        }
        true
    }

    fn scrub(&mut self, value: &mut Json) {
        match value {
            Json::Object(map) => map.retain(|name, item| {
                if private(name) && reference(string(item)).is_none() {
                    self.warn(CREDENTIALS);
                    return false;
                }
                self.scrub(item);
                true
            }),
            Json::Array(items) => items.iter_mut().for_each(|v| self.scrub(v)),
            Json::String(s) if literal_secret(s) => {
                self.warn(CREDENTIALS);
                *value = Json::Null;
            }
            _ => {}
        }
    }

    fn finish(mut self) -> Preview {
        let mut counts = HashMap::<Id, usize>::new();
        for e in self.preview.entries.iter().rev() {
            let count = if e.request().is_some() {
                1
            } else {
                counts.get(&e.id).copied().unwrap_or(0)
            };
            if e.kind == Kind::Folder {
                self.preview.folders.push((e.name.clone(), count));
            }
            if let Some(parent) = e.parent {
                *counts.entry(parent).or_default() += count;
            }
        }
        self.preview.folders.reverse();
        self.preview
    }
}
