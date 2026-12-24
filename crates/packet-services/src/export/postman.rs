use super::*;

fn authentication(auth: &Auth) -> Json {
    let secret = credential(auth);
    let param = |key: &str, value: &str| json!({"key":key,"value":value,"type":"string"});
    match auth.scheme {
        Scheme::None | Scheme::Inherit => json!({"type":"noauth"}),
        Scheme::Basic => {
            json!({"type":"basic","basic":[param("username",&auth.name),param("password",&secret)]})
        }
        Scheme::Bearer => json!({"type":"bearer","bearer":[param("token",&secret)]}),
        Scheme::Jwt => unreachable!("JWT is converted before export"),
        Scheme::HeaderKey | Scheme::QueryKey => {
            let location = if auth.scheme == Scheme::QueryKey {
                "query"
            } else {
                "header"
            };
            json!({"type":"apikey","apikey":[param("key",&auth.name),param("value",&secret),param("in",location)]})
        }
    }
}

fn body(case: &packet_core::Case) -> Json {
    match case.format {
        Format::Json | Format::Text => {
            let language = if case.format == Format::Json {
                "json"
            } else {
                "text"
            };
            json!({"mode":"raw","raw":case.body,"options":{"raw":{"language":language}}})
        }
        Format::Form | Format::Multipart => {
            let mode = if case.format == Format::Form {
                "urlencoded"
            } else {
                "formdata"
            };
            let rows = case
                .body
                .lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| json!({"key":k,"value":v,"type":"text"}))
                .collect::<Vec<_>>();
            json!({"mode":mode,(mode):rows})
        }
    }
}

pub(super) fn collection(
    source: &Collection,
    name: String,
    folders: &Folders,
    requests: Vec<Item>,
    output: &mut Document,
) -> Check<Json> {
    let mut children = HashMap::<Id, Vec<Json>>::new();
    let mut depths = HashMap::from([(source.root, 0)]);
    for entry in &source.entries {
        if let Some((parent, _)) = folders.get(&entry.id) {
            let depth = depths[parent] + 1;
            if depth > 48 {
                return Err("Reduce folder nesting before exporting to Postman.");
            }
            depths.insert(entry.id, depth);
        }
    }
    let mut selected = requests
        .into_iter()
        .map(|r| (r.id, r))
        .collect::<HashMap<_, _>>();
    // Assemble children before their parents, retaining sibling order.
    for entry in source.entries.iter().rev() {
        if let Some((parent, label)) = folders.get(&entry.id) {
            let mut items = children.remove(&entry.id).unwrap_or_default();
            items.reverse();
            children
                .entry(*parent)
                .or_default()
                .push(json!({"name":label,"item":items}));
        } else if let Some(item) = selected.remove(&entry.id) {
            let req = item.req;
            let headers = req
                .fields
                .headers
                .iter()
                .map(|f| json!({"key":f.name,"value":f.value}))
                .collect::<Vec<_>>();
            for case in req.cases.iter().rev() {
                let label = if req.cases.len() > 1 {
                    format!("{} · {}", item.name, case.name)
                } else {
                    item.name.clone()
                };
                children.entry(item.parent).or_default().push(json!({
                    "name":label,
                    "request":{"method":req.method.label(),"url":req.url,"header":headers,
                        "auth":authentication(&req.fields.auth),"body":body(case)}
                }));
                output.requests += 1;
            }
        }
    }
    let mut items = children.remove(&source.root).unwrap_or_default();
    items.reverse();
    Ok(
        json!({"info":{"name":name,"schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},"item":items}),
    )
}
