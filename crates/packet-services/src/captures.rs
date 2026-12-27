//! Extract before redaction. Only sanitized response bytes reach the editor and history.
use super::{Check, Reply};
use packet_core::{CaptureRule, CaptureSource, bearer_token, sensitive};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

const MASK: &str = "••••••••";
const EMPTY: &str = "Capture skipped: the response value was empty.";
const INVALID: &str = "Capture skipped: invalid JSON or duplicate object keys.";

#[derive(Default)]
pub struct Captures {
    pub masked: usize,
    pub(super) original_bytes: Option<usize>,
    value: Option<Check<String>>,
}

impl Captures {
    pub fn take(result: &mut Check<Reply>) -> Check<String> {
        match result {
            Ok(reply) => reply
                .captures
                .value
                .take()
                .unwrap_or(Err("Capture skipped: no saved rule.")),
            Err(_) => Err("Capture skipped: the request failed."),
        }
    }
}

fn nonempty(value: String) -> Check<String> {
    if value.trim().is_empty() {
        Err(EMPTY)
    } else {
        Ok(value)
    }
}

fn candidate(rule: &CaptureRule, reply: &Reply, body: Option<&mut Value>) -> Check<String> {
    match rule.source {
        CaptureSource::Header => {
            let mut matches = reply
                .headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(&rule.field));
            let (_, value) = matches.next().ok_or("Capture skipped: header not found.")?;
            if matches.next().is_some() {
                return Err("Capture skipped: more than one matching header.");
            }
            if value.contains('\u{fffd}') {
                return Err("Capture skipped: invalid header text.");
            }
            nonempty(value.clone())
        }
        CaptureSource::Json => match rule.json_field(body.ok_or(INVALID)?)? {
            Value::String(s) => nonempty(s.clone()),
            Value::Bool(b) => Ok(b.to_string()),
            Value::Number(n) => Ok(n.to_string()),
            Value::Null => Err("Capture skipped: the response value was null."),
            _ => Err("Capture skipped: expected a string, number or boolean."),
        },
    }
}

