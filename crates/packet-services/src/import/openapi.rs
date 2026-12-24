use super::*;
use packet_core::Case;
use std::collections::HashSet;

const EXTERNAL: &str = "External references skipped";
const UNRESOLVED: &str = "Missing or circular local references skipped";

// Resolve only the node being converted. Never expand an entire schema graph.
fn resolve<'a>(doc: &'a Json, mut node: &'a Json, b: &mut Builder) -> &'a Json {
    for _ in 0..32 {
        let Some(reference) = node.get("$ref") else {
            return node;
        };
        let Some(pointer) = string(reference).strip_prefix('#') else {
            return &Json::Null;
        };
        let Some(target) = doc.pointer(pointer) else {
            break;
        };
        node = target;
    }
    b.warn(UNRESOLVED);
    &Json::Null
}

fn check_external(node: &Json, b: &mut Builder) {
    match node {
        Json::Object(map) => {
            if map
                .get("$ref")
                .is_some_and(|v| !string(v).starts_with("#/"))
                || map.contains_key("externalValue")
            {
                b.warn(EXTERNAL);
            }
            for item in map.values() {
                check_external(item, b);
            }
        }
        Json::Array(items) => items.iter().for_each(|item| check_external(item, b)),
        _ => {}
    }
}

fn template(path: &str) -> String {
    path.replace('{', "{{").replace('}', "}}")
}

pub(super) fn convert(doc: &Json, b: &mut Builder) -> Check<()> {
    let version = string(&doc["openapi"]);
    if !matches!(version.splitn(3,'.').collect::<Vec<_>>().as_slice(),
        ["3", "0" | "1", patch] if !patch.is_empty() && patch.bytes().all(|c| c.is_ascii_digit()))
    {
        return Err("Unsupported version at openapi. Use OpenAPI 3.0.x or 3.1.x.");
    }
    let paths = doc["paths"]
        .as_object()
        .ok_or("Expected an object at paths.")?;
    check_external(doc, b);
    let mut servers = BTreeSet::new();
    for server in array(&doc["servers"]) {
        let url = string(&server["url"]).trim_end_matches('/');
        if url.len() <= 2048 && !url.contains(['{', '}']) && valid_address(url) {
            if servers.insert(url) {
                b.preview.servers.push(url.into());
            }
        } else {
            b.warn("Relative, templated or unsafe servers omitted");
        }
    }
    // Parameter examples can duplicate custom API key values.
    let mut keys = HashSet::new();
    if let Some(schemes) = doc["components"]["securitySchemes"].as_object() {
        for value in schemes.values() {
            let scheme = resolve(doc, value, b);
            if scheme["type"] == "apiKey" {
                keys.insert(string(&scheme["name"]).to_ascii_lowercase());
            }
        }
    }
    if doc.get("security").is_some() {
        b.warn("Review OpenAPI security settings in Auth");
    }
    let mut folders = HashMap::new();
    for (path, item) in paths {
        if path.starts_with("x-") {
            continue;
        }
        let route = template(path);
        if !path.starts_with('/')
            || path.starts_with("//")
            || !valid_address(&format!("{{{{base_url}}}}{route}"))
        {
            b.warn(SKIPPED);
            continue;
        }
        let item = resolve(doc, item, b);
        let Some(operations) = item.as_object() else {
            b.warn(SKIPPED);
            continue;
        };
        for (verb, operation) in operations {
            let Some(method) = method(verb) else {
                if verb == "trace" {
                    b.warn(SKIPPED);
                }
                continue;
            };
            let op = resolve(doc, operation, b);
            if !op.is_object() {
                b.warn(SKIPPED);
                continue;
            }
            if op.get("security").is_some() {
                b.warn("Review OpenAPI security settings in Auth");
            }
            if op.get("servers").is_some() || item.get("servers").is_some() {
                b.warn("Operation server overrides ignored");
            }
            let tag = string(&op["tags"][0]).trim();
            let parent = if tag.is_empty() {
                b.root()
            } else if let Some(id) = folders.get(tag) {
                *id
            } else {
                let folder = b.add(b.root(), tag, Kind::Folder)?;
                folders.insert(tag, folder);
                folder
            };
            let fallback = format!("{} {path}", method.label());
            let name = [string(&op["summary"]), string(&op["operationId"])]
                .into_iter()
                .find(|s| !s.trim().is_empty())
                .unwrap_or(&fallback);
            b.charge(name.len())?;
            let mut req = Request::new(method, format!("{{{{base_url}}}}{route}"));
            let mut seen = HashSet::new();
            for p in array(&op["parameters"])
                .iter()
                .chain(array(&item["parameters"]))
            {
                let p = resolve(doc, p, b);
                let key = string(&p["name"]);
                let location = string(&p["in"]);
                if key.is_empty()
                    || !matches!(location, "query" | "header")
                    || !seen.insert((location, key))
                {
                    continue;
                }
                let schema = resolve(doc, &p["schema"], b);
                if keys.contains(&key.to_ascii_lowercase()) || private(key) || confidential(schema)
                {
                    b.warn("Authentication parameters omitted");
                    continue;
                }
                let value = [&p["example"], &schema["example"], &schema["default"]]
                    .into_iter()
                    .find(|v| v.is_string() || v.is_number() || v.is_boolean())
                    .map_or_else(
                        || format!("{{{{{key}}}}}"),
                        |v| v.as_str().map_or_else(|| v.to_string(), str::to_owned),
                    );
                b.charge(key.len() + value.len())?;
                let field = Field::new(key, &value);
                if location == "query" {
                    req.fields.params.push(field);
                } else {
                    req.fields.headers.push(field);
                }
            }
            if let Some(body) = op.get("requestBody") {
                examples(doc, resolve(doc, body, b), &mut req, b)?;
            }
            b.request(parent, name, req)?;
        }
    }
    Ok(())
}

