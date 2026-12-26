//! Workspace storage, credential access and HTTP execution.
pub mod captures;
pub mod cookies;
pub mod credentials;
pub mod export;
pub mod history;
pub mod import;
#[cfg(test)]
mod jwt_tests;
pub mod review;
pub mod storage;
use std::{
    net::Ipv4Addr,
    time::{Duration, Instant},
};

use cookies::SharedJars;
use packet_core::{Auth, Check, Id, Method, Network, Request, Resolved, Target};
use reqwest::{Client, header::CONTENT_TYPE, redirect, retry};
use tokio::runtime::{Builder, Runtime};
use tokio_util::task::AbortOnDropHandle;
use url::Host;

const MAX_BYTES: usize = 2 * 1024 * 1024;

pub struct HttpClient {
    runtime: Runtime,
    http: Client,
}

pub struct Prepared {
    capture: Option<packet_core::CaptureRule>,
    refresh_warning: Option<String>,
    signer: Option<packet_core::JwtSigner>,
    timeout: Duration,
    redirects: bool,
    local_exception: bool,
    resolved: Resolved,
    method: Method,
    scope: Option<Id>,
    cookies: Option<String>,
    jars: SharedJars,
    confirmation: Option<String>,
}

pub struct Authorized(Prepared);

pub struct Reply {
    pub captures: captures::Captures,
    pub status: String,
    pub elapsed_ms: u128,
    pub media_type: String,
    pub data: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

impl Reply {
    pub fn bytes(&self) -> usize {
        self.captures.original_bytes.unwrap_or(self.data.len())
    }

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

fn loopback(url: &url::Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    }
}

pub fn local_origin(input: &str) -> Check<String> {
    let error = "Enter an HTTPS loopback origin, e.g. https://localhost:8443.";
    let url = url::Url::parse(input.trim()).map_err(|_| error)?;
    if url.scheme() != "https"
        || !loopback(&url)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error);
    }
    Ok(url.origin().ascii_serialization())
}

impl Prepared {
    pub fn new(
        request: &Request,
        target: Target<'_>,
        inherited: &Auth,
        jars: SharedJars,
    ) -> Check<Self> {
        Self::with_network(request, target, inherited, jars, &Network::default())
    }

    pub fn with_network(
        request: &Request,
        target: Target<'_>,
        inherited: &Auth,
        jars: SharedJars,
        network: &Network,
    ) -> Check<Self> {
        network.validate()?;
        if request.needs_target_check {
            return Err("Verify the history draft’s target in the editor before sending.");
        }
        request.safe_to_store()?;
        if let Some(rule) = &request.fields.capture {
            rule.destination(target.environment)?;
        }
        let refresh_warning = target
            .environment
            .filter(|env| env.captures.values().any(|s| s.failed))
            .map(|env| env.preview(request, inherited, "preview"))
            .transpose()?
            .and_then(|p| p.refresh_warning);
        let url = target.destination(&request.url)?;
        let local = loopback(&url);
        if url.scheme() != "https" && !local {
            return Err("Use HTTPS outside localhost and loopback addresses.");
        }
        let (resolved, signer) = target.prepare(request, inherited)?;
        let method = request.method;
        let production = target.environment.is_some_and(|env| env.production);
        let write = method.is_write();
        let query_key = resolved.query_credentials;
        let scope = target.environment.map(|env| env.id);
        let cookies = if request.fields.omit_cookies || !network.send_cookies {
            None
        } else {
            Some(
                jars.lock()
                    .map_err(|_| "Cookie jar unavailable.")?
                    .header(scope, &resolved.url),
            )
        };
        let local_exception = local
            && !production
            && url.scheme() == "https"
            && network.local_tls_exception.as_ref() == Some(&url.origin().ascii_serialization());
        let redirects = network.follow_redirects
            && matches!(method, Method::Get | Method::Head)
            && resolved.body.is_empty()
            && !query_key
            && resolved.headers.is_empty()
            && signer.is_none()
            && cookies.as_ref().is_none_or(String::is_empty)
            && !local_exception;
        let mut confirmation = (!local || (production && write) || query_key || local_exception)
            .then(|| {
                format!(
                    "{} {} to {} · {}?{}",
                    if production { "Production:" } else { "Send" },
                    method.label(),
                    url.origin().ascii_serialization(),
                    target.environment.map_or("No environment", |env| &env.name),
                    if query_key {
                        " Query credentials can appear in server logs."
                    } else {
                        ""
                    }
                )
            });
        if local_exception {
            confirmation
                .get_or_insert_default()
                .push_str(" TLS verification is off for this local origin.");
        }
        if let Some(warning) = &refresh_warning {
            confirmation
                .get_or_insert_default()
                .push_str(&format!(" {warning}"));
        }
        Ok(Self {
            capture: request.fields.capture.clone(),
            refresh_warning,
            signer,
            timeout: Duration::from_secs(network.timeout.into()),
            redirects,
            local_exception,
            resolved,
            method,
            scope,
            jars,
            cookies,
            confirmation,
        })
    }

    pub fn confirmation(&self) -> Option<&str> {
        self.confirmation.as_deref()
    }

    fn check_cookies(&self, jars: &cookies::Jars) -> Check<()> {
        if let Some(cookies) = &self.cookies
            && jars.header(self.scope, &self.resolved.url) != *cookies
        {
            return Err("Cookies changed. Review and send again.");
        }
        Ok(())
    }

