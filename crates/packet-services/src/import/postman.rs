use super::*;

pub(super) fn convert(doc: &Json, b: &mut Builder) -> Check<()> {
    if !matches!(
        string(&doc["info"]["schema"]),
        "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
            | "http://schema.getpostman.com/json/collection/v2.1.0/collection.json"
    ) {
        return Err(
            "Expected Postman Collection v2.1 at info.schema or OpenAPI 3.0/3.1 at openapi.",
        );
    }
    if !doc["item"].is_array() {
        return Err("Expected a request list at item.");
    }
    let auth = authentication(&doc["auth"], &Auth::default(), b);
    visit(doc, b.root(), &auth, b)
}

fn authentication(value: &Json, parent: &Auth, b: &mut Builder) -> Auth {
    if value.is_null() {
        return parent.clone();
    }
    let kind = string(&value["type"]);
    let param = |key| {
        array(&value[kind])
            .iter()
            .find(|p| p["key"] == key)
            .map_or("", |p| string(&p["value"]))
    };
    let mut auth = Auth {
        scheme: Scheme::None,
        ..Default::default()
    };
    let secret = match kind {
        "noauth" => return auth,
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
        "apikey" if matches!(param("in"), "header" | "query") && !param("key").is_empty() => {
            auth.scheme = if param("in") == "header" {
                Scheme::HeaderKey
            } else {
                Scheme::QueryKey
            };
            auth.name = param("key").into();
            param("value")
        }
        _ => {
            b.warn("Unsupported authentication schemes skipped");
            return auth;
        }
    };
    if let Some(key) = reference(secret) {
        auth.credential = Credential::Variable(key.into());
    } else {
        b.warn(CREDENTIALS);
    }
    auth
}

fn visit(group: &Json, parent: Id, inherited: &Auth, b: &mut Builder) -> Check<()> {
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
            req.fields.params = fields(&url["query"]);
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
            fields(&source["header"])
        };
        req.fields.auth = authentication(&source["auth"], inherited, b);
        req.fields.headers.retain(|row| {
            if row.name.eq_ignore_ascii_case("authorization")
                && let Some((scheme, value)) = row.value.split_once(' ')
                && scheme.eq_ignore_ascii_case("bearer")
                && let Some(key) = reference(value)
            {
                req.fields.auth = Auth {
                    scheme: Scheme::Bearer,
                    credential: Credential::Variable(key.into()),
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

fn fields(rows: &Json) -> Vec<Field> {
    array(rows)
        .iter()
        .filter(|row| row["disabled"] != true && row["key"].is_string())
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

pub(super) fn valid_address(base: &str) -> bool {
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
            for row in array(&body[mode]).iter().filter(|r| r["disabled"] != true) {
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

pub(super) fn safe_text(text: &str) -> bool {
    !text
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-'))
        .any(|word| private(word) || literal_secret(word))
        && !literal_secret(text)
}