fn confidential(schema: &Json) -> bool {
    schema["format"] == "password" || schema["writeOnly"] == true
}

// Follow the example's finite shape, even when the schema refers to itself.
fn scrub_schema(doc: &Json, schema: &Json, data: &mut Json, b: &mut Builder) {
    if confidential(schema) {
        *data = Json::Null;
        b.warn(CREDENTIALS);
        return;
    }
    match data {
        Json::Object(map) => map.retain(|key, item| {
            let field = resolve(doc, &schema["properties"][key], b);
            if confidential(field) {
                b.warn(CREDENTIALS);
                return false;
            }
            scrub_schema(doc, field, item, b);
            true
        }),
        Json::Array(items) => {
            let child = resolve(doc, &schema["items"], b);
            for item in items {
                scrub_schema(doc, child, item, b);
            }
        }
        _ => {}
    }
}

fn examples(doc: &Json, body: &Json, req: &mut Request, b: &mut Builder) -> Check<()> {
    let Some(media) = body["content"].as_object() else {
        b.warn(BODY);
        return Ok(());
    };
    let mut cases = vec![];
    let mut names = HashSet::new();
    for (kind, content) in media {
        let format = match kind.as_str() {
            "application/json" => Format::Json,
            "text/plain" => Format::Text,
            "application/x-www-form-urlencoded" => Format::Form,
            "multipart/form-data" => Format::Multipart,
            _ if kind.ends_with("+json") => Format::Json,
            _ => {
                b.warn(BODY);
                continue;
            }
        };
        req.cases[0].format = format;
        let schema = resolve(doc, &content["schema"], b);
        let mut values = vec![];
        if let Some(named) = content["examples"].as_object() {
            for (name, example) in named {
                if let Some(value) = resolve(doc, example, b).get("value") {
                    values.push((name.as_str(), value));
                }
            }
        } else if let Some(value) = content.get("example").or_else(|| schema.get("example")) {
            values.push(("Standard", value));
        }
        for (name, value) in values {
            b.charge(
                name.len()
                    + serde_json::to_vec(value)
                        .map_err(|_| "Invalid body example.")?
                        .len(),
            )?;
            let mut data = value.clone();
            scrub_schema(doc, schema, &mut data, b);
            b.scrub(&mut data);
            let body = match format {
                Format::Json => data.to_string(),
                Format::Text if data.is_string() && safe_text(string(&data)) => {
                    string(&data).to_owned()
                }
                Format::Form | Format::Multipart if data.is_object() => {
                    let mut lines = vec![];
                    for (key, v) in data.as_object().unwrap() {
                        let value = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                        if key.contains(['\r', '\n', '=']) || value.contains(['\r', '\n']) {
                            b.warn(BODY);
                        } else {
                            lines.push(format!("{key}={value}"));
                        }
                    }
                    lines.join("\n")
                }
                _ => {
                    b.warn(BODY);
                    continue;
                }
            };
            let mut label = name.trim().replace(['\r', '\n'], " ");
            if label.is_empty() {
                label = "Standard".into();
            }
            let mut index = cases.len();
            while !names.insert(label.clone()) {
                index += 1;
                label = format!("Example {index}");
            }
            cases.push(Case {
                id: Id::new_v4(),
                name: label,
                body,
                format,
            });
        }
    }
    if let Some(first) = cases.first() {
        req.selected = first.id;
        req.cases = cases;
    }
    Ok(())
}
