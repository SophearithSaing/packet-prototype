use super::*;
use std::sync::OnceLock;

pub(super) fn validate(text: &str, version: Version, yaml: bool, expected: &Json) -> Check<()> {
    static V30: OnceLock<jsonschema::Validator> = OnceLock::new();
    static V31: OnceLock<jsonschema::Validator> = OnceLock::new();
    let (schema, cache) = match version {
        Version::V30 => (include_str!("../../schemas/openapi-3.0.json"), &V30),
        Version::V31 => (include_str!("../../schemas/openapi-3.1.json"), &V31),
    };
    let validator = cache.get_or_init(|| {
        let schema = serde_json::from_str(schema).expect("bundled OpenAPI schema");
        jsonschema::validator_for(&schema).expect("valid OpenAPI schema")
    });
    let parsed: Json = if yaml {
        serde_saphyr::from_str(text).map_err(|_| "Invalid YAML output. Try JSON.")?
    } else {
        serde_json::from_str(text).map_err(|_| "Invalid JSON output.")?
    };
    if parsed != *expected || !validator.is_valid(&parsed) || parsed["openapi"] != version.label() {
        return Err(
            "OpenAPI validation failed. Check request paths and fields or try another format.",
        );
    }
    Ok(())
}

// Template parameters count as the same route regardless of their names.
fn route(path: &str) -> Check<(String, String, Vec<String>)> {
    let path = path.replace("{{", "{").replace("}}", "}");
    let mut route = String::new();
    let mut shape = String::new();
    let mut names = vec![];
    for part in path.split('/').skip(1) {
        route.push('/');
        shape.push('/');
        let part = if let Some(key) = part.strip_prefix(':') {
            format!("{{{key}}}")
        } else {
            part.to_owned()
        };
        let mut rest = part.as_str();
        while let Some((prefix, tail)) = rest.split_once('{') {
            let (key, after) = tail
                .split_once('}')
                .ok_or("Fix unmatched path parameter braces.")?;
            if key.trim().is_empty() || key.contains('{') || prefix.contains('}') {
                return Err("Fix malformed path parameters.");
            }
            shape.push_str(prefix);
            shape.push_str("{}");
            if !names.iter().any(|name| name == key) {
                names.push(key.to_owned());
            }
            rest = after;
        }
        if rest.contains('}') {
            return Err("Fix unmatched path parameter braces.");
        }
        shape.push_str(rest);
        route.push_str(&part);
    }
    Ok((route, shape, names))
}

fn security(auth: &Auth, schemes: &mut Json, operation: &mut Json) {
    let scheme = match auth.scheme {
        Scheme::None | Scheme::Inherit => return,
        Scheme::Basic => json!({"type":"http","scheme":"basic"}),
        Scheme::Bearer => json!({"type":"http","scheme":"bearer"}),
        Scheme::Jwt => unreachable!("JWT is converted before export"),
        Scheme::HeaderKey | Scheme::QueryKey => {
            let location = if auth.scheme == Scheme::HeaderKey {
                "header"
            } else {
                "query"
            };
            json!({"type":"apiKey","in":location,"name":auth.name})
        }
    };
    let name = format!("auth{}", schemes.as_object().unwrap().len() + 1);
    schemes[&name] = scheme;
    let secret = credential(auth);
    let inputs = if auth.scheme == Scheme::Basic {
        format!("{} and {secret}", auth.name)
    } else {
        secret
    };
    schemes[&name]["description"] = json!(format!("Supply {inputs} in your environment."));
    operation["security"] = json!([{(name):[]}]);
}

fn payloads(req: &Request, op: &mut Json, output: &mut Document) -> Check<()> {
    for case in &req.cases {
        if case.body.is_empty() && req.cases.len() == 1 {
            continue;
        }
        let data = match case.format {
            Format::Json if case.body.is_empty() => Json::Null,
            Format::Json => serde_json::from_str(&case.body).unwrap_or_else(|_| {
                output
                    .warnings
                    .insert("Non-JSON body templates are represented as strings.");
                json!(case.body)
            }),
            Format::Text => json!(case.body),
            Format::Form | Format::Multipart => {
                let mut rows = json!({});
                for (key, value) in case.body.lines().filter_map(|l| l.split_once('=')) {
                    if rows.get(key).is_some() {
                        output
                            .warnings
                            .insert("Repeated form keys keep their last value in OpenAPI.");
                    }
                    rows[key] = json!(value);
                }
                rows
            }
        };
        let examples = &mut op["requestBody"]["content"][case.format.content_type()]["examples"];
        if examples.get(&case.name).is_some() {
            return Err("Rename duplicate payloads before exporting.");
        }
        examples[&case.name] = json!({"value":data});
        output.examples += 1;
    }
    Ok(())
}

