use super::*;
use crate::import::{literal_secret, private, reference};

const OMITTED: &str = "Possible inline secrets were removed. Review the preview before sharing.";
const INLINE: &str = "Review inline values in paths, fields and examples before sharing.";

fn suspicious(value: &str) -> bool {
    if reference(value).is_some() {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    literal_secret(value)
        || lower.contains("bearer ")
        || lower.contains("authorization: basic ")
        || lower.contains("private key-----")
        || value.split("://").skip(1).any(|url| {
            url.split(['/', '?', '#', ' '])
                .next()
                .is_some_and(|host| host.contains('@'))
        })
        || value
            .split([' ', '\n', '\r', '\t', '"', '\'', ':', '=', ',', ';', '&'])
            .any(|part| {
                literal_secret(part)
                    || part.starts_with("AKIA")
                    || part.starts_with("xoxb-")
                    || (part.len() >= 32
                        && part.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_')
                        }))
                    || (part.matches('.').count() == 2 && part.len() > 40)
            })
}

fn assignment(value: &str) -> bool {
    value.split(['\n', '&', ';', ',']).any(|part| {
        part.split_once([':', '=']).is_some_and(|(name, v)| {
            private(name.trim_matches([' ', '"', '{']))
                && reference(v.trim_matches([' ', '"'])).is_none()
        })
    })
}

pub(super) fn unsafe_label(value: &str) -> bool {
    suspicious(value) || assignment(value)
}

fn unsafe_text(value: &str) -> bool {
    let contains_private = |text: &str| {
        text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .any(private)
    };
    if unsafe_label(value) {
        return true;
    }
    // Ignore only the placeholder itself, even if the same key appears elsewhere.
    let mut rest = value;
    while let Some((prefix, tail)) = rest.split_once("{{") {
        if contains_private(prefix) {
            return true;
        }
        let Some((_, after)) = tail.split_once("}}") else {
            return true;
        };
        rest = after;
    }
    contains_private(rest)
}

impl Document {
    pub(super) fn label(&mut self, text: &str) -> String {
        if unsafe_label(text) {
            self.warnings.insert(OMITTED);
            "Redacted".into()
        } else {
            text.into()
        }
    }

    fn scrub(&mut self, value: &mut Json) {
        match value {
            Json::Object(map) => map.retain(|name, value| {
                if unsafe_label(name)
                    || (private(name) && value.as_str().and_then(reference).is_none())
                {
                    self.warnings.insert(OMITTED);
                    return false;
                }
                self.scrub(value);
                true
            }),
            Json::Array(values) => values.iter_mut().for_each(|v| self.scrub(v)),
            Json::String(text) if unsafe_label(text) => {
                self.warnings.insert(OMITTED);
                *value = Json::Null;
            }
            _ => {}
        }
    }

    fn keep(&mut self, name: &str, value: &str) -> bool {
        if unsafe_label(name)
            || name.to_ascii_lowercase().contains("cookie")
            || unsafe_label(value)
            || (private(name) && reference(value).is_none())
        {
            self.warnings.insert(OMITTED);
            return false;
        }
        if !value.is_empty() && reference(value).is_none() {
            self.warnings.insert(INLINE);
        }
        true
    }

    pub(super) fn sanitize(&mut self, req: &mut Request) -> Check<()> {
        // The saved URL is authoritative for enabled query rows, as in the editor.
        req.fields.sync_url(&req.url);
        let base = req.url.trim().split(['?', '#']).next().unwrap_or_default();
        let (scheme, address) = if let Some((s, rest)) = base.split_once("://") {
            if !matches!(s, "https" | "http") {
                return Err("Use HTTP or HTTPS for all selected requests.");
            }
            (format!("{s}://"), rest)
        } else {
            (String::new(), base)
        };
        let (host, path) = address.split_at(address.find('/').unwrap_or(address.len()));
        let host = if let Some((_, domain)) = host.rsplit_once('@') {
            self.warnings.insert(OMITTED);
            domain
        } else {
            host
        };
        if host.is_empty()
            || base.contains(['\r', '\n', '\\'])
            || (reference(host).is_none() && host.contains([' ', '%', '=']))
            || host.split('.').any(literal_secret)
        {
            return Err("Fix incomplete URLs or deselect those requests.");
        }
        let mut url = format!("{scheme}{host}");
        if !path.is_empty() {
            self.warnings.insert(INLINE);
        }
        let mut hide_next = false;
        for part in path.split('/').skip(1) {
            url.push('/');
            if part.is_empty() {
                continue;
            }
            if reference(part).is_none()
                && (hide_next || unsafe_label(part) || part.contains(['@', ';', '%', '=']))
            {
                url.push_str("{{redacted}}");
                self.warnings.insert(OMITTED);
            } else {
                url.push_str(part);
            }
            hide_next = private(part);
        }
        let auth = &mut req.fields.auth;
        if auth.scheme == Scheme::Basic && reference(&auth.name).is_none() {
            auth.name = "{{username}}".into();
            self.warnings.insert(OMITTED);
        }
        if matches!(auth.scheme, Scheme::HeaderKey | Scheme::QueryKey)
            && (unsafe_label(&auth.name) || auth.name.trim().is_empty())
        {
            return Err("Review the API key name before export.");
        }
        req.fields.headers.retain(|field| {
            if !field.enabled {
                self.warnings.insert("Disabled fields are omitted.");
                return false;
            }
            if field.name.eq_ignore_ascii_case("authorization") {
                self.warnings.insert(
                    "Manual authorization headers are omitted. Use Auth to export placeholders.",
                );
                return false;
            }
            if auth.scheme == Scheme::HeaderKey && field.name.eq_ignore_ascii_case(&auth.name) {
                self.warnings.insert(OMITTED);
                return false;
            }
            self.keep(&field.name, &field.value)
        });
        req.fields.params.retain(|field| {
            if !field.enabled {
                self.warnings.insert("Disabled fields are omitted.");
                return false;
            }
            if auth.scheme == Scheme::QueryKey && field.name == auth.name {
                self.warnings.insert(OMITTED);
                return false;
            }
            self.keep(&field.name, &field.value)
        });
        req.url = req.fields.display_url(&url);
        for case in &mut req.cases {
            case.name = self.label(&case.name);
            if case.body.is_empty() {
                continue;
            }
            self.warnings.insert(INLINE);
            match case.format {
                Format::Json => {
                    if let Ok(mut data) = serde_json::from_str::<Json>(&case.body) {
                        self.scrub(&mut data);
                        case.body = data.to_string();
                    } else if unsafe_text(&case.body) {
                        self.warnings.insert(OMITTED);
                        case.body.clear();
                    }
                }
                Format::Text => {
                    if unsafe_text(&case.body) {
                        self.warnings.insert(OMITTED);
                        case.body.clear();
                    }
                }
                Format::Form | Format::Multipart => {
                    case.body = case
                        .body
                        .lines()
                        .filter(|l| {
                            if l.is_empty() {
                                return false;
                            }
                            if let Some((key, value)) = l.split_once('=')
                                && !key.is_empty()
                            {
                                self.keep(key, value)
                            } else {
                                self.warnings.insert("Malformed form rows were omitted.");
                                false
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }
        }
        Ok(())
    }
}
