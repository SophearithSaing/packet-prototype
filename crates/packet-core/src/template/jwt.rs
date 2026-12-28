use super::*;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::Value as Json;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JwtAlgorithm {
    #[default]
    HS256,
    HS384,
    HS512,
}

impl JwtAlgorithm {
    pub const ALL: [Self; 3] = [Self::HS256, Self::HS384, Self::HS512];

    fn algorithm(self) -> Algorithm {
        match self {
            Self::HS256 => Algorithm::HS256,
            Self::HS384 => Algorithm::HS384,
            Self::HS512 => Algorithm::HS512,
        }
    }

    pub fn validate_key(self, secret: &str, base64: bool) -> Check<()> {
        self.key_bytes(secret, base64).map(drop)
    }

    fn key_bytes(self, secret: &str, base64: bool) -> Check<Vec<u8>> {
        let key = if base64 {
            use base64::engine::general_purpose::STANDARD_NO_PAD;
            let text = secret.trim();
            STANDARD
                .decode(text)
                .or_else(|_| STANDARD_NO_PAD.decode(text))
                .map_err(|_| "The signing secret must be valid Base64.")?
        } else {
            secret.as_bytes().to_vec()
        };
        match self {
            Self::HS256 if key.len() < 32 => {
                return Err("HS256 needs at least 32 bytes of random key material.");
            }
            Self::HS384 if key.len() < 48 => {
                return Err("HS384 needs at least 48 bytes of random key material.");
            }
            Self::HS512 if key.len() < 64 => {
                return Err("HS512 needs at least 64 bytes of random key material.");
            }
            _ => {}
        }
        // Reject obvious repetitions. A length or diversity check cannot prove randomness.
        let distinct = match std::str::from_utf8(&key) {
            Ok(text) => text
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<HashSet<_>>()
                .len(),
            Err(_) => key.iter().collect::<HashSet<_>>().len(),
        };
        if distinct < 12 || (1..=16).any(|n| key[n..] == key[..key.len() - n]) {
            return Err("Choose a randomly generated signing secret without repeated patterns.");
        }
        Ok(key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jwt {
    pub algorithm: JwtAlgorithm,
    #[serde(default)]
    pub secret_base64: bool,
    pub claims: String,
    pub minutes: Option<u16>,
}

impl Default for Jwt {
    fn default() -> Self {
        Self {
            algorithm: JwtAlgorithm::HS256,
            secret_base64: false,
            claims: "{}".into(),
            minutes: Some(15),
        }
    }
}

const OBJECT: &str = "JWT claims must be a JSON object with unique claim names.";
const EXP: &str = "The JWT exp claim must be a number in UTC epoch seconds.";
const TEMPLATE: &str = "Invalid JWT claims. Check the JSON and variable references.";
const LIMIT: usize = 64 * 1024;

// serde_json otherwise accepts duplicate top-level keys, silently replacing claims.
struct Claims(Json);

impl<'de> Deserialize<'de> for Claims {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = Claims;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str(OBJECT)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Claims, A::Error> {
                let mut claims = serde_json::Map::new();
                while let Some((k, v)) = map.next_entry::<String, Json>()? {
                    if claims.insert(k, v).is_some() {
                        return Err(serde::de::Error::custom(OBJECT));
                    }
                }
                Ok(Claims(Json::Object(claims)))
            }
        }
        d.deserialize_map(Object)
    }
}

// Quote bare placeholders temporarily. A per-parse marker distinguishes them from
// quoted placeholders, including when the same variable appears in both forms.
struct Template {
    value: Json,
    bare: std::collections::HashMap<String, String>,
}

impl Template {
    fn restore_placeholders(&self, mut text: String) -> String {
        for (marker, key) in &self.bare {
            text = text.replace(&format!("\"{marker}\""), &format!("{{{{{key}}}}}"));
        }
        text
    }
}

impl Jwt {
    fn parse(&self) -> Result<Template, String> {
        if self.claims.len() > LIMIT {
            return Err("Keep JWT claims within 64 KiB.".into());
        }
        let mut text = String::new();
        let mut bare = std::collections::HashMap::new();
        let mut quoted = false;
        let mut escaped = false;
        let mut offsets = Vec::new();
        let tail = walk_template(&self.claims, |prefix, key| {
            for c in prefix.chars() {
                if escaped {
                    escaped = false;
                } else if quoted && c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    quoted = !quoted;
                }
            }
            text.push_str(prefix);
            if key.is_empty() || key.contains(['{', '}', '\n', '\r', '"', '\\']) || escaped {
                return Err(TEMPLATE);
            }
            if quoted {
                text.push_str(&format!("{{{{{key}}}}}"));
            } else {
                if bare.len() >= 256 {
                    return Err("Use at most 256 bare variables in JWT claims.");
                }
                let marker = Id::new_v4().to_string();
                text.push_str(&format!("\"{marker}\""));
                offsets.push((
                    text.len(),
                    key.len() as isize + 4 - (marker.len() as isize + 2),
                ));
                bare.insert(marker, key.to_owned());
            }
            Ok(())
        })?;
        text.push_str(tail);
        let Claims(value) = serde_json::from_str(&text).map_err(|e| {
            let reason = if e.is_data() {
                OBJECT
            } else {
                "Invalid JWT JSON."
            };
            let start: usize = text
                .split_inclusive('\n')
                .take(e.line().saturating_sub(1))
                .map(str::len)
                .sum();
            let adjustment = offsets
                .iter()
                .filter(|(end, _)| *end > start && *end <= start + e.column())
                .map(|(_, delta)| *delta)
                .sum();
            let column = e.column().saturating_add_signed(adjustment);
            format!("{reason} Ln {}, Col {}", e.line(), column.max(1))
        })?;
        fn check_keys(value: &Json, bare: &std::collections::HashMap<String, String>) -> bool {
            match value {
                Json::Object(map) => map.iter().all(|(k, v)| {
                    !bare.contains_key(k) && !k.contains("{{") && check_keys(v, bare)
                }),
                Json::Array(items) => items.iter().all(|v| check_keys(v, bare)),
                _ => true,
            }
        }
        if !check_keys(&value, &bare) {
            return Err("Use JWT variables in values only.".into());
        }
        Ok(Template { value, bare })
    }