    pub fn authorize(mut self, confirmed: bool) -> Check<Authorized> {
        if self.confirmation.is_some() && !confirmed {
            return Err("Cancelled before sending.");
        }
        if let Some(signer) = self.signer.take() {
            self.resolved.headers.push(signer.header()?);
        }
        Ok(Authorized(self))
    }
}

/// Compose the preview without reading credential values or cookie jars.
pub fn redacted_command(request: &Request, target: Target<'_>, inherited: &Auth) -> Check<String> {
    let url = target.destination(&request.url)?;
    let origin = url.origin().ascii_serialization().replace('\'', "'\\''");
    let mut command = format!("curl -X {} '{origin}/REDACTED'", request.method.label());
    let auth = request.fields.effective_auth(inherited);
    if auth.header().is_some() {
        command.push_str(" -H 'REDACTED: REDACTED'");
    }
    for _ in request.fields.headers.iter().filter(|h| h.enabled) {
        command.push_str(" -H 'REDACTED: REDACTED'");
    }
    if request
        .cases
        .iter()
        .any(|c| c.id == request.selected && !c.body.is_empty())
    {
        command.push_str(" --data-raw 'REDACTED'");
    }
    Ok(command)
}

impl HttpClient {
    pub fn new() -> Result<Self, &'static str> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| "Could not start the HTTP worker.")?;
        let http = transport()
            .build()
            .map_err(|_| "Could not start the HTTP client.")?;
        Ok(Self { runtime, http })
    }

    /// Dropping the returned future cancels the worker, including a pending body read.
    pub fn send(
        &self,
        request: Authorized,
    ) -> impl Future<Output = Result<Reply, &'static str>> + use<> {
        let http = self.http.clone();
        let task = AbortOnDropHandle::new(self.runtime.spawn(execute(http, request.0)));
        async move { task.await.map_err(|_| "HTTP worker stopped.")? }
    }
}

fn transport() -> reqwest::ClientBuilder {
    Client::builder()
        .no_proxy()
        .resolve("localhost", (Ipv4Addr::LOCALHOST, 0).into())
        .redirect(redirect::Policy::none())
        .retry(retry::never())
        .referer(false)
}

fn describe(error: reqwest::Error) -> &'static str {
    use std::error::Error;

    // Never pass reqwest's error string to the UI: it can contain the full URL.
    if error.is_timeout() {
        "Request timed out."
    } else if error.is_connect() {
        let https = error.url().is_some_and(|url| url.scheme() == "https");
        let mut cause = error.source();
        while let Some(source) = cause {
            // Hyper's DNS connector exposes its category through Display.
            if source.to_string() == "dns error" {
                return "DNS lookup failed. Check the host name.";
            }
            // hyper-rustls wraps the handshake's I/O error in io::Error::other.
            if https
                && let Some(io) = source.downcast_ref::<std::io::Error>()
                && (io
                    .get_ref()
                    .is_some_and(|inner| inner.is::<std::io::Error>())
                    || matches!(
                        io.kind(),
                        std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof
                    ))
            {
                return "TLS handshake failed. Check the certificate and HTTPS port.";
            }
            cause = source.source();
        }
        "Could not connect. Check the server and port."
    } else {
        "Could not read the HTTP response."
    }
}

async fn execute(http: Client, request: Prepared) -> Result<Reply, &'static str> {
    let started = Instant::now();
    // Never reuse a connection with relaxed TLS for any other request.
    let http = if request.local_exception {
        transport()
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|_| "Could not start local TLS client.")?
    } else {
        http
    };
    if request.cookies.is_some() {
        let jars = request.jars.lock().map_err(|_| "Cookie jar unavailable.")?;
        request.check_cookies(&jars)?;
    }
    let method =
        reqwest::Method::from_bytes(request.method.label().as_bytes()).expect("built-in method");
    let Resolved {
        url, headers, body, ..
    } = request.resolved;
    let mut builder = http
        .request(method.clone(), url.clone())
        .timeout(request.timeout);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    if let Some(cookies) = request.cookies
        && !cookies.is_empty()
    {
        let mut value = reqwest::header::HeaderValue::from_str(&cookies)
            .map_err(|_| "Invalid cookie header.")?;
        value.set_sensitive(true);
        builder = builder.header(reqwest::header::COOKIE, value);
    }
    if !body.is_empty() {
        builder = builder.body(body);
    }
    let mut response = builder.send().await.map_err(describe)?;
    for hop in 0..=5 {
        if let Ok(mut jars) = request.jars.lock() {
            for header in response.headers().get_all(reqwest::header::SET_COOKIE) {
                if let Ok(value) = header.to_str() {
                    jars.receive(request.scope, response.url(), value);
                }
            }
        }
        if !request.redirects
            || hop == 5
            || !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308)
        {
            break;
        }
        let Some(next) = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| response.url().join(s).ok())
        else {
            break;
        };
        if next.origin() != url.origin() || !next.username().is_empty() || next.password().is_some()
        {
            break;
        }
        let remaining = request
            .timeout
            .checked_sub(started.elapsed())
            .ok_or("Request timed out.")?;
        response = http
            .request(method.clone(), next)
            .timeout(remaining)
            .send()
            .await
            .map_err(describe)?;
    }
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
    let mut reply = Reply {
        captures: Default::default(),
        status,
        elapsed_ms: started.elapsed().as_millis(),
        media_type,
        data,
        headers,
    };
    captures::process(&mut reply, request.capture.as_ref());
    Ok(reply)
}

#[cfg(test)]
mod tests;
