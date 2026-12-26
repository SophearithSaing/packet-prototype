use packet_core::{
    Auth, Case, Credential, Entry, Environment, Field, Format, Id, Kind, Library, Method, Request,
    Scheme, Value, Variable,
};
use packet_services::{
    export::{Collection, Destination, Target, Version, filename, suggested_stem},
    import,
};
use std::collections::HashSet;

const POSTMAN: Target = Target::Postman { active_only: false };

fn sample() -> (Library, Id) {
    let mut library = Library::default();
    let mut env = Environment::new("Development");
    env.variables.push(Variable {
        name: "store".into(),
        value: Value::Text("private-environment".into()),
    });
    library.active_environment = Some(env.id);
    library.environments.push(env);
    let root = Entry::new("Storefront", None, Kind::Collection);
    let id = root.id;
    library.collection_auth.insert(
        id,
        Auth {
            scheme: Scheme::Bearer,
            credential: Credential::Variable("auth_token".into()),
            ..Auth::default()
        },
    );
    let folder = Entry::new("Orders", Some(id), Kind::Folder);
    let sub = Entry::new("Items", Some(folder.id), Kind::Folder);
    let mut req = Request::new(
        Method::Post,
        "{{store}}/orders/{{order_id}}?locale={{locale}}&api_key=private-query".into(),
    );
    req.fields.headers.extend([
        Field::new("Cookie", "private-cookie"),
        Field::new("Authorization", "Bearer private-auth"),
        Field::new("X-Account", "{{account}}"),
    ]);
    req.fields.capture = Some(packet_core::CaptureRule {
        source: packet_core::CaptureSource::Json,
        field: "private-path".into(),
        variable: "private-destination".into(),
        secret: true,
    });
    req.cases[0].body =
        r#"{"sku":"A","password":"private-password","nested":[{"private_key":"private-key"}]}"#
            .into();
    let selected = Id::new_v4();
    req.cases.push(Case {
        id: selected,
        name: "Rush".into(),
        format: Format::Json,
        body: r#"{"sku":"B","secret":"private-secret","profile":"{{profile}}"}"#.into(),
    });
    req.selected = selected;
    let first = Entry::new("Add", Some(sub.id), Kind::Request(req.into()));
    let mut req = Request::new(
        Method::Get,
        "https://user:private-user@example.org/orders#private-fragment".into(),
    );
    req.fields.auth = Auth {
        scheme: Scheme::Basic,
        name: "private-username".into(),
        credential: Credential::Stored([(Id::nil(), Id::nil())].into()),
        ..Default::default()
    };
    let second = Entry::new("List", Some(id), Kind::Request(req.into()));
    library.entries = vec![
        root,
        folder,
        sub,
        first,
        second,
        Entry::new("private-unrelated", None, Kind::Collection),
    ];
    (library, id)
}

fn roundtrip(target: Target) -> (serde_json::Value, Library) {
    let (library, root) = sample();
    let collection = Collection::new(&library, root).unwrap();
    let doc = collection.render(target, &HashSet::new()).unwrap();
    assert!(
        !doc.text.contains("private-") && !doc.text.contains(&Id::nil().to_string()),
        "{}",
        doc.text
    );
    assert!(doc.warnings.iter().any(|w| w.contains("capture rules")));
    for key in [
        "store",
        "auth_token",
        "account",
        "locale",
        "profile",
        "username",
        "password",
    ] {
        assert!(doc.text.contains(&format!("{{{{{key}}}}}")), "{key}");
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(filename("orders", target).unwrap());
    let dest = Destination::inspect(path.clone(), target).unwrap();
    assert!(!dest.needs_confirmation());
    dest.save(&doc, false).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), doc.text.as_bytes());
    let preview = import::load(&path).unwrap();
    assert_eq!(preview.requests, doc.requests);
    let (lib, _) = preview
        .prepare(&Library::default(), "Reimport", None)
        .unwrap();
    assert!(
        lib.entries
            .iter()
            .filter_map(Entry::request)
            .all(|r| r.fields.capture.is_none())
    );
    let json = if matches!(target, Target::OpenApi { yaml: true, .. }) {
        serde_saphyr::from_str(&doc.text).unwrap()
    } else {
        serde_json::from_str(&doc.text).unwrap()
    };
    (json, lib)
}

