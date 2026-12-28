use packet_core::{
    Auth, Check, Credential, Credentials, Environment, Format, Id, Jwt, JwtAlgorithm, Library,
    Method, Scheme, Target, Value, Variable,
};
use packet_services::{
    import::{self, Source},
    storage::Store,
};
use serde_json::{Value as Json, json};
use std::path::Path;

fn fixture(file: &str) -> import::Preview {
    import::load(&Path::new("tests/fixtures").join(file)).unwrap()
}

fn reopen(library: &Library) -> Library {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("workspace.sqlite3");
    Store::open(&file).unwrap().0.save(library).unwrap();
    let restored = Store::open(&file).unwrap().1;
    assert_eq!(library, &restored);
    assert!(
        !serde_json::to_string(&restored)
            .unwrap()
            .contains("excluded-")
    );
    restored
}

#[test]
fn postman_keeps_templates_and_only_auth_references() {
    let preview = fixture("inventory.postman.json");
    assert_eq!(preview.source, Source::Postman);
    assert_eq!(preview.requests, 3);
    assert_eq!(preview.folders, [("Stock".into(), 2), ("Items".into(), 2)]);
    assert_eq!(preview.warnings["Postman scripts skipped"], 1);
    assert_eq!(
        preview.warnings["Unsupported authentication schemes skipped"],
        1
    );
    assert_eq!(
        preview
            .variables
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["base_url", "id", "token", "view"]
    );
    let (library, root) = preview
        .prepare(&Library::default(), preview.name(), None)
        .unwrap();
    let library = reopen(&library);
    assert_eq!(library.entries[1].parent, Some(root));
    assert_eq!(library.entries[2].parent, Some(library.entries[1].id));
    let request = library.entries[3].request().unwrap();
    assert!(request.needs_target_check);
    assert_eq!(request.method, Method::Patch);
    assert_eq!(
        request.url,
        "{{base_url}}/stock/{{id}}?view=all&view={{view}}"
    );
    assert_eq!(request.fields.headers.len(), 1);
    assert_eq!(
        request.fields.auth.credential,
        Credential::Variable("token".into())
    );
    assert!(request.cases[0].body.contains("\"count\":5"));
    assert_eq!(library.entries[4].name, "Update (2)");
    let other = library.entries[4].request().unwrap();
    assert_eq!(other.url, "https://localhost/stock?n=3");
    assert_eq!(other.fields.auth.scheme, Scheme::Basic);
    assert_eq!(other.fields.auth.credential, Credential::Missing);
    assert_eq!(other.cases[0].format, Format::Form);
    assert_eq!(other.cases[0].body, "sku=ABC");
    assert_eq!(
        library.entries[5].request().unwrap().url,
        "https://example.org/locations"
    );
    assert!(preview.prepare(&library, " Inventory API ", None).is_err());
    assert!(preview.prepare(&library, " ", None).is_err());
}