    pub fn formatted(&self) -> Result<String, String> {
        let template = self.parse()?;
        let text = serde_json::to_string_pretty(&template.value).map_err(|_| TEMPLATE)?;
        Ok(template.restore_placeholders(text))
    }

    /// Store only the parsed claims, so discarded duplicate fields cannot hide
    /// literals in the source text. The review copy quotes bare placeholders.
    pub fn normalize_claims_for_import(&mut self) -> Result<Json, String> {
        fn restore(value: &mut Json, bare: &std::collections::HashMap<String, String>) {
            match value {
                Json::String(text) => {
                    if let Some(key) = bare.get(text) {
                        *text = format!("{{{{{key}}}}}");
                    }
                }
                Json::Array(items) => items.iter_mut().for_each(|v| restore(v, bare)),
                Json::Object(fields) => fields.values_mut().for_each(|v| restore(v, bare)),
                _ => {}
            }
        }
        let mut template = self.parse()?;
        self.claims = template.restore_placeholders(template.value.to_string());
        if self.claims.len() > LIMIT {
            return Err("Keep JWT claims within 64 KiB.".into());
        }
        restore(&mut template.value, &template.bare);
        Ok(template.value)
    }

    pub fn manual_expiration(&self) -> Result<bool, String> {
        let template = self.parse()?;
        Ok(template.value.get("exp").is_some())
    }
}

