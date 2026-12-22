//! The first transport accepts HTTP requests to this machine only.
pub mod storage;
use std::{
    net::Ipv4Addr,
    time::{Duration, Instant},
};

use reqwest::{Client, header::CONTENT_TYPE, redirect, retry};
use tokio::runtime::{Builder, Runtime};
use tokio_util::task::AbortOnDropHandle;
use url::{Host, Url};

const MAX_BYTES: usize = 2 * 1024 * 1024;

pub struct LocalClient {
    runtime: Runtime,
    http: Client,
}

pub struct LocalPost {
    url: Url,
    body: String,
}

#[derive(Debug)]
pub struct Reply {
    pub status: String,
    pub elapsed_ms: u128,
    pub media_type: String,
    pub bytes: usize,
    pub text: String,
}

impl LocalPost {
    pub fn new(address: &str, body: String) -> Result<Self, &'static str> {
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
        Ok(Self { url, body })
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
        post: LocalPost,
    ) -> impl Future<Output = Result<Reply, &'static str>> + use<> {
        let http = self.http.clone();
        let task = AbortOnDropHandle::new(self.runtime.spawn(execute(http, post)));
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

async fn execute(http: Client, post: LocalPost) -> Result<Reply, &'static str> {
    let started = Instant::now();
    let mut response = http
        .post(post.url)
        .header(CONTENT_TYPE, "application/json")
        .body(post.body)
        .send()
        .await
        .map_err(describe)?;
    let status = response.status().to_string();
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
    let bytes = data.len();
    let text = match String::from_utf8(data) {
        Ok(text) if !text.contains('\0') => text,
        _ => format!("Binary response · {bytes} bytes"),
    };
    Ok(Reply {
        status,
        elapsed_ms: started.elapsed().as_millis(),
        media_type,
        bytes,
        text,
    })
}

#[cfg(test)]
mod tests;