#[test]
fn postman_jwt_settings_survive_inheritance_storage_and_signing() {
    let preview = fixture("auth.postman.json");
    assert_eq!(preview.requests, 4);
    assert_eq!(
        preview.variables,
        ["customer", "inventory_key", "roles", "signing"]
            .map(String::from)
            .into()
    );
    assert_eq!(preview.warnings["Postman scripts skipped"], 1);
    assert_eq!(
        preview.warnings["JWT Bearer signing secret required in Auth"],
        1
    );
    let library = imported(&preview);
    let find = |name| {
        library
            .entries
            .iter()
            .find(|e| e.name == name)
            .unwrap()
            .request()
            .unwrap()
    };
    let orders = find("Orders");
    assert!(orders.needs_target_check && orders.fields.headers.is_empty());
    let auth = &orders.fields.auth;
    assert_eq!(auth.scheme, Scheme::Jwt);
    assert_eq!(auth.credential, Credential::Variable("signing".into()));
    let jwt = auth.jwt.as_ref().unwrap();
    assert_eq!(jwt.algorithm, JwtAlgorithm::HS384);
    assert!(jwt.secret_base64);
    assert_eq!(jwt.minutes, None);
    let stock = &find("Stock").fields.auth;
    assert_eq!(
        stock.credential,
        Credential::Variable("inventory_key".into())
    );
    let jwt = stock.jwt.as_ref().unwrap();
    assert_eq!(jwt.algorithm, JwtAlgorithm::HS512);
    assert!(!jwt.secret_base64 && jwt.manual_expiration().unwrap());
    assert_eq!(find("Public").fields.auth.scheme, Scheme::None);
    let update = &find("Update").fields.auth;
    assert_eq!(update.credential, Credential::Missing);
    assert_eq!(
        update.jwt,
        Some(Jwt {
            minutes: None,
            ..Default::default()
        })
    );

    struct Key(Id, Id);
    impl Credentials for Key {
        fn read(&self, scope: Option<Id>, key: Id) -> Check<String> {
            assert_eq!((scope, key), (Some(self.0), self.1));
            Ok("YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXpBQkNERUZHSElKS0xNTk9QUVJTVFVW".into())
        }
        fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
            unreachable!()
        }
    }
    let mut env = Environment::new("Test");
    let key = Key(env.id, Id::new_v4());
    env.variables = vec![
        Variable {
            name: "signing".into(),
            value: Value::Secret(key.1),
        },
        Variable {
            name: "customer".into(),
            value: Value::Text("alice".into()),
        },
        Variable {
            name: "roles".into(),
            value: Value::Text(r#"["user"]"#.into()),
        },
    ];
    let target = Target {
        environment: Some(&env),
        credentials: &key,
    };
    assert!(target.jwt_signer(update).is_err());
    let resolved = target.resolve(orders, &Auth::default()).unwrap();
    let mut expected = auth.clone();
    expected.jwt = Some(Jwt {
        algorithm: JwtAlgorithm::HS384,
        secret_base64: true,
        claims: r#"{"iss":"shop","sub":"alice","roles":["user"]}"#.into(),
        minutes: None,
    });
    assert_eq!(
        resolved.headers,
        [target.jwt_signer(&expected).unwrap().header().unwrap()]
    );
}