impl Target<'_> {
    fn claim_variable(&self, key: &str) -> Check<&str> {
        match self.variable(key)? {
            Value::Text(value) if !value.is_empty() => Ok(value),
            Value::Text(_) => Err("A JWT claim variable is empty."),
            Value::Secret(_) => Err("JWT claims are readable. Use only Text variables."),
        }
    }

    fn jwt_claims(&self, auth: &Auth) -> Check<Json> {
        fn expand(
            target: &Target<'_>,
            value: &mut Json,
            bare: &std::collections::HashMap<String, String>,
            budget: &mut usize,
        ) -> Check<()> {
            let mut read = |name: &str| {
                let text = target.claim_variable(name)?;
                *budget = budget
                    .checked_sub(text.len())
                    .ok_or("Resolved JWT claims exceed 64 KiB.")?;
                Ok::<_, &'static str>(text)
            };
            match value {
                Json::Object(map) => {
                    for child in map.values_mut() {
                        expand(target, child, bare, budget)?;
                    }
                }
                Json::Array(items) => {
                    for child in items {
                        expand(target, child, bare, budget)?;
                    }
                }
                Json::String(text) => {
                    if let Some(key) = bare.get(text) {
                        *value=serde_json::from_str(read(key)?).map_err(|_| {
                            "A bare JWT variable must contain one JSON value. Quote it for text."
                        })?;
                    } else {
                        let mut output = String::new();
                        let tail = walk_template(text, |part, key| {
                            output.push_str(part);
                            output.push_str(read(key)?);
                            Ok(())
                        })?;
                        output.push_str(tail);
                        *text = output;
                    }
                }
                _ => {}
            }
            Ok(())
        }
        let jwt = auth.jwt.as_ref().ok_or(TEMPLATE)?;
        let mut template = jwt.parse().map_err(|_| TEMPLATE)?;
        let mut budget = LIMIT;
        expand(self, &mut template.value, &template.bare, &mut budget)?;
        if template.value.get("exp").is_some_and(|v| !v.is_number()) {
            return Err(EXP);
        }
        Ok(template.value)
    }

    /// Validate the payload independently of the key, without opening the vault.
    pub fn check_jwt_claims(&self, auth: &Auth) -> Check<()> {
        self.jwt_claims(auth).map(|_| ())
    }

    pub fn jwt_signer(&self, auth: &Auth) -> Check<JwtSigner> {
        if auth.scheme != Scheme::Jwt {
            return Err("Choose JWT Bearer authentication.");
        }
        let jwt = auth.jwt.as_ref().ok_or(TEMPLATE)?;
        let claims = self.jwt_claims(auth)?;
        let secret = self.credential(auth)?;
        let key = jwt.algorithm.key_bytes(&secret, jwt.secret_base64)?;
        fn contains_key(json: &Json, key: &str) -> bool {
            match json {
                Json::String(s) => s.contains(key),
                Json::Array(items) => items.iter().any(|v| contains_key(v, key)),
                Json::Object(map) => map
                    .iter()
                    .any(|(k, v)| k.contains(key) || contains_key(v, key)),
                _ => false,
            }
        }
        if contains_key(&claims, &secret)
            || (jwt.secret_base64
                && std::str::from_utf8(&key).is_ok_and(|k| contains_key(&claims, k)))
        {
            return Err("Remove the signing secret from JWT claims.");
        }
        if claims.to_string().len() > LIMIT {
            return Err("Resolved JWT claims exceed 64 KiB.");
        }
        Ok(JwtSigner {
            claims,
            key: EncodingKey::from_secret(&key).map_err(|_| "Invalid JWT signing key.")?,
            algorithm: jwt.algorithm,
            minutes: jwt.minutes,
        })
    }
}

/// In-memory, single-use signing state. Never serialized or formatted for diagnostics.
pub struct JwtSigner {
    claims: Json,
    key: EncodingKey,
    algorithm: JwtAlgorithm,
    minutes: Option<u16>,
}

impl JwtSigner {
    fn sign_at(mut self, now: u64) -> Check<String> {
        if self.claims.get("exp").is_none()
            && let Some(minutes) = self.minutes
        {
            self.claims["exp"] = now.checked_add(u64::from(minutes) * 60).ok_or(EXP)?.into();
        }
        jsonwebtoken::encode(
            &Header::new(self.algorithm.algorithm()),
            &self.claims,
            &self.key,
        )
        .map_err(|_| "Could not sign JWT.")
    }

