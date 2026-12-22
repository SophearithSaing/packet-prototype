//! Per-environment session jars. Packet initiates direct requests, with no
//! third-party document context or automatic redirect chain.
pub use cookie::SameSite;
use cookie::{Cookie, time::OffsetDateTime};
use packet_core::{Check, Id};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
};
use url::Url;

pub type SharedJars = Arc<Mutex<Jars>>;

#[derive(Default)]
pub struct Jars(HashMap<Option<Id>, Vec<StoredCookie>>);

#[derive(Clone)]
pub struct StoredCookie {
    pub id: Id,
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub host_only: bool,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<SameSite>,
    pub expires: Option<i64>,
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn domain_matches(host: &str, domain: &str, host_only: bool) -> bool {
    host == domain
        || (!host_only
            && host.parse::<IpAddr>().is_err()
            && host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.')))
}

impl StoredCookie {
    pub fn new(url: &Url) -> Self {
        Self {
            id: Id::new_v4(),
            name: String::new(),
            value: String::new(),
            domain: url.host_str().unwrap_or_default().into(),
            path: "/".into(),
            host_only: true,
            secure: url.scheme() == "https",
            http_only: false,
            same_site: None,
            expires: None,
        }
    }

    fn tuple(&self) -> (&str, &str, &str) {
        (&self.name, &self.domain, &self.path)
    }

    fn validate(&self, url: &Url) -> Check<()> {
        if self.name.is_empty()
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        {
            return Err("Name: enter a valid cookie name.");
        }
        if !self
            .value
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"\";,\\ ".contains(&b))
        {
            return Err("Value: remove spaces or invalid cookie characters.");
        }
        if self.name.len() + self.value.len() > 4096 {
            return Err("Value: cookie exceeds 4096 bytes.");
        }
        let host = url.host_str().ok_or("Domain: no host selected.")?;
        let domain = &self.domain;
        if domain.is_empty()
            || domain.ends_with('.')
            || !domain_matches(host, domain, self.host_only)
        {
            return Err("Domain: choose the current host or a parent domain.");
        }
        let literal =
            domain.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() || domain == "localhost";
        if (literal && !self.host_only) || (!literal && psl::domain_str(domain).is_none()) {
            return Err("Domain: public suffixes are invalid. Use host-only for local addresses.");
        }
        if !self.path.starts_with('/') || self.path.contains([';', '\r', '\n']) {
            return Err("Path: begin with / and remove separators.");
        }
        if self.same_site == Some(SameSite::None) && !self.secure {
            return Err("SameSite=None requires Secure.");
        }
        if self.name.starts_with("__Host-") && (!self.host_only || self.path != "/" || !self.secure)
        {
            return Err("__Host- requires Secure, host-only and path /.");
        }
        if self.name.starts_with("__Secure-") && !self.secure {
            return Err("__Secure- requires Secure.");
        }
        Ok(())
    }

    pub fn excluded(&self, url: &Url) -> Option<&'static str> {
        if self.expires.is_some_and(|t| t <= now()) {
            return Some("Expired");
        }
        if !domain_matches(
            url.host_str().unwrap_or_default(),
            &self.domain,
            self.host_only,
        ) {
            return Some("Different domain");
        }
        if self.secure && url.scheme() != "https" {
            return Some("Requires HTTPS");
        }
        if !url.path().strip_prefix(&self.path).is_some_and(|rest| {
            rest.is_empty() || self.path.ends_with('/') || rest.starts_with('/')
        }) {
            return Some("Path does not match");
        }
        None
    }

