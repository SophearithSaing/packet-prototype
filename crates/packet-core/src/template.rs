use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use http::header::{HeaderName, HeaderValue};
use url::{Url, form_urlencoded};

mod jwt;
pub use jwt::{Jwt, JwtAlgorithm, JwtSigner};

pub type Check<T> = Result<T, &'static str>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Value {
    Text(String),
    Secret(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub captures: std::collections::BTreeMap<String, CaptureStatus>,
    pub id: Id,
    pub name: String,
    pub production: bool,
    pub variables: Vec<Variable>,
}

impl Environment {
    pub fn new(name: &str) -> Self {
        Self {
            captures: Default::default(),
            id: Id::new_v4(),
            name: name.trim().into(),
            production: false,
            variables: vec![],
        }
    }

    pub fn duplicate(&self, name: &str) -> Self {
        let mut copy = Self::new(name);
        copy.production = self.production;
        copy.variables = self
            .variables
            .iter()
            .map(|v| Variable {
                name: v.name.clone(),
                value: match &v.value {
                    Value::Text(text) => Value::Text(text.clone()),
                    Value::Secret(_) => Value::Secret(Id::new_v4()),
                },
            })
            .collect();
        copy
    }

    pub fn validate(&self) -> Check<()> {
        let mut names = HashSet::new();
        if self.id.is_nil() {
            return Err("Invalid environment identifier.");
        }
        if self
            .variables
            .iter()
            .any(|v| sensitive(&v.name) && matches!(&v.value,Value::Text(text) if !text.is_empty()))
        {
            return Err("Mark credential variables as Secret before saving.");
        }
        for name in std::iter::once(&self.name).chain(self.variables.iter().map(|v| &v.name)) {
            if name.is_empty() || name.trim() != name || name.contains(['{', '}', '\r', '\n']) {
                return Err("Use nonempty names without braces or surrounding spaces.");
            }
        }
        if self.variables.iter().any(|v| !names.insert(&v.name)) {
            return Err("Variable names must be unique in this environment.");
        }
        Ok(())
    }
}