    pub fn sign(self) -> Check<String> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Check your system clock.")?
            .as_secs();
        self.sign_at(now)
    }

    pub fn header(self) -> Check<(HeaderName, HeaderValue)> {
        Ok((
            http::header::AUTHORIZATION,
            header_value(&format!("Bearer {}", self.sign()?))?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{DecodingKey, Validation, decode};

    const KEY: &str = "test-fixture-Ab0%4GQdp1nx9nVsK27Z5a6z.d9cJEskv38hLW=6amIvaEQv8t34";
    struct Keys;
    impl Credentials for Keys {
        fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
            Ok(KEY.into())
        }
        fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
            unreachable!()
        }
    }
    fn fixture() -> (Environment, Auth) {
        let mut env = Environment::new("Test");
        env.variables = vec![
            Variable {
                name: "signing".into(),
                value: Value::Secret(Id::new_v4()),
            },
            Variable {
                name: "id".into(),
                value: Value::Text("a\"b\\c\n".into()),
            },
            Variable {
                name: "value".into(),
                value: Value::Text("123".into()),
            },
        ];
        let auth = Auth {
            scheme: Scheme::Jwt,
            credential: Credential::Variable("signing".into()),
            jwt: Some(Jwt::default()),
            ..Default::default()
        };
        (env, auth)
    }
    #[test]
    fn verify_signatures_and_automatic_expiration_against_a_fixed_clock() {
        let (env, mut auth) = fixture();
        let target = Target {
            environment: Some(&env),
            credentials: &Keys,
        };
        for algorithm in JwtAlgorithm::ALL {
            let jwt = auth.jwt.as_mut().unwrap();
            jwt.algorithm = algorithm;
            jwt.claims = r#"{"sub":"user:{{id}}","nested":[{{value}},"{{value}}"]}"#.into();
            jwt.claims = jwt.formatted().unwrap();
            assert!(jwt.claims.contains('\n'));
            let signed = target
                .jwt_signer(&auth)
                .unwrap()
                .sign_at(1_800_000_000)
                .unwrap();
            let mut validation = Validation::new(algorithm.algorithm());
            validation.validate_exp = false; // compared to the test clock below
            let decoded = decode::<Json>(
                &signed,
                &DecodingKey::from_secret(KEY.as_bytes()).unwrap(),
                &validation,
            )
            .unwrap();
            assert_eq!(decoded.header.alg, algorithm.algorithm());
            assert_eq!(
                decoded.claims,
                serde_json::json!({"sub":"user:a\"b\\c\n","nested":[123,"123"],"exp":1_800_000_900})
            );
        }
    }

    #[test]
    fn explicit_expiration_wins_and_claim_errors_block_signing() {
        let (env, mut auth) = fixture();
        let target = Target {
            environment: Some(&env),
            credentials: &Keys,
        };
        for bad in [
            "[]",
            "{",
            r#"{"exp":"123"}"#,
            r#"{"exp":null}"#,
            r#"{"exp":123,"exp":456}"#,
            r#"{"sub":"{{signing}}"}"#,
            r#"{"sub":{{id}}}"#,
            r#"{"a":"{{missing}}"}"#,
            &format!(r#"{{"sub":"{KEY}"}}"#),
        ] {
            auth.jwt.as_mut().unwrap().claims = bad.into();
            assert!(target.jwt_signer(&auth).is_err());
        }
        for (claims, minutes, exp) in [
            (r#"{"exp":{{value}}}"#, Some(15), Some(123)),
            ("{}", None, None),
            ("{}", Some(5), Some(1300)),
        ] {
            let jwt = auth.jwt.as_mut().unwrap();
            jwt.claims = claims.into();
            jwt.minutes = minutes;
            assert_eq!(jwt.manual_expiration().unwrap(), claims.contains("exp"));
            let token = target.jwt_signer(&auth).unwrap().sign_at(1000).unwrap();
            let mut validation = Validation::new(Algorithm::HS256);
            validation.validate_exp = false;
            validation.required_spec_claims.clear();
            let data = decode::<Json>(
                &token,
                &DecodingKey::from_secret(KEY.as_bytes()).unwrap(),
                &validation,
            )
            .unwrap();
            assert_eq!(data.claims["exp"].as_u64(), exp);
        }
    }

    #[test]
    fn base64_signing_uses_the_decoded_bytes_and_checks_their_length() {
        struct Encoded;
        impl Credentials for Encoded {
            fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
                Ok(STANDARD.encode(KEY))
            }
            fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
                unreachable!()
            }
        }
        let (env, mut auth) = fixture();
        let sign = |auth: &Auth, credentials: &dyn Credentials| {
            Target {
                environment: Some(&env),
                credentials,
            }
            .jwt_signer(auth)?
            .sign_at(1000)
        };
        let expected = sign(&auth, &Keys).unwrap();
        auth.jwt.as_mut().unwrap().secret_base64 = true;
        assert_eq!(sign(&auth, &Encoded).unwrap(), expected);
        assert!(sign(&auth, &Keys).is_err());
        assert!(
            JwtAlgorithm::HS256
                .validate_key(&STANDARD.encode(&KEY[..31]), true)
                .is_err()
        );
        auth.jwt.as_mut().unwrap().claims = format!(r#"{{"sub":"{KEY}"}}"#);
        assert!(sign(&auth, &Encoded).is_err());
    }

    #[test]
    fn key_lengths_and_header_conflicts_are_checked() {
        for (alg, n) in JwtAlgorithm::ALL.into_iter().zip([32, 48, 64]) {
            assert!(alg.validate_key(&KEY[..n - 1], false).is_err());
            assert!(alg.validate_key(&KEY[..n], false).is_ok());
            assert!(alg.validate_key(&"x".repeat(n), false).is_err());
        }
        let (env, auth) = fixture();
        let target = Target {
            environment: Some(&env),
            credentials: &Keys,
        };
        let mut req = Request::new(Method::Get, "https://example.org".into());
        let headers = target.resolve(&req, &auth).unwrap().headers;
        assert_eq!(headers.len(), 1);
        assert_eq!(headers[0].0, "authorization");
        assert!(headers[0].1.is_sensitive());
        assert!(!format!("{headers:?}").contains("eyJ"));
        req.fields
            .headers
            .push(Field::new("aUTHORIZATION", "{{signing}}"));
        assert!(target.resolve(&req, &auth).is_err());
    }
}