    fn parse(url: &Url, header: &str) -> Option<Self> {
        let parsed = Cookie::parse(header).ok()?;
        let mut item = Self::new(url);
        item.name = parsed.name().to_owned();
        item.value = parsed.value().to_owned();
        item.host_only = parsed.domain().is_none();
        if let Some(domain) = parsed.domain() {
            item.domain = domain.to_ascii_lowercase();
        }
        item.path = parsed
            .path()
            .filter(|path| path.starts_with('/'))
            .or_else(|| {
                url.path()
                    .rsplit_once('/')
                    .map(|(parent, _)| parent)
                    .filter(|parent| !parent.is_empty())
            })
            .unwrap_or("/")
            .into();
        item.secure = parsed.secure().unwrap_or(false);
        item.http_only = parsed.http_only().unwrap_or(false);
        item.same_site = parsed.same_site();
        item.expires = parsed
            .max_age()
            .map(|age| now().saturating_add(age.whole_seconds()))
            .or_else(|| parsed.expires_datetime().map(|d| d.unix_timestamp()));
        if item.secure && url.scheme() != "https" {
            return None;
        }
        if item.name.starts_with("__Host-") && parsed.path() != Some("/") {
            return None;
        }
        item.validate(url).ok()?;
        Some(item)
    }
}

impl Jars {
    pub fn list(&self, scope: Option<Id>) -> &[StoredCookie] {
        self.0.get(&scope).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn clear(&mut self, scope: Id) {
        self.0.remove(&Some(scope));
    }

    pub fn remove(&mut self, scope: Option<Id>, id: Id) {
        self.0.entry(scope).or_default().retain(|c| c.id != id);
    }

    pub fn save(&mut self, scope: Option<Id>, url: &Url, mut item: StoredCookie) -> Check<()> {
        item.domain = item.domain.trim_start_matches('.').to_ascii_lowercase();
        item.validate(url)?;
        if item
            .expires
            .is_some_and(|t| t <= now() || OffsetDateTime::from_unix_timestamp(t).is_err())
        {
            return Err("Expiry: choose a future Unix timestamp or leave it blank.");
        }
        let jar = self.0.entry(scope).or_default();
        if jar
            .iter()
            .any(|c| c.tuple() == item.tuple() && c.id != item.id)
        {
            return Err("Name: this domain and path already have a cookie with that name.");
        }
        if let Some(old) = jar.iter_mut().find(|c| c.id == item.id) {
            *old = item;
        } else {
            if jar.len() >= 300 {
                return Err("Cookie limit reached for this environment.");
            }
            jar.push(item);
        }
        Ok(())
    }

    pub fn receive(&mut self, scope: Option<Id>, url: &Url, header: &str) {
        let Some(mut item) = StoredCookie::parse(url, header) else {
            return;
        };
        if let Some(old) = self.list(scope).iter().find(|c| c.tuple() == item.tuple()) {
            if old.secure && url.scheme() != "https" {
                return;
            }
            item.id = old.id;
        }
        if item.expires.is_some_and(|t| t <= now()) {
            self.remove(scope, item.id);
        } else {
            let _ = self.save(scope, url, item);
        }
    }

    pub fn header(&self, scope: Option<Id>, url: &Url) -> String {
        let mut cookies: Vec<_> = self
            .list(scope)
            .iter()
            .filter(|c| c.excluded(url).is_none())
            .collect();
        cookies.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        cookies
            .into_iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_paths_expiry_and_secure() {
        let a = Some(Id::new_v4());
        let b = Some(Id::new_v4());
        let url = Url::parse("https://shop.example.com/cart/preview").unwrap();
        let mut jars = Jars::default();
        for line in [
            "a=one; Secure; Path=/",
            "a=two; Path=/cart",
            "a=bad; Domain=com",
            "b=bad; SameSite=None",
            "c=bad; Domain=unrelated.org",
        ] {
            jars.receive(a, &url, line);
        }
        assert_eq!(jars.header(a, &url), "a=two; a=one");
        assert_eq!(jars.header(b, &url), "");
        assert_eq!(jars.header(None, &url), "");
        assert_eq!(
            jars.header(a, &Url::parse("http://shop.example.com/carts").unwrap()),
            ""
        );
        jars.receive(a, &url, "a=; Path=/cart; Max-Age=0");
        assert_eq!(jars.header(a, &url), "a=one");
        let mut duplicate = jars.list(a)[0].clone();
        duplicate.id = Id::new_v4();
        assert!(jars.save(a, &url, duplicate).is_err());
    }
}
