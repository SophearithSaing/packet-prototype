use super::*;
use packet_core::{Jwt, JwtAlgorithm};

pub(super) fn convert(doc: &Json, b: &mut Builder) -> Check<()> {
    if !matches!(
        string(&doc["info"]["schema"]),
        "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
            | "http://schema.getpostman.com/json/collection/v2.1.0/collection.json"
            | "https://schema.postman.com/json/collection/v2.1.0/collection.json"
    ) {
        return Err(
            "Expected Postman Collection v2.1 at info.schema or OpenAPI 3.0/3.1 at openapi.",
        );
    }
    if !doc["item"].is_array() {
        return Err("Expected a request list at item.");
    }
    let auth = authentication(&doc["auth"], &Ok(Auth::default()), b);
    visit(doc, b.root(), &auth, b)
}

// Collection exports use key/value rows; the Postman SDK also accepts objects.
fn parameter<'a>(params: &'a Json, key: &str) -> &'a Json {
    if let Some(rows) = params.as_array() {
        rows.iter()
            .rev()
            .find(|p| p["key"] == key && p["disabled"] != true)
            .map_or(&Json::Null, |p| &p["value"])
    } else {
        &params[key]
    }
}

fn bearer(value: &str) -> Option<&str> {
    let (scheme, token) = value.trim_start().split_once(char::is_whitespace)?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

fn authentication(value: &Json, parent: &Check<Auth>, b: &mut Builder) -> Check<Auth> {
    if value.is_null() || value["type"] == "inherit" {
        return parent.clone();
    }
    let kind = string(&value["type"]);
    let params = &value[kind];
    let param = |key: &str| string(parameter(params, key));
    let mut auth = Auth {
        scheme: Scheme::None,
        ..Default::default()
    };
    let secret = match kind {
        "noauth" => return Ok(auth),
        "jwt" => {
            auth.scheme = Scheme::Jwt;
            auth.jwt = Some(jwt(params, b)?);
            param("secret")
        }
        "bearer" => {
            auth.scheme = Scheme::Bearer;
            param("token")
        }
        "basic" => {
            auth.scheme = Scheme::Basic;
            let username = param("username");
            if reference(username).is_some() {
                auth.name = username.into();
            } else if !username.is_empty() {
                b.warn(CREDENTIALS);
            }
            param("password")
        }
        "apikey" if matches!(param("in"), "" | "header" | "query") && !param("key").is_empty() => {
            let key = param("key");
            let value = param("value");
            if param("in") != "query"
                && key.eq_ignore_ascii_case("authorization")
                && let Some(token) = bearer(value)
            {
                auth.scheme = Scheme::Bearer;
                token
            } else {
                auth.scheme = if param("in") == "query" {
                    Scheme::QueryKey
                } else {
                    Scheme::HeaderKey
                };
                auth.name = key.into();
                value
            }
        }
        _ => {
            b.warn("Unsupported authentication schemes skipped");
            return Ok(auth);
        }
    };
    auth.credential = credential(secret, auth.scheme, b);
    Ok(auth)
}

fn credential(secret: &str, scheme: Scheme, b: &mut Builder) -> Credential {
    if let Some(key) = reference(secret) {
        return Credential::Variable(key.into());
    }
    b.warn(if scheme == Scheme::Jwt {
        "JWT Bearer signing secret required in Auth"
    } else {
        CREDENTIALS
    });
    Credential::Missing
}

fn json_text(value: &Json) -> String {
    match value {
        Json::Null => "{}".into(),
        Json::String(s) if s.trim().is_empty() => "{}".into(),
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn jwt(params: &Json, b: &mut Builder) -> Check<Jwt> {
    let get = |key: &str| parameter(params, key);
    let algorithm = match string(get("algorithm")) {
        "HS256" => JwtAlgorithm::HS256,
        "HS384" => JwtAlgorithm::HS384,
        "HS512" => JwtAlgorithm::HS512,
        _ => return Err("Requests skipped: JWT Bearer requires HS256, HS384 or HS512"),
    };
    let prefix = get("headerPrefix");
    if !(get("addTokenTo").is_null() || matches!(get("addTokenTo").as_str(), Some("" | "header")))
        || (!prefix.is_null() && !string(prefix).eq_ignore_ascii_case("Bearer"))
    {
        return Err("Requests skipped: JWT requires an Authorization Bearer header");
    }
    let header = serde_json::from_str::<Json>(&json_text(get("header"))).ok();
    if !header
        .as_ref()
        .and_then(Json::as_object)
        .is_some_and(|map| {
            map.iter()
                .all(|(k, v)| k == "alg" || (k == "typ" && v == "JWT"))
        })
    {
        return Err("Requests skipped: unsupported custom JWT headers");
    }
    let secret_base64 = match get("isSecretBase64Encoded") {
        Json::Null => false,
        Json::Bool(value) => *value,
        Json::String(s) if s == "false" || s.is_empty() => false,
        Json::String(s) if s == "true" => true,
        _ => return Err("Requests skipped: unknown JWT secret encoding"),
    };
    let mut jwt = Jwt {
        algorithm,
        secret_base64,
        claims: json_text(get("payload")),
        // Postman adds no automatic expiration. Keep any explicit exp claim.
        minutes: None,
    };
    let Ok(mut claims) = jwt.normalize_claims_for_import() else {
        b.warn("Invalid JWT payload omitted; enter claims in Auth");
        jwt.claims.clear();
        return Ok(jwt);
    };
    let before = b.preview.warnings.get(CREDENTIALS).copied();
    b.scrub(&mut claims);
    let secret = string(get("secret"));
    let repeats_secret = !secret.is_empty() && reference(secret).is_none() && {
        // Compare JSON-escaped text, including secrets containing quotes or backslashes.
        let encoded = get("secret").to_string();
        jwt.claims.contains(&encoded[1..encoded.len() - 1])
    };
    if before != b.preview.warnings.get(CREDENTIALS).copied() || repeats_secret {
        // Never sign a silently altered set of claims.
        b.warn("Sensitive JWT payload omitted; enter claims in Auth");
        jwt.claims.clear();
    }
    Ok(jwt)
}

fn visit(group: &Json, parent: Id, inherited: &Check<Auth>, b: &mut Builder) -> Check<()> {
    for _ in array(&group["event"]) {
        b.warn("Postman scripts skipped");
    }
    for item in array(&group["item"]) {
        let name = string(&item["name"]);
        if item["item"].is_array() {
            let folder = b.add(parent, name, Kind::Folder)?;
            let auth = authentication(&item["auth"], inherited, b);
            visit(item, folder, &auth, b)?;
            continue;
        }
        for _ in array(&item["event"]) {
            b.warn("Postman scripts skipped");
        }
        let source = &item["request"];
        let verb = if source.is_string() {
            Some(Method::Get)
        } else {
            method(string(&source["method"]))
        };
        let url = if source.is_string() {
            source
        } else {
            &source["url"]
        };
        let (Some(method), Some(address)) = (verb, address(url)) else {
            b.warn(SKIPPED);
            continue;
        };
        let mut req = Request::new(method, address);
        if url["query"].is_array() {
            req.fields.params = fields(&url["query"], b);
        } else {
            req.fields.sync_url(&req.url);
        }
        req.fields.headers = if let Some(lines) = source["header"].as_str() {
            lines
                .lines()
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| Field::new(k.trim(), v.trim()))
                .collect()
        } else {
            fields(&source["header"], b)
        };
        req.fields.auth = match authentication(&source["auth"], inherited, b) {
            Ok(auth) => auth,
            Err(reason) => {
                b.warn(reason);
                continue;
            }
        };
        let auth = &mut req.fields.auth;
        req.fields.headers.retain(|row| {
            if !row.name.eq_ignore_ascii_case("authorization") {
                return true;
            }
            // Postman replaces manual Authorization headers when its authorizer sets one.
            if auth
                .header()
                .is_some_and(|name| name.eq_ignore_ascii_case("authorization"))
            {
                b.warn("Manual Authorization headers replaced by Auth");
                return false;
            }
            if matches!(auth.scheme, Scheme::None | Scheme::Inherit)
                && let Some(token) = bearer(&row.value)
            {
                *auth = Auth {
                    scheme: Scheme::Bearer,
                    credential: credential(token, Scheme::Bearer, b),
                    ..Default::default()
                };
                return false;
            }
            true
        });
        body(&source["body"], &mut req.cases[0], b);
        b.request(parent, name, req)?;
    }
    Ok(())
}

fn include_field(row: &Json, b: &mut Builder) -> bool {
    if row["disabled"] == true || !row["key"].is_string() {
        return false;
    }
    if row["type"] == "secret" && reference(string(&row["value"])).is_none() {
        b.warn(CREDENTIALS);
        return false;
    }
    true
}

fn fields(rows: &Json, b: &mut Builder) -> Vec<Field> {
    array(rows)
        .iter()
        .filter(|row| include_field(row, b))
        .map(|row| Field {
            equals: !row["value"].is_null(),
            ..Field::new(string(&row["key"]), string(&row["value"]))
        })
        .collect()
}

fn parts(value: &Json, sep: &str) -> String {
    value.as_str().map_or_else(
        || {
            array(value)
                .iter()
                .map(string)
                .collect::<Vec<_>>()
                .join(sep)
        },
        str::to_owned,
    )
}

fn address(url: &Json) -> Option<String> {
    let mut raw = url
        .as_str()
        .or_else(|| url["raw"].as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    if raw.is_empty() {
        let host = parts(&url["host"], ".");
        let protocol = string(&url["protocol"]);
        let port = string(&url["port"]);
        if host.is_empty() {
            return None;
        }
        if !protocol.is_empty() {
            raw.push_str(&format!("{protocol}://"));
        }
        raw.push_str(&host);
        if !port.is_empty() {
            raw.push_str(&format!(":{port}"));
        }
        raw.push('/');
        raw.push_str(&parts(&url["path"], "/"));
    }
    let raw = raw.split('#').next()?;
    let (base, query) = raw.split_at(raw.find('?').unwrap_or(raw.len()));
    if !valid_address(base) {
        return None;
    }
    let mut template = String::new();
    for (i, part) in base.split('/').enumerate() {
        if i > 0 {
            template.push('/');
        }
        if let Some(key) = part.strip_prefix(':').filter(|s| !s.is_empty()) {
            template.push_str(&format!("{{{{{key}}}}}"));
        } else {
            template.push_str(part);
        }
    }
    template.push_str(query);
    Some(template)
}

fn body(body: &Json, case: &mut packet_core::Case, b: &mut Builder) {
    if body.is_null() || body["disabled"] == true {
        return;
    }
    match string(&body["mode"]) {
        "raw" => {
            let raw = string(&body["raw"]);
            if let Ok(mut json) = serde_json::from_str::<Json>(raw) {
                let before = b.preview.warnings.get(CREDENTIALS).copied();
                b.scrub(&mut json);
                case.body = if before == b.preview.warnings.get(CREDENTIALS).copied() {
                    raw.to_owned()
                } else {
                    json.to_string()
                };
            } else if safe_text(raw) {
                if body["options"]["raw"]["language"] != "json" {
                    case.format = Format::Text;
                }
                case.body = raw.to_owned();
            } else {
                b.warn(BODY);
            }
        }
        mode @ ("urlencoded" | "formdata") => {
            case.format = if mode == "urlencoded" {
                Format::Form
            } else {
                Format::Multipart
            };
            let mut lines = vec![];
            for row in array(&body[mode]) {
                if !include_field(row, b) {
                    continue;
                }
                let (key, value) = (string(&row["key"]), string(&row["value"]));
                if row["type"] == "file"
                    || key.is_empty()
                    || key.contains(['=', '\r', '\n'])
                    || value.contains(['\r', '\n'])
                {
                    b.warn(BODY);
                } else if b.safe(key, value) {
                    lines.push(format!("{key}={value}"));
                }
            }
            case.body = lines.join("\n");
        }
        _ => b.warn(BODY),
    }
}
