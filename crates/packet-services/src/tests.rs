use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

use super::*;
use credentials::Vault;
use futures_lite::future::block_on;
use packet_core::{Credential, Credentials, Environment, Scheme, Value, Variable};

#[test]
fn shared_host_isolates_cookies_and_secrets_and_refuses_redirects() {
    struct Fixture(Id, Id);
    impl Credentials for Fixture {
        fn read(&self, scope: Option<Id>, _: Id) -> Check<String> {
            match scope {
                Some(id) if id == self.0 => Ok("test-secret-a".into()),
                Some(id) if id == self.1 => Ok("test-secret-b".into()),
                _ => Err("Credential store unavailable."),
            }
        }
        fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
            Err("Credential store unavailable.")
        }
    }
    let mut a = Environment::new("A");
    a.variables.push(Variable {
        name: "token".into(),
        value: Value::Secret(Id::new_v4()),
    });
    let b = a.duplicate("B");
    assert_ne!(a.variables, b.variables);
    let fixture = Fixture(a.id, b.id);
    let jars = SharedJars::default();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let location = other.local_addr().unwrap();
    let mut request = Request::new(
        Method::Get,
        format!("http://{}/?x={{{{token}}}}", server.local_addr().unwrap()),
    );
    let inherited = Auth {
        scheme: Scheme::Bearer,
        name: String::new(),
        credential: Credential::Variable("token".into()),
        ..Default::default()
    };
    let worker = thread::spawn(move || {
        for (label, cookie) in [
            ("a", false),
            ("b", false),
            ("a", true),
            ("b", true),
            ("a", false),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let headers = BufReader::new(&mut stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(headers.contains(&format!("authorization: Bearer test-secret-{label}")));
            assert!(headers.contains(&format!("GET /?x=test-secret-{label} ")));
            assert_eq!(headers.contains("\ncookie:"), cookie);
            if cookie {
                assert!(headers.contains(&format!("cookie: session={label}")));
            }
            write!(stream,"HTTP/1.1 302 Found\r\nLocation: http://{location}/\r\nSet-Cookie: session={label}; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let client = HttpClient::new().unwrap();
    let target = |env| Target {
        environment: Some(env),
        credentials: &fixture,
    };
    for (env, omit) in [
        (&a, false),
        (&b, false),
        (&a, false),
        (&b, false),
        (&a, true),
    ] {
        request.fields.omit_cookies = omit;
        let prepared = Prepared::new(&request, target(env), &inherited, jars.clone()).unwrap();
        let warning = prepared.confirmation().unwrap();
        assert!(warning.contains("server logs"));
        assert!(!warning.contains("test-secret"));
        let reply = block_on(client.send(prepared.authorize(true).unwrap())).unwrap();
        assert!(reply.status.starts_with("302"));
        assert!(
            !redacted_command(&request, target(env), &inherited)
                .unwrap()
                .contains("test-secret")
        );
    }
    worker.join().unwrap();
    assert_eq!(
        other.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let copy = a.duplicate("copy");
    let err = Prepared::new(&request, target(&copy), &inherited, jars)
        .err()
        .unwrap();
    assert_eq!(err, "Credential store unavailable.");
    let mut library = packet_core::Library {
        environments: vec![a, b],
        ..Default::default()
    };
    library.entries.push(packet_core::Entry::new(
        "Example",
        None,
        packet_core::Kind::Request(request.into()),
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace");
    let (mut store, _) = storage::Store::open(&path).unwrap();
    store.save(&library).unwrap();
    assert!(!String::from_utf8_lossy(&std::fs::read(path).unwrap()).contains("test-secret"));
}

#[test]
fn cookie_change_during_confirmation_prevents_dispatch() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    let request = Request::new(Method::Post, url.clone());
    let mut env = Environment::new("Live");
    env.production = true;
    let jars = SharedJars::default();
    let prepared = Prepared::new(
        &request,
        Target {
            environment: Some(&env),
            credentials: &Vault,
        },
        &Auth::default(),
        jars.clone(),
    )
    .unwrap();
    assert!(prepared.confirmation().is_some());
    jars.lock()
        .unwrap()
        .receive(Some(env.id), &url.parse().unwrap(), "user=test-secret");
    let client = HttpClient::new().unwrap();
    let result = block_on(client.send(prepared.authorize(true).unwrap()));
    assert_eq!(
        result.err(),
        Some("Cookies changed. Review and send again.")
    );
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

fn prepare(address: &str, method: Method, body: &str) -> Check<Prepared> {
    let mut request = Request::new(method, address.into());
    request.cases[0].body = body.into();
    Prepared::new(
        &request,
        Target {
            environment: None,
            credentials: &Vault,
        },
        &Auth::default(),
        SharedJars::default(),
    )
}

#[test]
fn network_defaults_are_frozen_and_tls_is_scoped() {
    for invalid in [
        "https://example.org",
        "http://localhost",
        "https://localhost/login",
        "https://localhost?secret=1",
    ] {
        assert!(local_origin(invalid).is_err());
    }
    let mut network = Network {
        timeout: 1,
        local_tls_exception: Some(local_origin("https://localhost:8443/").unwrap()),
        send_cookies: false,
        ..Default::default()
    };
    let jars = SharedJars::default();
    let mut env = Environment::new("Local");
    let url = "https://localhost:8443/orders";
    jars.lock()
        .unwrap()
        .receive(Some(env.id), &url.parse().unwrap(), "session=one; Path=/");
    let prepare = |url: &str, env: &Environment, network: &Network| {
        Prepared::with_network(
            &Request::new(Method::Get, url.into()),
            Target {
                environment: Some(env),
                credentials: &Vault,
            },
            &Auth::default(),
            jars.clone(),
            network,
        )
        .unwrap()
    };
    let first = prepare(url, &env, &network);
    network.timeout = 300;
    network.send_cookies = true;
    assert_eq!(first.timeout, Duration::from_secs(1));
    assert!(first.cookies.is_none() && first.local_exception && first.authorize(false).is_err());
    assert_eq!(
        prepare(url, &env, &network).cookies.as_deref(),
        Some("session=one")
    );
    assert!(!prepare("https://localhost:8444", &env, &network).local_exception);
    env.production = true;
    assert!(!prepare(url, &env, &network).local_exception);
}

#[test]
fn enabled_redirects_stop_at_origin_boundary() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let location = other.local_addr().unwrap();
    let request = Request::new(
        Method::Get,
        format!("http://{}/one", server.local_addr().unwrap()),
    );
    let prepared = Prepared::with_network(
        &request,
        Target {
            environment: None,
            credentials: &Vault,
        },
        &Auth::default(),
        Default::default(),
        &Network {
            follow_redirects: true,
            timeout: 3,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(prepared.redirects);
    let worker = thread::spawn(move || {
        for (path, next) in [
            ("/one", "/two".to_owned()),
            ("/two", format!("http://{location}/")),
        ] {
            let (mut stream, _) = server.accept().unwrap();
            let lines = BufReader::new(&mut stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            assert!(lines[0].contains(path));
            assert!(
                !lines
                    .iter()
                    .any(|h| h.starts_with("cookie:") || h.starts_with("referer:"))
            );
            write!(stream,"HTTP/1.1 302 Found\r\nLocation: {next}\r\nSet-Cookie: id=1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let client = HttpClient::new().unwrap();
    let reply = block_on(client.send(prepared.authorize(false).unwrap())).unwrap();
    assert!(reply.status.starts_with("302"));
    worker.join().unwrap();
    assert_eq!(
        other.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn restrict_destinations_before_dispatch() {
    for address in [
        "http://localhost:1234",
        "http://127.0.0.1",
        "http://[::1]:8080",
    ] {
        assert!(
            prepare(address, Method::Get, "")
                .unwrap()
                .authorize(false)
                .is_ok()
        );
    }
    for address in [
        "",
        "http://localhost.example",
        "http://127.0.0.1@example.com",
        "http://user:pass@localhost",
        "http://192.168.1.1",
        "file:///etc/hosts",
        "http://[::]",
    ] {
        assert!(prepare(address, Method::Post, "").is_err());
    }
    let remote = prepare("https://example.com/?key=private", Method::Get, "").unwrap();
    assert!(!remote.confirmation().unwrap().contains("private"));
    assert!(remote.authorize(false).is_err());
}

fn exchange(
    status: &'static str,
    headers: &'static str,
    data: Vec<u8>,
) -> Result<Reply, &'static str> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://localhost:{}/orders?x=1&x=2",
        listener.local_addr().unwrap().port()
    );
    let body = r#"{"coupon":"SAVE20"}"#;
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        assert_eq!(first, "POST /orders?x=1&x=2 HTTP/1.1\r\n");
        for line in reader.by_ref().lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        let mut sent = vec![0; body.len()];
        reader.read_exact(&mut sent).unwrap();
        assert_eq!(sent, body.as_bytes());
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{headers}\r\n",
            data.len()
        )
        .unwrap();
        stream.write_all(&data).unwrap();
    });
    let client = HttpClient::new().unwrap();
    let result = block_on(
        client.send(
            prepare(&url, Method::Post, body)
                .unwrap()
                .authorize(false)
                .unwrap(),
        ),
    );
    server.join().unwrap();
    result
}

#[test]
fn connection_errors_distinguish_dns_and_tls_without_exposing_the_url() {
    struct Offline;
    impl reqwest::dns::Resolve for Offline {
        fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
            Box::pin(async { Err("test-secret".into()) })
        }
    }
    let mut client = HttpClient::new().unwrap();
    client.http = Client::builder()
        .no_proxy()
        .dns_resolver(std::sync::Arc::new(Offline))
        .build()
        .unwrap();
    let send = |url: &str| {
        let prepared = prepare(url, Method::Get, "").unwrap();
        block_on(client.send(prepared.authorize(true).unwrap()))
            .err()
            .unwrap()
    };
    let dns = send("https://example.invalid/?q=test-secret");
    assert!(dns.contains("DNS") && !dns.contains("test-secret"));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0; 4096];
        let count = stream.read(&mut buf).unwrap();
        assert!(!String::from_utf8_lossy(&buf[..count]).contains("test-secret"));
        stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
    });
    let tls = send(&format!("https://{address}/?q=test-secret"));
    server.join().unwrap();
    assert!(tls.contains("TLS") && !tls.contains("test-secret"), "{tls}");
}

#[test]
fn preserve_http_errors_and_exact_request_bytes() {
    let response = exchange(
        "422 Unprocessable Entity",
        "Content-Type: application/json; charset=utf-8\r\n",
        br#"{"error":"empty_cart"}"#.to_vec(),
    )
    .unwrap();
    assert!(response.status.starts_with("422"));
    assert_eq!(response.media_type, "application/json");
    assert_eq!(response.text(), Some(r#"{"error":"empty_cart"}"#));
}

#[test]
fn return_redirect_without_replaying_a_post() {
    let response = exchange(
        "307 Temporary Redirect",
        "Location: http://localhost:1/\r\n",
        vec![],
    )
    .unwrap();
    assert!(response.status.starts_with("307"));
}

#[test]
fn distinguish_binary_data_and_bound_buffering() {
    let binary = exchange("200 OK", "", vec![0, 255]).unwrap();
    assert_eq!(binary.data, [0, 255]);
    assert!(binary.text().is_none());
    assert!(exchange("200 OK", "", vec![0; MAX_BYTES + 1]).is_err());
}

#[test]
fn retain_repeated_headers_and_received_cookies() {
    let reply = exchange(
        "200 OK",
        "Set-Cookie: a=1; Path=/\r\nSet-Cookie: a=2; Path=/orders\r\nX-Id: 44\r\n",
        b"ok\r\n".to_vec(),
    )
    .unwrap();
    assert_eq!(
        reply.cookies().collect::<Vec<_>>(),
        ["a=1; Path=/", "a=2; Path=/orders"]
    );
    assert_eq!(reply.text(), Some("ok\r\n"));
    assert!(
        reply
            .headers
            .contains(&("x-id".to_string(), "44".to_string()))
    );
}

#[test]
fn reviewed_requests_overlap_and_cancel_independently() {
    let jars = SharedJars::default();
    let (tx, rx) = std::sync::mpsc::channel();
    let timeout = Duration::from_secs(5);
    let targets = ["Dev", "Staging", "Production"].map(|name| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let mut env = Environment::new(name);
        env.production = name == "Production";
        for (key, value) in [("host", origin.clone()), ("region", name.to_owned())] {
            env.variables.push(Variable {
                name: key.into(),
                value: Value::Text(value),
            });
        }
        jars.lock().unwrap().receive(
            Some(env.id),
            &origin.parse().unwrap(),
            &format!("sid={name}"),
        );
        let tx = tx.clone();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(timeout)).unwrap();
            let mut reader = BufReader::new(stream);
            let headers = reader
                .by_ref()
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            assert_eq!(headers[0], "POST /orders HTTP/1.1");
            assert!(headers.contains(&format!("cookie: sid={name}")));
            let mut body = vec![0; name.len() + 2];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(body, format!("\"{name}\"").as_bytes());
            tx.send((name, reader)).unwrap();
        });
        env
    });
    drop(tx);
    let mut request = Request::new(Method::Post, "{{host}}/orders".into());
    request.cases[0].body = r#""{{region}}""#.into();
    let review = review::Review::prepare(&request, &Auth::default(), &targets, &Vault, jars);
    request.cases[0].body = "null".into();
    let client = HttpClient::new().unwrap();
    let selection = targets.each_ref().map(|env| env.id);
    let jobs = review
        .authorize(&selection, true)
        .unwrap()
        .into_iter()
        .map(|(_, request)| client.send(request))
        .collect::<Vec<_>>();

    // Withhold every reply until all three complete requests have arrived.
    let mut sockets = std::collections::HashMap::new();
    for _ in 0..3 {
        let (name, reader) = rx.recv_timeout(timeout).unwrap();
        sockets.insert(name, reader);
    }
    let [dev, staging, production] = jobs
        .try_into()
        .unwrap_or_else(|_| panic!("expected three jobs"));
    let mut respond = |name, status: &str, body: &str| {
        let mut socket = sockets.remove(name).unwrap().into_inner();
        write!(
            socket,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    };
    respond("Staging", "422 Unprocessable Content", "invalid");
    let rejected = block_on(staging).unwrap();
    assert!(rejected.status.starts_with("422"));
    assert_eq!(rejected.data, b"invalid");
    respond("Dev", "200 OK", "ok");
    assert_eq!(block_on(dev).unwrap().data, b"ok");
    drop(production);
    assert_eq!(
        sockets
            .remove("Production")
            .unwrap()
            .read(&mut [0; 1])
            .unwrap(),
        0
    );
}

#[test]
fn cancelling_a_delayed_response_closes_the_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let client = HttpClient::new().unwrap();
    let request = prepare(&address, Method::Get, "")
        .unwrap()
        .authorize(false)
        .unwrap();
    let pending = client.send(request);
    let (stream, _) = listener.accept().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    for line in reader.by_ref().lines() {
        if line.unwrap().is_empty() {
            break;
        }
    }
    drop(pending);
    assert_eq!(reader.read(&mut [0; 1]).unwrap(), 0);
}
