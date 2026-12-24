use packet_core::{Credential, Format, Library, Method, Scheme};
use packet_services::{
    import::{self, Source},
    storage::Store,
};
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