pub(super) fn collection(
    name: String,
    version: Version,
    folders: &Folders,
    requests: Vec<Item>,
    output: &mut Document,
) -> Check<Json> {
    let mut paths = json!({});
    let mut schemes = json!({});
    let mut routes = HashMap::<String, (String, Id)>::new();
    let mut operations = HashMap::new();
    let mut servers = BTreeSet::new();
    for item in requests {
        let req = item.req;
        let base = req.url.split('?').next().unwrap();
        let offset = base.find("://").map_or(0, |i| i + 3);
        let (host, path) = base[offset..]
            .find('/')
            .map_or((base, "/"), |i| base.split_at(offset + i));
        let (path, shape, params) = route(path)?;
        let verb = req.method.label().to_ascii_lowercase();
        if let Some((prev, id)) = routes.get(&shape)
            && *prev != path
        {
            output.conflicts.extend([*id, item.id]);
        }
        routes.insert(shape, (path.clone(), item.id));
        if let Some(id) = operations.insert((path.clone(), verb.clone()), item.id) {
            output.conflicts.extend([id, item.id]);
        }
        let mut op = json!({"summary":item.name,"responses":{"default":{"description":"Response schema unknown."}}});
        if host.contains("{{") || !host.contains("://") {
            op["description"] = json!(format!(
                "Set the server using {host}. Resolve {{{{variables}}}} in your environment."
            ));
            output.warnings.insert("Server templates are documented on each operation. Configure the destination after import.");
        } else {
            servers.insert(host.to_owned());
            op["servers"] = json!([{"url":host}]);
        }
        let mut tags = vec![];
        let mut folder = item.parent;
        while let Some((parent, label)) = folders.get(&folder) {
            tags.push(label);
            folder = *parent;
        }
        if tags.len() > 1 {
            output
                .warnings
                .insert("Nested folders become tags, deepest first.");
        }
        if !tags.is_empty() {
            op["tags"] = json!(tags);
        }
        let mut fields = params
            .into_iter()
            .map(|name| {
                json!({
                    "name":name,"in":"path","required":true,"schema":{"type":"string"}
                })
            })
            .collect::<Vec<_>>();
        let mut seen = HashSet::new();
        for (location, rows) in [
            ("query", &req.fields.params),
            ("header", &req.fields.headers),
        ] {
            for row in rows {
                let key = if location == "header" {
                    row.name.to_ascii_lowercase()
                } else {
                    row.name.clone()
                };
                if (location == "header" && matches!(key.as_str(), "content-type" | "accept"))
                    || !seen.insert((location, key))
                {
                    output.warnings.insert("OpenAPI omits repeated parameters and explicit Accept and Content-Type headers.");
                    continue;
                }
                fields.push(json!({"name":row.name,"in":location,"schema":{"type":"string"},"example":row.value}));
            }
        }
        if !fields.is_empty() {
            op["parameters"] = json!(fields);
        }
        security(&req.fields.auth, &mut schemes, &mut op);
        payloads(&req, &mut op, output)?;
        paths[&path][&verb] = op;
        output.requests += 1;
    }
    let mut doc = json!({"openapi":version.label(),"info":{"title":name,"version":"1.0.0"}});
    if servers.len() == 1
        && paths.as_object().unwrap().values().all(|item| {
            item.as_object()
                .unwrap()
                .values()
                .all(|op| op.get("servers").is_some())
        })
    {
        doc["servers"] = json!([{"url":servers.first().unwrap()}]);
        for item in paths.as_object_mut().unwrap().values_mut() {
            for op in item.as_object_mut().unwrap().values_mut() {
                op.as_object_mut().unwrap().remove("servers");
            }
        }
    }
    doc["paths"] = paths;
    if schemes != json!({}) {
        doc["components"] = json!({"securitySchemes":schemes});
    }
    Ok(doc)
}
