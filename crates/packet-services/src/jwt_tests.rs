use super::*;
use crate::{
    export::{Collection, Target as Format, Version},
    history::Capture,
    review::Review,
    storage::Store,
};
use packet_core::{
    Credential, Credentials, Entry, Environment, Jwt, Kind, Scheme, Value, Variable, search::Search,
};

const A: &str = "test-only-3QpV4K9J4iCzXw762rHDBvgg";
const B: &str = "test-only-1woXTCxvRrBz5Gha83W8T3fu";
struct Keys(Id, Id);
impl Credentials for Keys {
    fn read(&self, scope: Option<Id>, _: Id) -> Check<String> {
        if scope == Some(self.0) {
            Ok(A.into())
        } else if scope == Some(self.1) {
            Ok(B.into())
        } else {
            Err("Missing key.")
        }
    }
    fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
        unreachable!()
    }
}

fn env(name: &str) -> Environment {
    let mut env = Environment::new(name);
    env.variables = vec![
        Variable {
            name: "host".into(),
            value: Value::Text(format!("https://{name}.example.org")),
        },
        Variable {
            name: "customer_id".into(),
            value: Value::Text(format!("customer-{name}")),
        },
        Variable {
            name: "jwt_secret".into(),
            value: Value::Secret(Id::new_v4()),
        },
    ];
    env
}
fn auth() -> Auth {
    Auth {
        scheme: Scheme::Jwt,
        credential: Credential::Variable("jwt_secret".into()),
        jwt: Some(Jwt {
            claims: r#"{"sub":"{{customer_id}}","iss":"private-issuer","exp":2000000000}"#.into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn review_checks_every_target_and_signs_only_on_approval() {
    let mut envs = [env("a"), env("b"), env("c")];
    let keys = Keys(envs[0].id, envs[1].id);
    let req = Request::new(Method::Get, "{{host}}/orders".into());
    let auth = auth();
    let prepare =
        |envs: &[Environment]| Review::prepare(&req, &auth, envs, &keys, Default::default());
    let ids = envs.each_ref().map(|e| e.id);
    let review = prepare(&envs);
    assert!(review.authorize(&ids, true).is_err());
    let review = prepare(&envs);
    for row in &review.rows()[..2] {
        let preview = row.preview.as_ref().unwrap();
        assert_eq!(
            preview.headers,
            [("Authorization".into(), "REDACTED".into())]
        );
        assert!(preview.variables.contains(&"customer_id (Text)".into()));
    }
    let approved = review.authorize(&ids[..2], true).unwrap();
    for ((_, approved), env) in approved.iter().zip(&envs) {
        let target = Target {
            environment: Some(env),
            credentials: &keys,
        };
        let expected = target.jwt_signer(&auth).unwrap().header().unwrap();
        assert_eq!(approved.0.resolved.headers, [expected]);
        assert!(!approved.0.redirects);
    }
    assert_ne!(
        approved[0].1.0.resolved.headers,
        approved[1].1.0.resolved.headers
    );
    envs[1].variables[1].value = Value::Text(String::new());
    assert!(prepare(&envs).authorize(&ids[..2], true).is_err());
}

#[test]
fn history_search_and_exports_exclude_signing_material_and_generated_tokens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let (mut store, mut library) = Store::open(&path).unwrap();
    let env = env("a");
    let keys = Keys(env.id, Id::nil());
    let mut req = Request::new(Method::Get, "{{host}}/orders".into());
    req.fields.auth = auth();
    let root = Entry::new("Store", None, Kind::Collection);
    library.environments.push(env.clone());
    library.entries.extend([
        root.clone(),
        Entry::new("List", Some(root.id), Kind::Request(req.clone().into())),
    ]);
    store.save(&library).unwrap();
    assert_eq!(Store::open(&path).unwrap().1, library);
    let target = Target {
        environment: Some(&env),
        credentials: &keys,
    };
    let approved = Prepared::new(&req, target, &Auth::default(), Default::default())
        .unwrap()
        .authorize(true)
        .unwrap();
    let token = approved.0.resolved.headers[0]
        .1
        .to_str()
        .unwrap()
        .strip_prefix("Bearer ")
        .unwrap();
    let capture = Capture::new("List".into(), req, &Auth::default(), Some(&env), &approved);
    capture
        .finish(
            &store.history,
            &Ok(Reply {
                captures: Default::default(),
                status: "200 OK".into(),
                elapsed_ms: 2,
                media_type: "application/json".into(),
                data: format!(r#"{{"echo":"{token}"}}"#).into_bytes(),
                headers: vec![("x-echo".into(), token.into())],
            }),
        )
        .unwrap();
    let rows = store.history.list().unwrap();
    assert!(rows[0].response.is_none());
    let history = serde_json::to_string(&rows[0]).unwrap();
    let mut search = Search::new(&library);
    let collection = Collection::new(&library, root.id).unwrap();
    for format in [
        Format::Postman { active_only: false },
        Format::OpenApi {
            version: Version::V31,
            yaml: true,
        },
    ] {
        let doc = collection.render(format, &Default::default()).unwrap();
        assert!(doc.text.contains("bearer") && doc.text.contains("{{token}}"));
        for private in [A, token, "private-issuer", "jwt_secret", "customer-a"] {
            assert!(!doc.text.contains(private) && !history.contains(private));
            search.update(private, &Default::default());
            assert_eq!(search.count(), 0);
        }
    }
    let db = std::fs::read(path).unwrap();
    let text = String::from_utf8_lossy(&db);
    assert!(!text.contains(A) && !text.contains(token));
}
