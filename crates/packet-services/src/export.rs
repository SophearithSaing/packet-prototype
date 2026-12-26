//! Render a portable document from saved templates. No target resolution, history or vault access.
mod openapi;
mod postman;
mod redact;
mod save;
pub use save::{Destination, default_directory, filename, suggested_stem};

use packet_core::{Auth, Check, Credential, Entry, Format, Id, Kind, Library, Request, Scheme};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version {
    V30,
    V31,
}

impl Version {
    pub fn label(self) -> &'static str {
        match self {
            Self::V30 => "3.0.3",
            Self::V31 => "3.1.0",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Postman { active_only: bool },
    OpenApi { version: Version, yaml: bool },
}

impl Target {
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Postman { .. } => ".postman_collection.json",
            Self::OpenApi { yaml: true, .. } => ".openapi.yaml",
            Self::OpenApi { yaml: false, .. } => ".openapi.json",
        }
    }
}

pub struct Collection {
    pub name: String,
    pub folders: usize,
    root: Id,
    entries: Vec<Entry>,
    inherited: Auth,
}

pub struct Document {
    pub text: Arc<str>,
    pub requests: usize,
    pub examples: usize,
    pub warnings: BTreeSet<&'static str>,
    pub conflicts: HashSet<Id>,
}

impl Collection {
    pub fn new(library: &Library, root: Id) -> Check<Self> {
        let entry = library
            .get(root)
            .filter(|e| e.kind == Kind::Collection)
            .ok_or("Choose a saved collection.")?;
        let mut parents = HashSet::from([root]);
        let mut entries = vec![];
        for child in &library.entries {
            if child.parent.is_some_and(|id| parents.contains(&id)) {
                if child.kind == Kind::Folder {
                    parents.insert(child.id);
                }
                entries.push(child.clone());
            }
        }
        Ok(Self {
            name: entry.name.clone(),
            folders: parents.len() - 1,
            root,
            entries,
            inherited: library
                .collection_auth
                .get(&root)
                .cloned()
                .unwrap_or_default(),
        })
    }

    pub fn requests(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.request().is_some())
    }

    /// Include folder names so requests with identical names can be distinguished.
    pub fn request_labels(&self) -> impl Iterator<Item = (Id, String)> + '_ {
        let folders = self
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Folder)
            .map(|e| (e.id, e))
            .collect::<HashMap<_, _>>();
        self.requests().map(move |entry| {
            let mut path = vec![entry.name.as_str()];
            let mut parent = entry.parent;
            while let Some(folder) = parent.and_then(|id| folders.get(&id)) {
                path.push(&folder.name);
                parent = folder.parent;
            }
            path.reverse();
            (
                entry.id,
                format!(
                    "{}  {}",
                    entry.request().unwrap().method.label(),
                    path.join(" / ")
                ),
            )
        })
    }

    /// Tab selection is navigation, so it can differ from the saved selection
    /// even in an otherwise clean editor. Only use a case present on disk.
    pub fn select_payload(&mut self, request: Id, selected: Id) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == request)
            && let Kind::Request(req) = &mut entry.kind
            && req.selected != selected
            && req.cases.iter().any(|case| case.id == selected)
        {
            Arc::make_mut(req).selected = selected;
        }
    }

    pub fn render(&self, target: Target, excluded: &HashSet<Id>) -> Check<Document> {
        let mut output = Document {
            text: "".into(),
            requests: 0,
            examples: 0,
            warnings: BTreeSet::new(),
            conflicts: HashSet::new(),
        };
        let mut folders = HashMap::new();
        let mut requests = vec![];
        for entry in &self.entries {
            let parent = entry.parent.ok_or("Invalid collection hierarchy.")?;
            let name = output.label(&entry.name);
            if let Some(saved) = entry.request() {
                if excluded.contains(&entry.id) {
                    continue;
                }
                let mut req = saved.clone();
                if req.fields.capture.take().is_some() {
                    output
                        .warnings
                        .insert("Response capture rules are local and will be omitted.");
                }
                if matches!(target, Target::Postman { active_only: true }) {
                    req.cases.retain(|c| c.id == req.selected);
                }
                req.fields.auth = req.fields.effective_auth(&self.inherited).clone();
                if req.fields.auth.scheme == Scheme::Jwt {
                    req.fields.auth = Auth {
                        scheme: Scheme::Bearer,
                        ..Default::default()
                    };
                    output.warnings.insert(
                        "JWT becomes Bearer {{token}}. Signing keys and claims are omitted.",
                    );
                }
                output.sanitize(&mut req)?;
                requests.push(Item {
                    id: entry.id,
                    parent,
                    name,
                    req,
                });
            } else {
                folders.insert(entry.id, (parent, name));
            }
        }
        if requests.is_empty() {
            return Err("Include at least one saved request.");
        }
        let name = output.label(&self.name);
        let doc = match target {
            Target::Postman { .. } => {
                postman::collection(self, name, &folders, requests, &mut output)?
            }
            Target::OpenApi { version, .. } => {
                openapi::collection(name, version, &folders, requests, &mut output)?
            }
        };
        if !output.conflicts.is_empty() {
            return Ok(output);
        }
        let mut text = if matches!(target, Target::OpenApi { yaml: true, .. }) {
            serde_saphyr::to_string(&doc).map_err(|_| "Could not encode YAML.")?
        } else {
            serde_json::to_string_pretty(&doc).map_err(|_| "Could not encode JSON.")?
        };
        if !text.ends_with('\n') {
            text.push('\n');
        }
        if let Target::OpenApi { version, yaml } = target {
            openapi::validate(&text, version, yaml, &doc)?;
        }
        output.text = text.into();
        Ok(output)
    }
}

type Folders = HashMap<Id, (Id, String)>;

struct Item {
    id: Id,
    parent: Id,
    name: String,
    req: Request,
}

fn credential(auth: &Auth) -> String {
    match &auth.credential {
        Credential::Variable(key) => format!("{{{{{key}}}}}"),
        _ => match auth.scheme {
            Scheme::Basic => "{{password}}",
            Scheme::Bearer => "{{token}}",
            _ => "{{api_key}}",
        }
        .into(),
    }
}