fn mask_json(value: &mut Value, secret: Option<&str>, count: &mut usize) {
    match value {
        Value::Object(map) => {
            for (name, field) in map {
                if sensitive(name) && name != "token_type" && field != MASK {
                    *field = MASK.into();
                    *count += 1;
                } else {
                    mask_json(field, secret, count);
                }
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|v| mask_json(v, secret, count)),
        Value::String(s) if secret.is_some_and(|v| s.contains(v)) => {
            *value = MASK.into();
            *count += 1;
        }
        _ => {}
    }
}

pub(super) fn process(reply: &mut Reply, rule: Option<&CaptureRule>) {
    let json_rule = rule.filter(|r| r.source == CaptureSource::Json);
    let mut body = if json_rule.is_some() {
        serde_json::from_slice::<Unique>(&reply.data)
            .ok()
            .map(|v| v.0)
    } else {
        serde_json::from_slice::<Value>(&reply.data).ok()
    };
    // Even an error response can repeat a credential in a diagnostic field.
    // Use it for masking, then discard it unless the response succeeded.
    let value = rule.map(|r| candidate(r, reply, body.as_mut()));
    let secret_rule = rule.filter(|r| r.secret);
    let secret = secret_rule
        .and_then(|_| value.as_ref()?.as_ref().ok())
        .map(|value| bearer_token(value));
    let mut masked = 0;
    if let Some(json) = &mut body {
        if let Some(rule) = json_rule.filter(|r| r.secret)
            && let Ok(field) = rule.json_field(json)
        {
            *field = MASK.into();
            masked += 1;
        }
        mask_json(json, secret, &mut masked);
        if masked > 0 {
            reply.captures.original_bytes = Some(reply.data.len());
            reply.data = serde_json::to_vec(json).expect("JSON value");
        }
    } else if (json_rule.is_some() && !reply.data.is_empty())
        || secret.is_some_and(|s| reply.text().is_some_and(|body| body.contains(s)))
    {
        // Parsing failed: a partial token may still be present in the raw response.
        reply.captures.original_bytes = Some(reply.data.len());
        reply.data = b"Response hidden: could not safely mask the body.".to_vec();
        masked += 1;
    }
    for (name, header) in &mut reply.headers {
        if secret_rule.is_some_and(|r| {
            r.source == CaptureSource::Header && name.eq_ignore_ascii_case(&r.field)
        }) || secret.is_some_and(|s| header.contains(s))
            || (rule.is_some() && sensitive(name))
        {
            if name.eq_ignore_ascii_case("content-type") {
                reply.media_type = MASK.into();
            }
            *header = MASK.into();
            masked += 1;
        }
    }
    reply.captures.masked = masked;
    reply.captures.value = value.map(|result| {
        if reply.status.starts_with('2') {
            result
        } else {
            Err("Capture skipped: expected a 2xx response.")
        }
    });
}

// serde_json::Value normally keeps the last duplicate, making captures ambiguous.
struct Unique(Value);

impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Json;
        impl<'de> Visitor<'de> for Json {
            type Value = Unique;
            fn expecting(&self, fmt: &mut std::fmt::Formatter) -> std::fmt::Result {
                fmt.write_str("JSON with unique keys")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Unique, A::Error> {
                let mut fields = serde_json::Map::new();
                while let Some((key, Unique(v))) = map.next_entry()? {
                    if fields.insert(key, v).is_some() {
                        return Err(A::Error::custom("duplicate key"));
                    }
                }
                Ok(Unique(Value::Object(fields)))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Unique, A::Error> {
                let mut values = Vec::new();
                while let Some(Unique(v)) = seq.next_element()? {
                    values.push(v);
                }
                Ok(Unique(Value::Array(values)))
            }
            fn visit_str<E>(self, v: &str) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_unit<E>(self) -> Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
        }
        d.deserialize_any(Json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Prepared, credentials::Vault};
    use packet_core::{Auth, Environment, Method, Request, Target, Variable};

    fn reply(text: &str) -> Reply {
        Reply {
            status: "200 OK".into(),
            data: text.as_bytes().to_vec(),
            headers: vec![],
            elapsed_ms: 1,
            media_type: "application/json".into(),
            captures: Default::default(),
        }
    }

    fn rule() -> CaptureRule {
        CaptureRule {
            source: CaptureSource::Json,
            field: "data[0].id".into(),
            variable: "order_id".into(),
            secret: false,
        }
    }

    #[test]
    fn capture_scalars_and_reject_ambiguous_or_failed_results() {
        for scalar in ["0", "false", "-12", "2.5"] {
            let mut r = reply(&format!(r#"{{"data":[{{"id":{scalar}}}]}}"#));
            process(&mut r, Some(&rule()));
            assert_eq!(Captures::take(&mut Ok(r)).unwrap(), scalar);
        }
        for input in [
            "{",
            "{}",
            r#"{"data":[{"id":0,"id":1}]}"#,
            r#"{"data":[{"id":null}]}"#,
            r#"{"data":[{"id":""}]}"#,
            r#"{"data":[{"id":[]}]}"#,
        ] {
            let mut r = reply(input);
            process(&mut r, Some(&rule()));
            assert!(Captures::take(&mut Ok(r)).is_err());
        }
        let mut r = reply(r#"{"data":[{"id":"test"}]}"#);
        r.status = "401 Unauthorized".into();
        process(&mut r, Some(&rule()));
        assert!(Captures::take(&mut Ok(r)).is_err());
    }

    #[test]
    fn mask_custom_fields_and_credential_siblings_even_on_failure() {
        let rule = CaptureRule {
            secret: true,
            ..rule()
        };
        for status in ["201 Created", "403 Forbidden"] {
            let mut r = reply(
                r#"{"data":[{"id":"private-1"}],"refresh_token":"private-2","token_type":"Bearer"}"#,
            );
            r.status = status.into();
            let bytes = r.data.len();
            process(&mut r, Some(&rule));
            assert!(!r.text().unwrap().contains("private"));
            assert!(r.text().unwrap().contains("Bearer"));
            assert_eq!(r.bytes(), bytes);
            assert_eq!(r.captures.masked, 2);
            let mut result = Ok(r);
            assert_eq!(
                Captures::take(&mut result).ok().as_deref(),
                status.starts_with('2').then_some("private-1")
            );
            assert!(Captures::take(&mut result).is_err());
        }
    }

    #[test]
    fn mask_bearer_echoes_in_the_body_and_headers_before_returning_a_reply() {
        let rule = CaptureRule {
            secret: true,
            ..rule()
        };
        for status in ["200 OK", "401 Unauthorized"] {
            let mut r =
                reply(r#"{"data":[{"id":"Bearer private-1"}],"details":["received private-1"]}"#);
            r.status = status.into();
            r.headers.push(("x-debug".into(), "private-1".into()));
            process(&mut r, Some(&rule));
            assert!(!r.text().unwrap().contains("private-1"));
            assert_eq!(r.headers[0].1, MASK);
            assert_eq!(
                Captures::take(&mut Ok(r)).ok().as_deref(),
                status.starts_with('2').then_some("Bearer private-1")
            );
        }
    }

    #[test]
    fn header_names_ignore_case_and_repeated_fields_are_ambiguous() {
        let rule = CaptureRule {
            source: CaptureSource::Header,
            secret: true,
            field: "X-Session".into(),
            ..rule()
        };
        for count in 0..=2 {
            let mut r = reply("{}");
            r.headers = vec![("x-session".into(), "private".into()); count];
            process(&mut r, Some(&rule));
            assert!(r.headers.iter().all(|(_, v)| v == MASK));
            assert_eq!(
                Captures::take(&mut Ok(r)).ok().as_deref(),
                (count == 1).then_some("private")
            );
        }
    }

    #[test]
    fn require_matching_destination_and_warn_only_on_subsequent_use() {
        let mut env = Environment::new("Dev");
        let mut req = Request::new(Method::Get, "http://localhost".into());
        req.fields.capture = Some(rule());
        let prepare = |req: &Request, env: &Environment| {
            Prepared::new(
                req,
                Target {
                    environment: Some(env),
                    credentials: &Vault,
                },
                &Auth::default(),
                Default::default(),
            )
        };
        assert!(prepare(&req, &env).is_err());
        env.variables.push(Variable {
            name: "order_id".into(),
            value: packet_core::Value::Secret(packet_core::Id::new_v4()),
        });
        assert!(prepare(&req, &env).is_err());
        env.variables[0].value = packet_core::Value::Text("old".into());
        env.captures.entry("order_id".into()).or_default().failed = true;
        assert!(prepare(&req, &env).unwrap().confirmation().is_none());
        req.url.push_str("/{{order_id}}");
        assert!(
            prepare(&req, &env)
                .unwrap()
                .confirmation()
                .unwrap()
                .contains("order_id")
        );
    }
}
