//! Saved templates and navigation. Responses, tasks and editor state stay in memory.
mod captures;
pub use captures::*;
pub mod search;
mod template;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};
pub use template::*;
pub use uuid::Uuid as Id;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    Get,
    #[default]
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl Method {
    pub fn is_write(self) -> bool {
        !matches!(self, Self::Get | Self::Head | Self::Options)
    }

    pub const ALL: [Self; 7] = [
        Self::Get,
        Self::Post,
        Self::Put,
        Self::Patch,
        Self::Delete,
        Self::Head,
        Self::Options,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    Json,
    Text,
    Form,
    Multipart,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Case {
    pub id: Id,
    pub name: String,
    pub body: String,
    pub format: Format,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub needs_target_check: bool,
    #[serde(default)]
    pub fields: Fields,
    pub method: Method,
    pub url: String,
    pub cases: Vec<Case>,
    pub selected: Id,
}

impl Request {
    pub fn new(method: Method, url: String) -> Self {
        let selected = Id::new_v4();
        Self {
            needs_target_check: false,
            fields: Fields::default(),
            method,
            url,
            selected,
            cases: vec![Case {
                id: selected,
                name: "Standard".into(),
                body: String::new(),
                format: Format::Json,
            }],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Collection,
    Folder,
    Request(Arc<Request>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: Id,
    pub parent: Option<Id>,
    pub name: String,
    pub kind: Kind,
}

impl Entry {
    pub fn new(name: &str, parent: Option<Id>, kind: Kind) -> Self {
        Self {
            id: Id::new_v4(),
            name: name.trim().into(),
            parent,
            kind,
        }
    }

    pub fn request(&self) -> Option<&Request> {
        match &self.kind {
            Kind::Request(request) => Some(request),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    #[serde(default)]
    pub preferences: Preferences,
    #[serde(default)]
    pub environments: Vec<Environment>,
    #[serde(default)]
    pub active_environment: Option<Id>,
    #[serde(default)]
    pub collection_auth: std::collections::BTreeMap<Id, Auth>,
    pub entries: Vec<Entry>,
    pub tabs: Vec<Id>,
    pub active: Option<Id>,
    pub recent: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub restore_tabs: bool,
    pub font_size: u8,
    pub vim: bool,
    pub send_key: Option<String>,
    pub review_key: Option<String>,
    pub network: Network,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            restore_tabs: true,
            font_size: 14,
            vim: false,
            send_key: None,
            review_key: None,
            network: Network::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    pub timeout: u16,
    pub follow_redirects: bool,
    pub send_cookies: bool,
    #[serde(skip)]
    pub local_tls_exception: Option<String>,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            timeout: 30,
            follow_redirects: false,
            send_cookies: true,
            local_tls_exception: None,
        }
    }
}

impl Network {
    pub fn validate(&self) -> Check<()> {
        if !(1..=300).contains(&self.timeout) {
            return Err("Timeout must be 1–300 seconds.");
        }
        Ok(())
    }
}

impl Library {
    pub fn get(&self, id: Id) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn remember(&mut self, id: Id) {
        self.recent.retain(|&old| old != id);
        self.recent.insert(0, id);
        self.recent.truncate(10);
    }

    pub fn upsert(&mut self, entry: Entry) {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    /// Entries are stored parent-first. Requiring a previously seen parent also rejects cycles.
    pub fn validate(&self) -> Result<(), &'static str> {
        self.preferences.network.validate()?;
        if !(12..=22).contains(&self.preferences.font_size) {
            return Err("Editor size must be 12–22 px.");
        }
        let mut ids = HashSet::new();
        let mut environments = HashSet::new();
        for env in &self.environments {
            if !ids.insert(env.id) || !environments.insert(&env.name) {
                return Err("Environment names and IDs must be unique.");
            }
            env.validate()?;
        }
        if self.active_environment.is_some_and(|id| !ids.contains(&id)) {
            return Err("Missing active environment.");
        }
        let mut names = HashSet::new();
        let mut containers = HashSet::new();
        let mut requests = HashSet::new();
        for entry in &self.entries {
            if !ids.insert(entry.id) {
                return Err("Duplicate workspace ID.");
            }
            if entry.name.trim().is_empty() || entry.name.trim() != entry.name {
                return Err("Enter a name.");
            }
            if !names.insert((entry.parent, &entry.name)) {
                return Err("This location already has an item with that name.");
            }
            if entry.parent.is_some_and(|id| !containers.contains(&id)) {
                return Err("Choose an existing collection or folder.");
            }
            match &entry.kind {
                Kind::Collection if entry.parent.is_some() => {
                    return Err("Collections must be at the top level.");
                }
                Kind::Folder if entry.parent.is_none() => {
                    return Err("Choose a parent for this folder.");
                }
                Kind::Folder | Kind::Collection => {
                    containers.insert(entry.id);
                }
                Kind::Request(request) => {
                    if let Some(rule) = &request.fields.capture {
                        rule.validate()?;
                    }
                    requests.insert(entry.id);
                    let mut labels = HashSet::new();
                    for case in &request.cases {
                        if !ids.insert(case.id)
                            || case.name.trim().is_empty()
                            || !labels.insert(case.name.trim())
                        {
                            return Err("Each payload needs a unique ID and name.");
                        }
                    }
                    if !request.cases.iter().any(|case| case.id == request.selected) {
                        return Err("Missing selected payload.");
                    }
                }
            }
        }
        for list in [&self.tabs, &self.recent] {
            let mut seen = HashSet::new();
            if list
                .iter()
                .any(|id| !requests.contains(id) || !seen.insert(id))
            {
                return Err("Invalid request list.");
            }
        }
        if self.active.is_some_and(|id| !self.tabs.contains(&id)) {
            return Err("Invalid active tab.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_need_a_real_parent_and_unique_sibling_names() {
        let mut library = Library::default();
        let root = Entry::new("API", None, Kind::Collection);
        let folder = Entry::new("Orders", Some(root.id), Kind::Folder);
        library.upsert(folder.clone());
        assert!(library.validate().is_err());
        library.entries.insert(0, root.clone());
        library.upsert(Entry::new("Orders", Some(folder.id), Kind::Folder));
        library.validate().unwrap();
        library.upsert(Entry::new(" Orders ", Some(root.id), Kind::Folder));
        assert!(library.validate().is_err());
    }

    #[test]
    fn reject_invalid_tabs_and_empty_payload_sets() {
        let mut library = Library::default();
        library.tabs.push(Id::new_v4());
        assert!(library.validate().is_err());
        library.tabs.clear();
        let mut request = Request::new(Method::Get, String::new());
        request.cases.clear();
        library.upsert(Entry::new("test", None, Kind::Request(request.into())));
        assert!(library.validate().is_err());
    }
}
