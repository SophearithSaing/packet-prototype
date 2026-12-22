use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

use super::*;
use futures_lite::future::block_on;

#[test]
fn restrict_destinations_before_dispatch() {
    for address in [
        "http://localhost:1234",
        "http://127.0.0.1",
        "http://[::1]:8080",
    ] {
        assert!(LocalRequest::new(address, Method::Get, Format::Json, String::new()).is_ok());
    }
    for address in [
        "",
        "https://localhost",
        "http://localhost.example",
        "http://127.0.0.1@example.com",
        "http://user:pass@localhost",
        "http://192.168.1.1",
        "file:///etc/hosts",
        "http://[::]",
    ] {
        assert!(LocalRequest::new(address, Method::Post, Format::Json, String::new()).is_err());
    }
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
    let client = LocalClient::new().unwrap();
    let result = block_on(
        client.send(LocalRequest::new(&url, Method::Post, Format::Json, body.into()).unwrap()),
    );
    server.join().unwrap();
    result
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
    assert_eq!(response.text, r#"{"error":"empty_cart"}"#);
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
    assert_eq!(binary.bytes, 2);
    assert!(binary.text.contains("Binary"));
    assert!(exchange("200 OK", "", vec![0; MAX_BYTES + 1]).is_err());
}