fn postman(items: Json) -> import::Preview {
    let doc = json!({
        "info":{"name":"Auth","schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
        "item":items
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), doc.to_string()).unwrap();
    import::load(file.path()).unwrap()
}

fn imported(preview: &import::Preview) -> Library {
    let (library, _) = preview
        .prepare(&Library::default(), preview.name(), None)
        .unwrap();
    reopen(&library)
}

#[test]
fn postman_omits_sensitive_or_invalid_claims_without_signing_an_altered_payload() {
    let payloads = [
        r#"{"nested":[{"password":"excluded-value"}],"sub":{{id}}}"#,
        r#"{"sub":"excluded-\"literal"}"#,
        r#"{"data":["Bearer excluded-token"]}"#,
        r#"{"invalid":"excluded-data""#,
    ];
    let preview = postman(json!(payloads.map(|payload| json!({
        "name":"Review","request":{"method":"POST","url":"https://example.org",
        "auth":{"type":"jwt","jwt":{"algorithm":"HS256","secret":"excluded-\"literal","payload":payload}}}
    }))));
    assert_eq!(preview.requests, 4);
    assert_eq!(
        preview.warnings["Sensitive JWT payload omitted; enter claims in Auth"],
        3
    );
    assert_eq!(
        preview.warnings["Invalid JWT payload omitted; enter claims in Auth"],
        1
    );
    assert!(preview.variables.is_empty());
    let library = imported(&preview);
    for req in library.entries.iter().filter_map(|e| e.request()) {
        let auth = &req.fields.auth;
        assert_eq!(auth.scheme, Scheme::Jwt);
        assert!(auth.jwt.as_ref().unwrap().manual_expiration().is_err());
    }
}

#[test]
fn postman_keeps_only_reviewed_claims_and_preserves_bare_references() {
    let payload = r#"{"data":{"token":"excluded-shadowed","token":{{token_id}}}}"#;
    let preview = postman(json!([{
        "name":"Claims","request":{"method":"GET","url":"https://example.org",
        "auth":{"type":"jwt","jwt":{"algorithm":"HS256","secret":"{{signing}}","payload":payload}}}
    }]));
    let library = imported(&preview);
    let auth = &library.entries[1].request().unwrap().fields.auth;
    assert_eq!(
        auth.jwt.as_ref().unwrap().claims,
        r#"{"data":{"token":{{token_id}}}}"#
    );
}

#[test]
fn unsupported_jwt_settings_skip_affected_requests_and_allow_overrides() {
    let preview = postman(json!([
        {"name":"RSA","auth":{"type":"jwt","jwt":{"algorithm":"RS256","privateKey":"excluded-private"}},"item":[
            {"name":"Skip","request":"https://example.org"},
            {"name":"Override","request":{"url":"https://example.org","method":"GET","auth":{"type":"bearer","bearer":{"token":"{{access}}"}}}}
        ]},
        {"name":"Query","request":{"url":"https://example.org","method":"GET","auth":{"type":"jwt","jwt":{"algorithm":"HS256","addTokenTo":"queryParam"}}}},
        {"name":"Prefix","request":{"url":"https://example.org","method":"GET","auth":{"type":"jwt","jwt":{"algorithm":"HS256","headerPrefix":""}}}},
        {"name":"Custom","request":{"url":"https://example.org","method":"GET","auth":{"type":"jwt","jwt":{"algorithm":"HS256","header":{"kid":"excluded-id"}}}}}
    ]));
    assert_eq!(preview.requests, 1);
    assert_eq!(preview.warnings.values().sum::<usize>(), 4);
    let library = imported(&preview);
    let auth = &library.entries[2].request().unwrap().fields.auth;
    assert_eq!(auth.scheme, Scheme::Bearer);
    assert_eq!(auth.credential, Credential::Variable("access".into()));
}

#[test]
fn postman_auth_takes_precedence_over_manual_headers_and_respects_disabled_rows() {
    let preview = postman(json!([
        {"name":"Basic","request":{"method":"GET","url":"https://example.org","header":"authorization: Bearer {{excluded-override}}",
            "auth":{"type":"basic","basic":{"username":"{{user}}","password":"{{pass}}"}}}},
        {"name":"Header","request":{"method":"GET","url":"https://example.org","header":"Authorization: Bearer {{access}}"}},
        {"name":"API","request":{"method":"GET","url":"https://example.org","auth":{"type":"apikey","apikey":{"key":"X-Shop","value":"{{shop}}"}}}},
        {"name":"Query","request":{"method":"GET","url":"https://example.org","auth":{"type":"apikey","apikey":[
            {"key":"in","value":"query"},{"key":"key","value":"client"},{"key":"value","value":"{{client}}"},{"key":"value","value":"{{excluded-disabled}}","disabled":true}]}}},
        {"name":"Token","request":{"method":"GET","url":"https://example.org","header":"Authorization: Bearer excluded-token"}},
        {"name":"API bearer","request":{"method":"GET","url":"https://example.org",
            "auth":{"type":"apikey","apikey":{"key":"Authorization","value":"Bearer {{access}}"}}}}
    ]));
    let library = imported(&preview);
    let auth = |i: usize| &library.entries[i].request().unwrap().fields.auth;
    assert_eq!(auth(1).scheme, Scheme::Basic);
    assert_eq!(auth(1).name, "{{user}}");
    assert_eq!(auth(1).credential, Credential::Variable("pass".into()));
    assert_eq!(auth(2).scheme, Scheme::Bearer);
    assert_eq!(auth(2).credential, Credential::Variable("access".into()));
    assert_eq!(auth(3).scheme, Scheme::HeaderKey);
    assert_eq!(auth(3).name, "X-Shop");
    assert_eq!(auth(4).scheme, Scheme::QueryKey);
    assert_eq!(auth(4).credential, Credential::Variable("client".into()));
    assert_eq!(auth(5).scheme, Scheme::Bearer);
    assert_eq!(auth(5).credential, Credential::Missing);
    assert_eq!(auth(6), auth(2));
}

#[test]
fn reject_bad_input_without_echoing_source() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("not.a.json");
    std::fs::write(&file, "{\n\"token\":\"excluded-secret\", }").unwrap();
    let error = import::load(&file).err().unwrap();
    assert!(error.contains("line 2") && !error.contains("excluded"));
    for text in [r#"{"info":{"schema":"v2.0"},"item":[]}"#, "[]"] {
        std::fs::write(&file, text).unwrap();
        assert!(import::load(&file).is_err());
    }
    assert!(import::load(tmp.path()).is_err());
    std::fs::write(&file, "openapi: 3.0.0\npaths: [{\n").unwrap();
    let error = import::load(&file).err().unwrap();
    assert!(error.contains("YAML at line"), "{error}");
    std::fs::write(&file, "openapi: 3.2.0\npaths: {}").unwrap();
    assert!(import::load(&file).is_err());
    std::fs::write(&file, "openapi: 3.1.1\npaths: {}").unwrap();
    assert!(
        import::load(&file)
            .unwrap()
            .prepare(&Library::default(), "Empty", None)
            .is_err()
    );
}