pub trait Credentials {
    fn read(&self, scope: Option<Id>, key: Id) -> Check<String>;
    fn write(&self, scope: Option<Id>, key: Id, value: &str) -> Check<()>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Credential {
    #[default]
    Missing,
    Variable(String),
    Stored(std::collections::BTreeMap<Id, Id>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scheme {
    #[default]
    Inherit,
    None,
    Bearer,
    Basic,
    HeaderKey,
    QueryKey,
    Jwt,
}

impl Scheme {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inherit => "Inherit",
            Self::None => "No auth",
            Self::Bearer => "Bearer",
            Self::Basic => "Basic",
            Self::HeaderKey => "API key · Header",
            Self::QueryKey => "API key · Query",
            Self::Jwt => "JWT Bearer",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Auth {
    pub scheme: Scheme,
    pub name: String,
    pub credential: Credential,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jwt: Option<Jwt>,
}

impl Auth {
    pub fn header(&self) -> Option<&str> {
        match self.scheme {
            Scheme::Bearer | Scheme::Basic | Scheme::Jwt => Some("Authorization"),
            Scheme::HeaderKey => Some(&self.name),
            _ => None,
        }
    }
}

impl Library {
    pub fn environment(&self) -> Option<&Environment> {
        self.environments
            .iter()
            .find(|e| Some(e.id) == self.active_environment)
    }

    pub fn collection(&self, mut parent: Option<Id>) -> Option<&Entry> {
        while let Some(id) = parent {
            let entry = self.get(id)?;
            if entry.kind == Kind::Collection {
                return Some(entry);
            }
            parent = entry.parent;
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub enabled: bool,
    pub name: String,
    pub value: String,
    pub equals: bool,
}

impl Field {
    pub fn new(name: &str, value: &str) -> Self {
        Self {
            enabled: true,
            name: name.into(),
            value: value.into(),
            equals: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<CaptureRule>,
    pub params: Vec<Field>,
    pub headers: Vec<Field>,
    pub auth: Auth,
    pub omit_cookies: bool,
}

fn split_url(url: &str) -> (&str, &str, &str) {
    let (url, fragment) = url.split_at(url.find('#').unwrap_or(url.len()));
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    (base, query, fragment)
}

fn encoded(value: &str) -> String {
    form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn template_component(value: &str) -> String {
    encoded(value).replace("%7B", "{").replace("%7D", "}")
}

fn query(rows: &[Field], mut component: impl FnMut(&str) -> Check<String>) -> Check<String> {
    let mut parts = vec![];
    for row in rows
        .iter()
        .filter(|r| r.enabled && (!r.name.is_empty() || !r.value.is_empty()))
    {
        let mut part = component(&row.name)?;
        if row.equals || !row.value.is_empty() {
            part.push('=');
            part.push_str(&component(&row.value)?);
        }
        parts.push(part);
    }
    Ok(parts.join("&"))
}

impl Fields {
    pub fn effective_auth<'a>(&'a self, inherited: &'a Auth) -> &'a Auth {
        if self.auth.scheme == Scheme::Inherit {
            inherited
        } else {
            &self.auth
        }
    }

    pub fn sync_url(&mut self, url: &str) {
        let (_, raw, _) = split_url(url);
        let mut next = raw
            .split('&')
            .filter_map(|pair| {
                let (name, value) = form_urlencoded::parse(pair.as_bytes()).next()?;
                Some(Field {
                    enabled: true,
                    name: name.into_owned(),
                    value: value.into_owned(),
                    equals: pair.contains('='),
                })
            })
            .collect::<Vec<_>>();
        for (i, row) in self.params.iter().enumerate().filter(|(_, r)| !r.enabled) {
            next.insert(i.min(next.len()), row.clone());
        }
        self.params = next;
    }

    pub fn display_url(&self, original: &str) -> String {
        let (base, _, fragment) = split_url(original);
        let query = query(&self.params, |s| Ok(template_component(s))).unwrap();
        let sep = if query.is_empty() { "" } else { "?" };
        format!("{base}{sep}{query}{fragment}")
    }
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Text => "Text",
            Self::Form => "URL encoded",
            Self::Multipart => "Multipart",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Text => "text/plain",
            Self::Form => "application/x-www-form-urlencoded",
            Self::Multipart => "multipart/form-data",
        }
    }
}

pub fn sensitive(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace('_', "-");
    [
        "authorization",
        "cookie",
        "token",
        "api-key",
        "apikey",
        "password",
        "secret",
    ]
    .iter()
    .any(|k| name.contains(k))
}

/// Return the credential as it appears after the Bearer scheme on the wire.
pub fn bearer_token(secret: &str) -> &str {
    let mut token = secret.trim();
    while token
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("Bearer "))
    {
        token = token[7..].trim_start();
    }
    token
}

fn reference(value: &str) -> bool {
    value
        .strip_prefix("{{")
        .and_then(|v| v.strip_suffix("}}"))
        .is_some_and(|name| !name.is_empty() && !name.contains(['{', '}']))
}

impl Request {
    pub fn safe_to_store(&self) -> Check<()> {
        let mut fields = self.fields.clone();
        fields.sync_url(&self.url);
        if Url::parse(&self.url)
            .is_ok_and(|url| !url.username().is_empty() || url.password().is_some())
            || fields
                .params
                .iter()
                .chain(&self.fields.params)
                .chain(&fields.headers)
                .any(|r| sensitive(&r.name) && !r.value.is_empty() && !reference(&r.value))
        {
            return Err("Use Auth or a secret variable for credentials before saving.");
        }
        Ok(())
    }
}

pub struct Target<'a> {
    pub environment: Option<&'a Environment>,
    pub credentials: &'a dyn Credentials,
}

pub struct Resolved {
    pub url: Url,
    pub query_credentials: bool,
    pub headers: Vec<(HeaderName, HeaderValue)>,
    pub body: String,
}

fn walk_template(mut rest: &str, mut visit: impl FnMut(&str, &str) -> Check<()>) -> Check<&str> {
    while let Some((prefix, tail)) = rest.split_once("{{") {
        let (key, next) = tail
            .split_once("}}")
            .ok_or("Unclosed variable reference.")?;
        visit(prefix, key.trim())?;
        rest = next;
    }
    Ok(rest)
}

impl Target<'_> {
    fn variable(&self, key: &str) -> Check<&Value> {
        let env = self
            .environment
            .ok_or("Choose an environment for the variables in this request.")?;
        let variable = env
            .variables
            .iter()
            .find(|v| v.name == key)
            .ok_or("Missing variable in this environment.")?;
        Ok(&variable.value)
    }

    fn substitute(&self, text: &str, allow_secret: bool) -> Check<String> {
        self.expand(text, allow_secret).map(|(value, _)| value)
    }

    fn expand(&self, text: &str, allow_secret: bool) -> Check<(String, bool)> {
        let mut secret = false;
        let mut result = String::new();
        let rest = walk_template(text, |part, key| {
            let value = match self.variable(key)? {
                Value::Text(text) => text.clone(),
                Value::Secret(id) if allow_secret => {
                    secret = true;
                    self.credentials.read(self.environment.map(|e| e.id), *id)?
                }
                Value::Secret(_) => return Err("Secrets cannot be used in a host or path."),
            };
            if value.is_empty() {
                return Err("An environment variable is empty.");
            }
            result.push_str(part);
            result.push_str(&value);
            Ok(())
        })?;
        result.push_str(rest);
        Ok((result, secret))
    }

    pub fn destination(&self, address: &str) -> Check<Url> {
        let (base, _, _) = split_url(address.trim());
        let base = self.substitute(base, false)?;
        let url = Url::parse(&base).map_err(|_| "Enter a complete HTTP or HTTPS URL.")?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || url.username() != ""
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || base.contains(['\r', '\n', '\\'])
        {
            return Err("Use an HTTP(S) address without credentials or embedded query variables.");
        }
        Ok(url)
    }

    /// Check the current editor buffers without accessing the credential store.
    pub fn check_references(
        &self,
        address: &str,
        fields: &Fields,
        auth: &Auth,
        body: &str,
    ) -> Check<()> {
        if !address.is_empty() {
            self.destination(address)?;
        }
        let check = |text: &str| -> Check<()> {
            walk_template(text, |_, key| match self.variable(key)? {
                Value::Text(value) if value.is_empty() => Err("An environment variable is empty."),
                _ => Ok(()),
            })?;
            Ok(())
        };
        for row in fields.params.iter().filter(|row| row.enabled) {
            check(&row.name)?;
            check(&row.value)?;
        }
        for row in fields.headers.iter().filter(|row| row.enabled) {
            check(&row.value)?;
        }
        if auth.scheme == Scheme::Basic {
            check(&auth.name)?;
        }
        if !matches!(auth.scheme, Scheme::Inherit | Scheme::None) {
            self.credential_id(auth)?;
        }
        if auth.scheme == Scheme::Jwt {
            self.check_jwt_claims(auth)?;
        }
        check(body)
    }

    fn credential_id(&self, auth: &Auth) -> Check<Id> {
        let scope = self.environment.map(|e| e.id);
        let missing = "Set a credential for this environment in Auth.";
        match &auth.credential {
            Credential::Missing => Err(missing),
            Credential::Variable(key) => match self.variable(key)? {
                Value::Secret(id) => Ok(*id),
                Value::Text(_) => Err("Choose a Secret variable for authentication."),
            },
            Credential::Stored(map) => map.get(&scope.unwrap_or_default()).copied().ok_or(missing),
        }
    }

    fn credential(&self, auth: &Auth) -> Check<String> {
        let value = self.credentials.read(
            self.environment.map(|env| env.id),
            self.credential_id(auth)?,
        )?;
        if value.trim().is_empty() {
            Err("Set a credential for this environment in Auth.")
        } else {
            Ok(value)
        }
    }

    pub fn resolve(&self, request: &Request, inherited: &Auth) -> Check<Resolved> {
        let (mut resolved, signer) = self.prepare(request, inherited)?;
        if let Some(signer) = signer {
            resolved.headers.push(signer.header()?);
        }
        Ok(resolved)
    }

    /// Freeze the validated inputs, leaving time-based signing until confirmation.
    pub fn prepare(
        &self,
        request: &Request,
        inherited: &Auth,
    ) -> Check<(Resolved, Option<JwtSigner>)> {
        let mut url = self.destination(&request.url)?;
        let mut fields = request.fields.clone();
        fields.sync_url(&request.url);
        let auth = fields.effective_auth(inherited);
        let mut query_credentials = auth.scheme == Scheme::QueryKey;
        let params = query(&fields.params, |s| {
            let (value, secret) = self.expand(s, true)?;
            query_credentials |= secret;
            Ok(encoded(&value))
        })?;
        if !params.is_empty() {
            url.set_query(Some(&params));
        }
        let case = request
            .cases
            .iter()
            .find(|case| case.id == request.selected)
            .ok_or("Select a payload.")?;
        let (body, content_type) = self.body(case, &format!("packet-{}", Id::new_v4()))?;
        // Only the actual request must parse. A preview can contain an
        // unquoted REDACTED in place of a number or other JSON value.
        if case.format == Format::Json
            && !body.is_empty()
            && serde_json::from_str::<serde_json::Value>(&body).is_err()
        {
            return Err("Invalid JSON after substitution. Check the body or choose Text.");
        }
        let mut headers = vec![];
        let mut content = false;
        let mut authorization = false;
        for field in fields
            .headers
            .iter()
            .filter(|f| f.enabled && (!f.name.is_empty() || !f.value.is_empty()))
        {
            let name = header_name(&field.name)?;
            if auth
                .header()
                .is_some_and(|key| key.eq_ignore_ascii_case(name.as_str()))
            {
                return Err("A manual header conflicts with Auth.");
            }
            if name == "authorization" && std::mem::replace(&mut authorization, true) {
                return Err("Only one Authorization header is allowed.");
            }
            let value = self.substitute(&field.value, true)?;
            if name == "content-type" {
                if content
                    || case.format == Format::Multipart
                    || (!body.is_empty()
                        && !value
                            .split(';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .eq_ignore_ascii_case(case.format.content_type()))
                {
                    return Err("Content-Type conflicts with the selected body format.");
                }
                content = true;
            }
            headers.push((name, header_value(&value)?));
        }
        if !content && !body.is_empty() {
            headers.push((http::header::CONTENT_TYPE, header_value(&content_type)?));
        }
        let mut signer = None;
        if auth.scheme == Scheme::Jwt {
            signer = Some(self.jwt_signer(auth)?);
        } else if let Some(name) = auth.header() {
            let name = header_name(name)?;
            if name == "content-type" {
                return Err("Choose a different API key header.");
            }
            let secret = self.credential(auth)?;
            let value = match auth.scheme {
                Scheme::Bearer => format!("Bearer {}", bearer_token(&secret)),
                Scheme::Basic => {
                    let user = self.substitute(&auth.name, true)?;
                    if user.contains(':') {
                        return Err("A Basic username cannot contain a colon.");
                    }
                    format!("Basic {}", STANDARD.encode(format!("{user}:{secret}")))
                }
                _ => secret,
            };
            headers.push((name, header_value(&value)?));
        } else if auth.scheme == Scheme::QueryKey {
            if auth.name.trim().is_empty() || url.query_pairs().any(|(key, _)| key == auth.name) {
                return Err("Use a unique API key parameter name.");
            }
            url.query_pairs_mut()
                .append_pair(&auth.name, &self.credential(auth)?);
        }
        Ok((
            Resolved {
                url,
                query_credentials,
                headers,
                body,
            },
            signer,
        ))
    }

    fn body(&self, case: &Case, boundary: &str) -> Check<(String, String)> {
        let mut content = case.format.content_type().to_owned();
        if matches!(case.format, Format::Json | Format::Text) {
            return Ok((self.substitute(&case.body, true)?, content));
        }
        let mut result = String::new();
        for line in case.body.lines().filter(|s| !s.is_empty()) {
            let (name, value) = line
                .split_once('=')
                .ok_or("Use one name=value per form line.")?;
            let name = self.substitute(name, true)?;
            let value = self.substitute(value, true)?;
            if name.is_empty() || name.contains(['\r', '\n', '"', '\\']) {
                return Err("Invalid form field name.");
            }
            if case.format == Format::Form {
                if !result.is_empty() {
                    result.push('&');
                }
                result.push_str(&format!("{}={}", encoded(&name), encoded(&value)));
            } else {
                result.push_str(&format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"));
            }
        }
        if case.format == Format::Multipart {
            content.push_str(&format!("; boundary={boundary}"));
            result.push_str(&format!("--{boundary}--\r\n"));
        }
        Ok((result, content))
    }
}

/// Build display data from the template. The preview never reads a credential
/// or copies a value from a resolved header, query or body.
pub struct Preview {
    pub refresh_warning: Option<String>,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub variables: Vec<String>,
    pub body_substitutions: bool,
}

struct Mask;
impl Credentials for Mask {
    fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
        Ok("REDACTED".into())
    }
    fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
        unreachable!()
    }
}

impl Environment {
    pub fn preview(&self, request: &Request, inherited: &Auth, boundary: &str) -> Check<Preview> {
        let target = Target {
            environment: Some(self),
            credentials: &Mask,
        };
        let mut variables = Vec::new();
        let mut stale = Vec::new();
        let mut record = |text: &str| -> Check<()> {
            walk_template(text, |_, name| {
                let kind = match target.variable(name)? {
                    Value::Text(_) => "Text",
                    Value::Secret(_) => "Secret",
                };
                let label = format!("{name} ({kind})");
                if !variables.contains(&label) {
                    variables.push(label);
                    if self.captures.get(name).is_some_and(|status| status.failed) {
                        stale.push(name.to_string());
                    }
                }
                Ok(())
            })?;
            Ok(())
        };
        let case = request
            .cases
            .iter()
            .find(|case| case.id == request.selected)
            .ok_or("Select a payload.")?;
        let mut fields = request.fields.clone();
        fields.sync_url(&request.url);
        let auth = request.fields.effective_auth(inherited);
        let mut url = target.destination(&request.url)?;
        record(split_url(&request.url).0)?;
        for row in fields.params.iter_mut().filter(|r| r.enabled) {
            record(&row.name)?;
            record(&row.value)?;
            row.name = target.substitute(&row.name, true)?;
            row.value = if sensitive(&row.name) && !row.value.is_empty() {
                "REDACTED".into()
            } else {
                target.substitute(&row.value, true)?
            };
        }
        let params = query(&fields.params, |s| Ok(encoded(s)))?;
        if !params.is_empty() {
            url.set_query(Some(&params));
        }
        let mut headers = vec![];
        for row in fields
            .headers
            .iter()
            .filter(|h| h.enabled && !h.name.is_empty())
        {
            record(&row.value)?;
            let value = if sensitive(&row.name) {
                "REDACTED".into()
            } else {
                target.substitute(&row.value, true)?
            };
            headers.push((row.name.clone(), value));
        }
        record(&case.body)?;
        let (body, content_type) = target.body(case, boundary)?;
        if !body.is_empty()
            && !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".into(), content_type));
        }
        if auth.scheme == Scheme::Basic {
            record(&auth.name)?;
        }
        if auth.scheme == Scheme::Jwt
            && let Some(jwt) = &auth.jwt
        {
            record(&jwt.claims)?;
        }
        if let Some(name) = auth.header() {
            headers.push((name.into(), "REDACTED".into()));
        } else if auth.scheme == Scheme::QueryKey {
            url.query_pairs_mut().append_pair(&auth.name, "REDACTED");
        }
        if !matches!(auth.scheme, Scheme::None | Scheme::Inherit) {
            match &auth.credential {
                Credential::Variable(key) => record(&format!("{{{{{key}}}}}"))?,
                Credential::Stored(_) => variables.push("Auth (credential store)".into()),
                Credential::Missing => {}
            }
        }
        Ok(Preview {
            refresh_warning: (!stale.is_empty()).then(|| {
                format!(
                    "Last capture failed. Use the previous value for {}?",
                    stale.join(", ")
                )
            }),
            url,
            headers,
            body,
            variables,
            body_substitutions: case.body.contains("{{"),
        })
    }
}

fn header_name(name: &str) -> Check<HeaderName> {
    let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| "Invalid header name.")?;
    match name.as_str() {
        "cookie"
        | "host"
        | "connection"
        | "content-length"
        | "transfer-encoding"
        | "upgrade"
        | "proxy-authorization"
        | "te"
        | "trailer" => Err("This header is managed by Packet."),
        _ => Ok(name),
    }
}

fn header_value(value: &str) -> Check<HeaderValue> {
    let mut value = HeaderValue::from_str(value)
        .map_err(|_| "Invalid header value. Remove line breaks or control characters.")?;
    value.set_sensitive(true);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Unavailable;
    impl Credentials for Unavailable {
        fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
            Err("No credential store.")
        }
        fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
            Err("No credential store.")
        }
    }

    #[test]
    fn ordered_queries_keep_disabled_rows_and_encode_once() {
        let mut request = Request::new(
            Method::Get,
            "{{host}}/?x=1&x=a%2Bb&x={{value}}&flag#test".into(),
        );
        let mut disabled = Field::new("off", "ignored");
        disabled.enabled = false;
        request.fields.sync_url(&request.url);
        request.fields.params.insert(1, disabled.clone());
        request.fields.sync_url(&request.url);
        assert_eq!(request.fields.params[1], disabled);
        assert_eq!(request.fields.display_url("{{host}}/#test"), request.url);
        let mut env = Environment::new("A");
        for (name, text) in [("host", "http://localhost"), ("value", "&= /%")] {
            env.variables.push(Variable {
                name: name.into(),
                value: Value::Text(text.into()),
            });
        }
        let target = Target {
            environment: Some(&env),
            credentials: &Unavailable,
        };
        let resolved = target.resolve(&request, &Auth::default()).unwrap();
        assert_eq!(
            resolved.url.query(),
            Some("x=1&x=a%2Bb&x=%26%3D+%2F%25&flag")
        );
    }

    #[test]
    fn validate_after_substitution_and_reject_conflicts() {
        let mut env = Environment::new("A");
        env.variables.push(Variable {
            name: "bad".into(),
            value: Value::Text("x\r\ny".into()),
        });
        let target = Target {
            environment: Some(&env),
            credentials: &Unavailable,
        };
        let mut request = Request::new(Method::Post, "http://localhost".into());
        request.cases[0].body = "{}".into();
        let inherited = Auth {
            scheme: Scheme::Bearer,
            ..Default::default()
        };
        for field in [
            Field::new("X", "{{missing}}"),
            Field::new("X", "{{bad}}"),
            Field::new("bad key", "test"),
            Field::new("Content-Type", "text/plain"),
        ] {
            request.fields.headers = vec![field];
            assert!(target.resolve(&request, &Auth::default()).is_err());
        }
        request.fields.headers = vec![Field::new("AUTHORIZATION", "test")];
        assert_eq!(
            target.resolve(&request, &inherited).err(),
            Some("A manual header conflicts with Auth.")
        );
        assert!(request.safe_to_store().is_err());
    }

    #[test]
    fn auth_uses_only_the_selected_environment_and_encodes_query_keys() {
        struct Keys(Id);
        impl Credentials for Keys {
            fn read(&self, scope: Option<Id>, _: Id) -> Check<String> {
                if scope == Some(self.0) {
                    Ok("p&ss".into())
                } else {
                    Err("unexpected scope")
                }
            }
            fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
                unreachable!()
            }
        }
        let env = Environment::new("A");
        let other = Environment::new("B");
        let credentials = Keys(env.id);
        let target = Target {
            environment: Some(&env),
            credentials: &credentials,
        };
        let mut request = Request::new(Method::Get, "https://example.com".into());
        let mut auth = Auth {
            name: "user".into(),
            scheme: Scheme::Basic,
            credential: Credential::Stored([(env.id, Id::new_v4())].into()),
            ..Default::default()
        };
        let basic = target.resolve(&request, &auth).unwrap();
        assert_eq!(
            basic.headers[0].1.to_str().unwrap(),
            format!("Basic {}", STANDARD.encode("user:p&ss"))
        );
        auth.scheme = Scheme::HeaderKey;
        auth.name = "X-Api-Key".into();
        assert_eq!(
            target.resolve(&request, &auth).unwrap().headers[0].0,
            "x-api-key"
        );
        auth.scheme = Scheme::QueryKey;
        assert_eq!(
            target.resolve(&request, &auth).unwrap().url.query(),
            Some("X-Api-Key=p%26ss")
        );
        let other = Target {
            environment: Some(&other),
            credentials: &credentials,
        };
        assert_eq!(
            other.resolve(&request, &auth).err(),
            Some("Set a credential for this environment in Auth.")
        );
        request.fields.auth.scheme = Scheme::None;
        let no_auth = target.resolve(&request, &auth).unwrap();
        assert!(no_auth.headers.is_empty() && no_auth.url.query().is_none());
    }

    #[test]
    fn encode_forms_and_match_the_multipart_boundary() {
        let target = Target {
            environment: None,
            credentials: &Unavailable,
        };
        let mut request = Request::new(Method::Post, "http://localhost".into());
        request.cases[0].body = "name=a&b\nname=c=d".into();
        request.cases[0].format = Format::Form;
        assert_eq!(
            target.resolve(&request, &Auth::default()).unwrap().body,
            "name=a%26b&name=c%3Dd"
        );
        request.cases[0].format = Format::Multipart;
        let resolved = target.resolve(&request, &Auth::default()).unwrap();
        let boundary = resolved.headers[0]
            .1
            .to_str()
            .unwrap()
            .split_once("boundary=")
            .unwrap()
            .1;
        assert_eq!(resolved.body.matches(boundary).count(), 3);
        assert!(resolved.body.ends_with(&format!("--{boundary}--\r\n")));
    }
}
