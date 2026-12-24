//! A snapshot of saved request labels and paths. No environment resolution or body access.
use crate::{Id, Kind, Library, Method, sensitive};
use std::collections::HashMap;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Best,
    Name,
    Recent,
}

#[derive(Default)]
pub struct Filters {
    pub collection: Option<Id>,
    pub method: Option<Method>,
    pub sort: Sort,
}

pub struct Row {
    pub id: Id,
    pub method: Method,
    pub name: String,
    pub path: String,
    pub trail: String,
    collection: Option<Id>,
    recent: usize,
    name_key: String,
    path_key: String,
}

pub struct Search {
    rows: Vec<Row>,
    query: String,
    matches: Vec<usize>,
    selected: usize,
}

impl Search {
    pub fn new(library: &Library) -> Self {
        // A validated library is parent-first. Walk it once, independent of tree expansion.
        let mut folders = HashMap::<Id, (Id, String)>::new();
        let mut rows = Vec::new();
        for entry in &library.entries {
            let parent = entry.parent.and_then(|id| folders.get(&id));
            match &entry.kind {
                Kind::Collection | Kind::Folder => {
                    let folder = match parent {
                        Some((id, trail)) => (*id, format!("{trail} / {}", entry.name)),
                        None => (entry.id, entry.name.clone()),
                    };
                    folders.insert(entry.id, folder);
                }
                Kind::Request(request) => {
                    let path = search_path(&request.url);
                    rows.push(Row {
                        id: entry.id,
                        method: request.method,
                        name_key: entry.name.to_lowercase(),
                        name: entry.name.clone(),
                        path_key: path.to_lowercase(),
                        path,
                        trail: parent.map_or_else(|| "Local".into(), |(_, t)| t.clone()),
                        collection: parent.map(|p| p.0),
                        recent: library
                            .recent
                            .iter()
                            .position(|id| *id == entry.id)
                            .unwrap_or(usize::MAX),
                    });
                }
            }
        }
        Self {
            rows,
            query: String::new(),
            matches: vec![],
            selected: 0,
        }
    }

    pub fn has_requests(&self) -> bool {
        !self.rows.is_empty()
    }

    pub fn update(&mut self, query: &str, filters: &Filters) {
        let query = query.trim().to_lowercase();
        let previous = self.current().filter(|_| self.query == query).map(|r| r.id);
        let recent_only = query.is_empty()
            && filters.method.is_none()
            && filters.collection.is_none()
            && filters.sort == Sort::Best
            && self.rows.iter().any(|r| r.recent != usize::MAX);
        self.matches.clear();
        let mut ranked = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            if (recent_only && row.recent == usize::MAX)
                || filters
                    .collection
                    .is_some_and(|id| row.collection != Some(id))
                || filters.method.is_some_and(|m| m != row.method)
            {
                continue;
            }
            let by_name = row.name_key.contains(&query);
            if by_name || row.path_key.contains(&query) {
                ranked.push((index, !by_name));
            }
        }
        match filters.sort {
            Sort::Best => ranked.sort_by_key(|&(i, path_only)| (path_only, self.rows[i].recent)),
            Sort::Name => ranked.sort_by_key(|&(i, _)| &self.rows[i].name_key),
            Sort::Recent => ranked.sort_by_key(|&(i, _)| self.rows[i].recent),
        }
        self.matches.extend(ranked.into_iter().map(|(i, _)| i));
        self.query = query;
        self.selected = self
            .matches
            .iter()
            .position(|&i| Some(self.rows[i].id) == previous)
            .unwrap_or(0);
    }

    pub fn count(&self) -> usize {
        self.matches.len()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn row(&self, index: usize) -> &Row {
        &self.rows[self.matches[index]]
    }

    pub fn current(&self) -> Option<&Row> {
        self.matches.get(self.selected).map(|&i| &self.rows[i])
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn move_by(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.count().saturating_sub(1));
    }
}