#[test]
fn openapi_yaml_groups_operations_and_resolves_only_local_examples() {
    let preview = fixture("orders.yaml");
    assert_eq!(preview.source, Source::OpenApi);
    assert_eq!(
        preview.servers,
        ["https://example.org/v1", "https://staging.example.org"]
    );
    assert_eq!(preview.folders, [("Orders".into(), 2)]);
    assert_eq!(preview.requests, 3);
    assert_eq!(preview.warnings["External references skipped"], 2);
    assert_eq!(
        preview.warnings["Missing or circular local references skipped"],
        1
    );
    assert!(preview.variables.contains("id"));
    let (library, root) = preview
        .prepare(&Library::default(), preview.name(), Some(0))
        .unwrap();
    let library = reopen(&library);
    let find = |name| library.entries.iter().find(|e| e.name == name).unwrap();
    assert_eq!(find("HEAD /health").parent, Some(root));
    assert_eq!(find("findOrder").parent, Some(find("Orders").id));
    let request = find("Update order").request().unwrap();
    assert_eq!(
        request.url,
        "https://example.org/v1/orders/{{id}}?locale=en"
    );
    assert_eq!(request.cases.len(), 2);
    assert_eq!(request.cases[0].name, "Regular");
    assert_eq!(request.cases[0].body, r#"{"count":1}"#);
    assert_eq!(request.cases[1].name, "Rush");
    assert_eq!(request.cases[1].body, r#"{"count":2}"#);
    let (mapped, _) = preview
        .prepare(&Library::default(), "Orders", None)
        .unwrap();
    assert!(
        mapped
            .entries
            .iter()
            .filter_map(|e| e.request())
            .all(|r| r.url.starts_with("{{base_url}}/"))
    );
}

#[test]
fn openapi_json_preserves_examples_and_omits_custom_keys() {
    let preview = fixture("catalog.json");
    assert_eq!(preview.name(), "Catalog API");
    let (library, _) = preview
        .prepare(&Library::default(), preview.name(), None)
        .unwrap();
    let library = reopen(&library);
    assert_eq!(library.entries.len(), 3);
    assert!(
        library.entries[1]
            .request()
            .unwrap()
            .fields
            .headers
            .is_empty()
    );
    let put = library.entries[2].request().unwrap();
    assert_eq!(put.url, "{{base_url}}/products/{{sku}}");
    assert_eq!(put.cases[0].body, r#"{"color":"blue"}"#);
}
