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
        .prepare(&Library::default(), preview.name())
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
    assert!(preview.prepare(&library, " Inventory API ").is_err());
    assert!(preview.prepare(&library, " ").is_err());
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
}