// Keep literal route names and template placeholders. Do not parse a resolved URL:
// it would expose the host and replace the placeholders users want to find.
fn search_path(url: &str) -> String {
    let base = url.trim().split(['?', '#']).next().unwrap_or_default();
    let path = if base.starts_with('/') && !base.starts_with("//") {
        base
    } else {
        let authority = base
            .split_once("://")
            .map_or(base.trim_start_matches("//"), |(_, a)| a);
        authority.find('/').map_or("/", |i| &authority[i..])
    };
    let mut result = String::new();
    let mut hide_next = false;
    for part in path.split('/').skip(1) {
        result.push('/');
        if part.is_empty() {
            continue;
        }
        let placeholder = part.starts_with("{{") && part.ends_with("}}");
        let redact = (hide_next && !placeholder)
            || part.contains(['=', ';', '@', '%', '\\'])
            || part.chars().any(char::is_whitespace)
            || part.matches('.').count() >= 2
            || (!placeholder && part.len() >= 32)
            || ["sk_", "ghp_", "github_pat_"]
                .iter()
                .any(|p| part.starts_with(p));
        result.push_str(if redact { "…" } else { part });
        hide_next = !placeholder && (sensitive(part) || part.eq_ignore_ascii_case("bearer"));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Entry, Field, Request};

    #[test]
    fn private_request_data_is_neither_displayed_nor_searchable() {
        let mut library = Library::default();
        let mut request = Request::new(Method::Get,
            "https://private-host/orders/{{order_id}}/token/private-key?query=private-query#private-fragment".into());
        request
            .fields
            .headers
            .push(Field::new("X-Test", "private-header"));
        request.cases[0].body = "private-body".into();
        library.upsert(Entry::new("Get order", None, Kind::Request(request.into())));
        let mut search = Search::new(&library);
        search.update("private", &Filters::default());
        assert!(search.current().is_none());
        search.update("/ORDERS/{{order_id}}", &Filters::default());
        assert_eq!(
            search.current().unwrap().path,
            "/orders/{{order_id}}/token/…"
        );
        assert_eq!(search_path("{{host}}/v1/orders?x=1"), "/v1/orders");
        assert_eq!(search_path("https://localhost/eyJabc.eyJdef.ghi"), "/…");
        assert_eq!(search_path("/token/{{id}}/sk_example"), "/token/{{id}}/…");
        assert_eq!(search_path("/users/42#private"), "/users/42");
        assert_eq!(search_path("//user:pass@host"), "/");
    }

    #[test]
    fn rank_filter_and_keep_selection_across_folders() {
        let mut library = Library::default();
        let collection = Entry::new("Store", None, Kind::Collection);
        let folder = Entry::new("Orders", Some(collection.id), Kind::Folder);
        let other = Entry::new("Other", None, Kind::Collection);
        library
            .entries
            .extend([collection.clone(), folder.clone(), other.clone()]);
        for (name, method, parent) in [
            ("List", Method::Get, other.id),
            ("Create order", Method::Post, folder.id),
            ("Preview order", Method::Post, folder.id),
            ("Cancel order", Method::Delete, folder.id),
        ] {
            let request = Request::new(method, "{{host}}/orders".into());
            library.upsert(Entry::new(
                name,
                Some(parent),
                Kind::Request(request.into()),
            ));
        }
        library.recent = [3, 5, 4].map(|i| library.entries[i].id).into();
        let mut search = Search::new(&library);
        let mut filters = Filters::default();
        search.update("", &filters);
        assert_eq!(search.count(), 3);
        assert_eq!(search.row(0).name, "List");
        search.update("OrDeR", &filters);
        assert_eq!(search.selected(), 0);
        assert_eq!(search.row(0).name, "Preview order");
        assert_eq!(search.row(3).name, "List");
        filters.collection = Some(collection.id);
        filters.method = Some(Method::Post);
        search.update("order", &filters);
        assert_eq!(search.count(), 2);
        assert_eq!(search.current().unwrap().trail, "Store / Orders");
        search.move_by(1);
        filters.sort = Sort::Name;
        search.update("order", &filters);
        assert_eq!(search.selected(), 0);
        assert_eq!(search.current().unwrap().name, "Create order");
        filters.sort = Sort::Recent;
        search.update("order", &filters);
        assert_eq!(search.selected(), 1);
        assert_eq!(search.row(0).name, "Preview order");
    }
}
