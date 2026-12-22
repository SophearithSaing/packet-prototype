//! Workspace storage, credential access and HTTP execution.
pub mod cookies;
pub mod credentials;
pub mod storage;
use std::{
    net::Ipv4Addr,
    time::{Duration, Instant},
};

use packet_core::{Format, Method};
use reqwest::{Client, header::CONTENT_TYPE, redirect, retry};
use tokio::runtime::{Builder, Runtime};
use tokio_util::task::AbortOnDropHandle;
use url::{Host, Url};

const MAX_BYTES: usize = 2 * 1024 * 1024;

pub struct LocalClient {
    runtime: Runtime,
    http: Client,
}

pub struct LocalRequest {
    url: Url,
    body: String,
    method: Method,
    format: Format,
}

pub struct Reply {
    pub status: String,
    pub elapsed_ms: u128,
    pub media_type: String,
    pub data: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

impl Reply {
    pub fn text(&self) -> Option<&str> {
        if self
            .media_type
            .eq_ignore_ascii_case("application/octet-stream")
            || self.data.contains(&0)
        {
            return None;
        }
        std::str::from_utf8(&self.data).ok()
    }

    pub fn cookies(&self) -> impl Iterator<Item = &str> {
        self.headers
            .iter()
            .filter(|(key, _)| key == "set-cookie")
            .map(|(_, value)| value.as_str())
    }
}

impl LocalRequest {
    pub fn new(
        address: &str,
        method: Method,
        format: Format,
        body: String,
    ) -> Result<Self, &'static str> {
        let url = Url::parse(address.trim()).map_err(|_| "Enter a complete local HTTP URL.")?;
        let local = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            Some(Host::Domain(name)) => name == "localhost",
            None => false,
        };
        if url.scheme() != "http" || !local {
            return Err("Only HTTP to localhost, 127.0.0.1 or [::1] is supported.");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Remove credentials from the URL.");
        }
        Ok(Self {
            url,
            body,
            method,
            format,
        })
    }
}

impl LocalClient {
    pub fn new() -> Result<Self, &'static str> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| "Could not start the HTTP worker.")?;
        let http = Client::builder()
            .no_proxy()
            .resolve("localhost", (Ipv4Addr::LOCALHOST, 0).into())
            .redirect(redirect::Policy::none())
            .retry(retry::never())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| "Could not start the HTTP client.")?;
        Ok(Self { runtime, http })
    }

    /// Dropping the returned future cancels the worker, including a pending body read.
    pub fn send(
        &self,
        request: LocalRequest,
    ) -> impl Future<Output = Result<Reply, &'static str>> + use<> {
        let http = self.http.clone();
        let task = AbortOnDropHandle::new(self.runtime.spawn(execute(http, request)));
        async move { task.await.map_err(|_| "HTTP worker stopped.")? }
    }
}

fn describe(error: reqwest::Error) -> &'static str {
    // Never pass reqwest's error string to the UI: it can contain the full URL.
    if error.is_timeout() {
        "Request timed out after 30 seconds."
    } else if error.is_connect() {
        "Could not connect to the local server."
    } else {
        "Could not read the HTTP response."
    }
}

async fn execute(http: Client, request: LocalRequest) -> Result<Reply, &'static str> {
    let started = Instant::now();
    let method =
        reqwest::Method::from_bytes(request.method.label().as_bytes()).expect("built-in method");
    let mut builder = http.request(method, request.url);
    if !request.body.is_empty() {
        let content_type = match request.format {
            Format::Json => "application/json",
            Format::Text => "text/plain; charset=utf-8",
            Format::Form | Format::Multipart => return Err("Prepare form fields before sending."),
        };
        builder = builder
            .header(CONTENT_TYPE, content_type)
            .body(request.body);
    }
    let mut response = builder.send().await.map_err(describe)?;
    let status = response.status().to_string();
    let headers = response
        .headers()
        .iter()
        .map(|(key, value)| {
            (
                key.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    let media_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or("unknown")
        .to_owned();
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(describe)? {
        if chunk.len() > MAX_BYTES - data.len() {
            return Err("Response exceeds the 2 MiB preview limit.");
        }
        data.extend_from_slice(&chunk);
    }
    Ok(Reply {
        status,
        elapsed_ms: started.elapsed().as_millis(),
        media_type,
        data,
        headers,
    })
}

#[cfg(test)]
mod tests;