#[test]
fn active_payload_uses_open_tab_when_it_is_saved() {
    let (library, id) = sample();
    let mut collection = Collection::new(&library, id).unwrap();
    let add = &library.entries[3];
    assert_eq!(
        collection.request_labels().next().unwrap().1,
        "POST  Orders / Items / Add"
    );
    collection.select_payload(add.id, add.request().unwrap().cases[0].id);
    collection.select_payload(add.id, Id::new_v4());
    let doc = collection
        .render(Target::Postman { active_only: true }, &HashSet::new())
        .unwrap();
    assert!(doc.text.contains(r#"\"A\""#) && !doc.text.contains(r#"\"B\""#));
    assert_eq!(
        add.request().unwrap().selected,
        add.request().unwrap().cases[1].id
    );
}

#[test]
fn postman_preserves_hierarchy_and_selects_payloads() {
    let (doc, lib) = roundtrip(POSTMAN);
    assert_eq!(
        doc["item"][0]["item"][0]["item"][0]["name"],
        "Add · Standard"
    );
    assert_eq!(lib.entries.len(), 6);
    assert_eq!(lib.entries[3].parent, Some(lib.entries[2].id));
    assert_eq!(lib.entries[4].name, "Add · Rush");
    assert_eq!(
        lib.entries[4].request().unwrap().fields.auth.credential,
        Credential::Variable("auth_token".into())
    );
    let (_, lib) = roundtrip(Target::Postman { active_only: true });
    assert_eq!(lib.entries.len(), 5);
    assert!(
        lib.entries[3].request().unwrap().cases[0]
            .body
            .contains("\"B\"")
    );
}

#[test]
fn openapi_versions_and_encodings_reimport_named_examples() {
    for version in [Version::V30, Version::V31] {
        for yaml in [false, true] {
            let (doc, lib) = roundtrip(Target::OpenApi { version, yaml });
            assert_eq!(doc["openapi"], version.label());
            let op = &doc["paths"]["/orders/{order_id}"]["post"];
            assert_eq!(op["tags"][0], "Items");
            assert_eq!(op["parameters"][0]["required"], true);
            assert!(op["responses"]["default"]["description"].is_string());
            assert_eq!(
                doc["components"]["securitySchemes"]["auth1"]["scheme"],
                "bearer"
            );
            let item = lib.entries.iter().find(|e| e.name == "Add").unwrap();
            assert_eq!(lib.get(item.parent.unwrap()).unwrap().name, "Items");
            let req = item.request().unwrap();
            assert_eq!(req.cases.len(), 2);
            assert!(
                req.cases
                    .iter()
                    .any(|c| c.name == "Rush" && c.body.contains("\"B\""))
            );
        }
    }
}

#[test]
fn ambiguous_routes_need_an_explicit_selection() {
    let (mut library, id) = sample();
    let duplicate = Entry::new(
        "Duplicate",
        Some(id),
        Kind::Request(
            Request::new(
                Method::Post,
                "https://other.org/orders/:number?new=true".into(),
            )
            .into(),
        ),
    );
    let excluded = HashSet::from([duplicate.id]);
    library.upsert(duplicate);
    let collection = Collection::new(&library, id).unwrap();
    let target = Target::OpenApi {
        version: Version::V31,
        yaml: false,
    };
    let blocked = collection.render(target, &HashSet::new()).unwrap();
    assert!(blocked.text.is_empty());
    assert_eq!(blocked.conflicts.len(), 2);
    let resolved = collection.render(target, &excluded).unwrap();
    assert_eq!(resolved.requests, 2);
    assert!(!resolved.text.contains("Duplicate"));
}

#[test]
fn custom_auth_values_and_inline_keys_never_reach_the_preview() {
    let (mut library, root) = sample();
    let mut req = Request::new(
        Method::Post,
        "https://example.org/tokens/private-path".into(),
    );
    req.fields.auth = Auth {
        scheme: Scheme::HeaderKey,
        name: "X-Store".into(),
        credential: Credential::Missing,
        ..Default::default()
    };
    req.fields
        .headers
        .push(Field::new("X-Store", "private-literal"));
    req.cases[0].body =
        r#"{"signingKey":"private-key","value":"eyJprivate-token.fake.signature","nested":["use Bearer private-embedded","https://test:private-url@example.org"]}"#.into();
    for (format, body) in [
        (Format::Text, "{{password}} password private-text"),
        (Format::Form, "signature=private-signature\norder={{order}}"),
        (
            Format::Multipart,
            "session=private-session\nstore={{address}}",
        ),
    ] {
        req.cases.push(Case {
            id: Id::new_v4(),
            name: format.label().into(),
            format,
            body: body.into(),
        });
    }
    library.entries[0].name = "Store token=private-name".into();
    assert_eq!(suggested_stem(&library.entries[0].name), "collection");
    library.upsert(Entry::new("Keys", Some(root), Kind::Request(req.into())));
    for target in [
        POSTMAN,
        Target::OpenApi {
            version: Version::V31,
            yaml: true,
        },
    ] {
        let doc = Collection::new(&library, root)
            .unwrap()
            .render(target, &HashSet::new())
            .unwrap();
        assert!(doc.text.contains("X-Store"));
        assert!(doc.text.contains("{{order}}") && doc.text.contains("{{address}}"));
        assert!(!doc.text.contains("private-"));
    }
}

#[test]
fn replacement_is_explicit_and_checks_for_changes() {
    let (library, id) = sample();
    let doc = Collection::new(&library, id)
        .unwrap()
        .render(POSTMAN, &HashSet::new())
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("orders.json");
    let dest = || Destination::inspect(path.clone(), POSTMAN).unwrap();
    let fresh = dest();
    std::fs::write(&path, "old").unwrap();
    assert!(fresh.save(&doc, false).is_err());
    assert!(dest().needs_confirmation());
    assert!(dest().save(&doc, false).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    let stale = dest();
    std::fs::write(&path, "edited").unwrap();
    assert!(stale.save(&doc, true).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited");
    dest().save(&doc, true).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), doc.text.as_bytes());
    assert_eq!(
        filename("store.openapi.yaml", POSTMAN).unwrap(),
        "store.postman_collection.json"
    );
    assert!(filename("../store", POSTMAN).is_err());
    assert!(filename(".json", POSTMAN).is_err());
}
