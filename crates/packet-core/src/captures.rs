use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptureSource {
    #[default]
    Json,
    Header,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRule {
    pub source: CaptureSource,
    pub field: String,
    pub variable: String,
    pub secret: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureStatus {
    /// Source request and Unix time of the last successful write.
    pub updated: Option<(Id, u64)>,
    pub failed: bool,
}

const PATH: &str = "Use a JSON path like data.access_token or items[0].id.";

impl CaptureRule {
    pub fn validate(&self) -> Check<()> {
        if self.field.is_empty() || self.variable.is_empty() {
            return Err("Choose both a response field and a variable, or clear both.");
        }
        if self.variable.trim() != self.variable || self.variable.contains(['{', '}', '\n', '\r']) {
            return Err("Invalid capture variable name.");
        }
        match self.source {
            CaptureSource::Json => {
                self.path()?;
            }
            CaptureSource::Header => {
                http::HeaderName::from_bytes(self.field.as_bytes())
                    .map_err(|_| "Enter a valid response header name.")?;
            }
        }
        if !self.secret && (sensitive(&self.field) || sensitive(&self.variable)) {
            return Err("Choose a Secret variable for a credential.");
        }
        Ok(())
    }

    pub fn destination<'a>(&self, env: Option<&'a Environment>) -> Check<&'a Variable> {
        self.validate()?;
        let var = env
            .ok_or("Select an environment for the capture.")?
            .variables
            .iter()
            .find(|v| v.name == self.variable)
            .ok_or("Create the capture variable in this environment first.")?;
        if self.secret != matches!(var.value, Value::Secret(_)) {
            return Err("The capture variable type differs in this environment.");
        }
        Ok(var)
    }

    // Keep array indices distinct from object keys such as "0".
    fn path(&self) -> Check<Vec<Segment<'_>>> {
        let mut parts = Vec::new();
        for component in self.field.split('.') {
            let (key, mut rest) =
                component.split_at(component.find('[').unwrap_or(component.len()));
            if key.is_empty() {
                if !parts.is_empty() || rest.is_empty() {
                    return Err(PATH);
                }
            } else {
                if key.contains([']', '*', '$']) || key.chars().any(char::is_whitespace) {
                    return Err(PATH);
                }
                parts.push(Segment::Key(key));
            }
            while !rest.is_empty() {
                let (index, tail) = rest
                    .strip_prefix('[')
                    .and_then(|s| s.split_once(']'))
                    .ok_or(PATH)?;
                if !index.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(PATH);
                }
                parts.push(Segment::Index(index.parse().map_err(|_| PATH)?));
                rest = tail;
            }
        }
        Ok(parts)
    }

    pub fn json_field<'a>(
        &self,
        mut value: &'a mut serde_json::Value,
    ) -> Check<&'a mut serde_json::Value> {
        for part in self.path()? {
            value = match part {
                Segment::Key(key) => value.get_mut(key),
                Segment::Index(index) => value.get_mut(index),
            }
            .ok_or("Capture skipped: JSON path not found.")?;
        }
        Ok(value)
    }
}

enum Segment<'a> {
    Key(&'a str),
    Index(usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_distinguish_keys_indices_and_incomplete_rules() {
        let mut rule = CaptureRule {
            source: CaptureSource::Json,
            field: "items[0].id".into(),
            variable: "id".into(),
            secret: false,
        };
        let mut data = serde_json::json!({"items":[{"id":0}]});
        assert_eq!(rule.json_field(&mut data).unwrap(), &0);
        for field in ["items.0.id", "items[1].id"] {
            rule.field = field.into();
            assert!(rule.json_field(&mut data).is_err());
        }
        for field in [
            "",
            "items.",
            ".id",
            "items[]",
            "items[-1]",
            "items[0]id",
            "items..id",
            "data.access_token",
        ] {
            rule.field = field.into();
            assert!(rule.validate().is_err());
        }
        rule.field = "[0][0]".into();
        assert_eq!(
            rule.json_field(&mut serde_json::json!([[false]])).unwrap(),
            &false
        );
        rule.variable.clear();
        assert!(rule.validate().is_err());
    }
}
