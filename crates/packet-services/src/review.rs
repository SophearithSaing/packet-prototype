//! A review owns the exact prepared requests. Only masked data leaves it
//! before the user authorizes the complete ordered selection.
use super::{Auth, Authorized, Check, Id, Method, Prepared, Request, SharedJars, Target};
use packet_core::{Credentials, Environment, Format, Preview, Scheme};
use url::Url;

#[derive(Clone)]
pub struct Destination {
    pub id: Id,
    pub name: String,
    pub production: bool,
    pub origin: String,
}

pub struct Row {
    pub destination: Destination,
    pub preview: Check<Preview>,
    prepared: Option<Prepared>,
    endpoints: [String; 2],
}

pub struct Review {
    rows: Vec<Row>,
    method: Method,
    jars: SharedJars,
}

// URL already canonicalizes scheme, host, default port and dot segments.
// Normalize escapes for unreserved bytes without treating %2F as a slash.
fn endpoint(mut url: Url, query_key: bool) -> String {
    if query_key {
        let query = url
            .query()
            .and_then(|q| q.rsplit_once('&'))
            .map(|(s, _)| s.to_owned());
        url.set_query(query.as_deref());
    }
    let mut rest = url.as_str();
    let mut out = String::new();
    while let Some((part, tail)) = rest.split_once('%') {
        out.push_str(part);
        if let Some(byte) = tail.get(..2).and_then(|s| u8::from_str_radix(s, 16).ok()) {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                out.push(byte as char);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
            rest = &tail[2..];
        } else {
            out.push('%');
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

impl Review {
    pub fn prepare(
        request: &Request,
        inherited: &Auth,
        environments: &[Environment],
        credentials: &dyn Credentials,
        jars: SharedJars,
    ) -> Self {
        Self::with_network(
            request,
            inherited,
            environments,
            credentials,
            jars,
            &Default::default(),
        )
    }

    pub fn with_network(
        request: &Request,
        inherited: &Auth,
        environments: &[Environment],
        credentials: &dyn Credentials,
        jars: SharedJars,
        network: &packet_core::Network,
    ) -> Self {
        let query_key = request.fields.effective_auth(inherited).scheme == Scheme::QueryKey;
        let multipart = request
            .cases
            .iter()
            .any(|c| c.id == request.selected && c.format == Format::Multipart);
        let rows = environments
            .iter()
            .map(|env| {
                let target = Target {
                    environment: Some(env),
                    credentials,
                };
                let origin = target
                    .destination(&request.url)
                    .map(|url| url.origin().ascii_serialization())
                    .unwrap_or_default();
                let destination = Destination {
                    id: env.id,
                    name: env.name.clone(),
                    production: env.production,
                    origin,
                };
                let mut row = Row {
                    destination,
                    preview: Err("Invalid target."),
                    prepared: None,
                    endpoints: Default::default(),
                };
                row.preview =
                    Prepared::with_network(request, target, inherited, jars.clone(), network)
                        .and_then(|prepared| {
                            let boundary = if multipart {
                                prepared
                                    .resolved
                                    .headers
                                    .iter()
                                    .find(|(name, _)| name == "content-type")
                                    .and_then(|(_, value)| {
                                        value.to_str().ok()?.split_once("boundary=")
                                    })
                                    .map(|(_, b)| b)
                                    .ok_or("Missing multipart boundary.")?
                            } else {
                                ""
                            };
                            let mut preview = env.preview(request, inherited, boundary)?;
                            if prepared
                                .cookies
                                .as_ref()
                                .is_some_and(|cookies| !cookies.is_empty())
                            {
                                preview.headers.push(("Cookie".into(), "REDACTED".into()));
                            }
                            // Credentials alone must never distinguish two destinations.
                            row.endpoints = [
                                endpoint(prepared.resolved.url.clone(), query_key),
                                endpoint(preview.url.clone(), query_key),
                            ];
                            row.prepared = Some(prepared);
                            Ok(preview)
                        });
                row
            })
            .collect();
        Self {
            rows,
            method: request.method,
            jars,
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn row(&self, id: Id) -> Check<&Row> {
        self.rows
            .iter()
            .find(|row| row.destination.id == id)
            .ok_or("Environment no longer exists.")
    }

    pub fn problem(&self, id: Id, selected: &[Id]) -> Option<&'static str> {
        let row = match self.row(id) {
            Ok(row) => row,
            Err(e) => return Some(e),
        };
        if let Err(err) = &row.preview {
            return Some(err);
        }
        if selected.contains(&id)
            && selected.iter().any(|other| {
                *other != id
                    && self.row(*other).is_ok_and(|other| {
                        other
                            .endpoints
                            .iter()
                            .zip(&row.endpoints)
                            .any(|(a, b)| a == b)
                    })
            })
        {
            return Some("Duplicate destination. Choose a different endpoint.");
        }
        None
    }

    pub fn validate(&self, selected: &[Id]) -> Check<()> {
        if !(2..=3).contains(&selected.len()) {
            return Err("Choose two or three environments.");
        }
        for (i, id) in selected.iter().enumerate() {
            if selected[..i].contains(id) {
                return Err("Choose different environments.");
            }
            if let Some(err) = self.problem(*id, selected) {
                return Err(err);
            }
        }
        Ok(())
    }

    pub fn warning(&self, selected: &[Id]) -> Option<String> {
        let rows: Vec<_> = selected
            .iter()
            .filter_map(|id| self.row(*id).ok())
            .collect();
        let production = rows.iter().any(|r| r.destination.production);
        let query = rows.iter().any(|r| {
            r.prepared
                .as_ref()
                .is_some_and(|p| p.resolved.query_credentials)
        });
        let requires_confirmation = rows.iter().any(|r| {
            r.prepared
                .as_ref()
                .is_some_and(|p| p.confirmation.is_some())
        });
        if rows.is_empty() || !(production || requires_confirmation || self.method.is_write()) {
            return None;
        }
        let hosts = rows
            .iter()
            .map(|row| {
                let dest = &row.destination;
                let label = if dest.production && !dest.name.eq_ignore_ascii_case("production") {
                    "Production: "
                } else {
                    ""
                };
                let origin = if dest.origin.is_empty() {
                    "unresolved"
                } else {
                    &dest.origin
                };
                let tls = if row.prepared.as_ref().is_some_and(|p| p.local_exception) {
                    " · TLS verification off"
                } else {
                    ""
                };
                let stale = row
                    .prepared
                    .as_ref()
                    .and_then(|p| p.refresh_warning.as_deref())
                    .unwrap_or("");
                format!("{label}{} ({origin}){tls} {stale}", dest.name)
                    .trim_end()
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "{} → {hosts}.{}{}",
            self.method.label(),
            if self.method.is_write() {
                " This can change server data."
            } else {
                ""
            },
            if query {
                " Query credentials can appear in server logs."
            } else {
                ""
            }
        ))
    }

    pub fn authorize(
        mut self,
        selected: &[Id],
        confirmed: bool,
    ) -> Check<Vec<(Destination, Authorized)>> {
        self.validate(selected)?;
        if !confirmed {
            return Err("Cancelled before sending.");
        }
        let jars = self.jars.lock().map_err(|_| "Cookie jar unavailable.")?;
        selected
            .iter()
            .map(|id| {
                let row = self
                    .rows
                    .iter_mut()
                    .find(|r| r.destination.id == *id)
                    .ok_or("Environment no longer exists.")?;
                let prepared = row.prepared.take().ok_or("Review this request again.")?;
                prepared.check_cookies(&jars)?;
                Ok((row.destination.clone(), prepared.authorize(confirmed)?))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use packet_core::{Credential, Field, Value, Variable};

    struct Fixture;
    impl Credentials for Fixture {
        fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
            Ok("test-secret".into())
        }
        fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
            unreachable!()
        }
    }
    fn env(name: &str, base: &str) -> Environment {
        let mut env = Environment::new(name);
        env.variables = vec![
            Variable {
                name: "base".into(),
                value: Value::Text(base.into()),
            },
            Variable {
                name: "token".into(),
                value: Value::Secret(Id::new_v4()),
            },
        ];
        env
    }

    #[test]
    fn reject_missing_duplicate_and_unconfirmed_targets() {
        let a = env("A", "https://EXAMPLE.org:443/a/../%78");
        let b = env("B", "https://example.org/x");
        let c = env("C", "https://example.org/y");
        let d = Environment::new("Empty");
        let request = Request::new(Method::Get, "{{base}}?x=1&x=2".into());
        let rows = [a.clone(), b.clone(), c.clone(), d.clone()];
        let prepare = || {
            Review::prepare(
                &request,
                &Auth::default(),
                &rows,
                &Fixture,
                SharedJars::default(),
            )
        };
        let review = prepare();
        for ids in [
            &[a.id][..],
            &[a.id, b.id],
            &[a.id, a.id],
            &[a.id, d.id],
            &[a.id, b.id, c.id, d.id],
        ] {
            assert!(review.validate(ids).is_err());
        }
        assert!(
            review
                .problem(b.id, &[b.id, a.id])
                .unwrap()
                .contains("Duplicate")
        );
        assert!(review.authorize(&[a.id, c.id], false).is_err());
        let approved = prepare().authorize(&[c.id, a.id], true).unwrap();
        assert_eq!(approved[0].0.id, c.id);
        assert_eq!(approved[1].0.id, a.id);
    }

    #[test]
    fn validate_the_resolved_json_before_masking_unquoted_values() {
        struct Scalar(&'static str);
        impl Credentials for Scalar {
            fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
                Ok(self.0.into())
            }
            fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
                unreachable!()
            }
        }
        let environments = [
            env("A", "http://localhost:8000"),
            env("B", "http://localhost:8001"),
        ];
        let selected = environments.each_ref().map(|e| e.id);
        let mut request = Request::new(Method::Post, "{{base}}".into());
        request.cases[0].body = r#"{"value":{{token}}}"#.into();
        let prepare = |value| {
            Review::prepare(
                &request,
                &Auth::default(),
                &environments,
                &Scalar(value),
                SharedJars::default(),
            )
        };
        for value in ["12345", "true"] {
            let review = prepare(value);
            review.validate(&selected).unwrap();
            for row in review.rows() {
                assert_eq!(row.preview.as_ref().unwrap().body, r#"{"value":REDACTED}"#);
            }
            let approved = review.authorize(&selected, true).unwrap();
            for (_, Authorized(prepared)) in approved {
                assert_eq!(prepared.resolved.body, format!(r#"{{"value":{value}}}"#));
            }
        }
        assert!(prepare("invalid").validate(&selected).is_err());
    }

    #[test]
    fn previews_mask_credentials_and_match_the_selected_payload() {
        let mut a = env("A", "http://localhost:8000");
        a.production = true;
        let b = env("B", "http://localhost:8001");
        let mut request = Request::new(Method::Post, "{{base}}?q={{token}}".into());
        request
            .fields
            .headers
            .push(Field::new("X-Test", "{{token}}"));
        request.cases[0].body = r#"{"host":"{{base}}","token":"{{token}}"}"#.into();
        let auth = Auth {
            scheme: Scheme::QueryKey,
            name: "key".into(),
            credential: Credential::Variable("token".into()),
            ..Default::default()
        };
        let jars = SharedJars::default();
        let url = "http://localhost:8000/".parse().unwrap();
        jars.lock()
            .unwrap()
            .receive(Some(a.id), &url, "sid=test-secret");
        let selected = [a.id, b.id];
        let review = Review::prepare(&request, &auth, &[a, b], &Fixture, jars.clone());
        let preview = review.rows()[0].preview.as_ref().unwrap();
        assert!(preview.body_substitutions && preview.body.contains("8000"));
        assert!(preview.url.as_str().contains("key=REDACTED"));
        assert!(
            !format!("{} {:?} {}", preview.url, preview.headers, preview.body)
                .contains("test-secret")
        );
        let warning = review.warning(&selected).unwrap();
        for term in ["POST", "Production", "8000", "8001", "server logs"] {
            assert!(warning.contains(term));
        }
        jars.lock().unwrap().clear(selected[0]);
        assert!(review.authorize(&selected, true).is_err());
    }
}
