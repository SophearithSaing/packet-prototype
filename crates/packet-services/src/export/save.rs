use super::*;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

pub fn default_directory() -> PathBuf {
    dirs::document_dir()
        .filter(|d| d.is_dir())
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn suggested_stem(name: &str) -> String {
    if redact::unsafe_label(name) {
        return "collection".into();
    }
    let stem = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    if stem.is_empty() {
        "collection".into()
    } else {
        stem
    }
}

pub fn filename(name: &str, target: Target) -> Check<String> {
    let name = name.trim();
    let lower = name.to_ascii_lowercase();
    let suffix = [
        ".postman_collection.json",
        ".openapi.yaml",
        ".openapi.yml",
        ".openapi.json",
        ".json",
        ".yaml",
        ".yml",
    ]
    .into_iter()
    .find(|s| lower.ends_with(s))
    .unwrap_or("");
    let stem = name[..name.len() - suffix.len()].trim();
    if stem.is_empty()
        || stem.ends_with('.')
        || stem.contains(['/', '\\', '<', '>', ':', '"', '|', '?', '*'])
        || stem.chars().any(char::is_control)
        || stem.len() + target.suffix().len() > 255
    {
        return Err("Enter a valid file name without a directory.");
    }
    Ok(format!("{stem}{}", target.suffix()))
}

const WRITE: &str = "Could not write the file. Check permissions and disk space, then try again.";
const CHANGE: &str = "The destination changed. Choose the file again.";

pub struct Destination {
    pub path: PathBuf,
    existing: Option<(u64, std::time::SystemTime)>,
}

impl Destination {
    pub fn inspect(path: PathBuf, target: Target) -> Check<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Choose a valid file name.")?;
        let expected = if target.suffix().ends_with("json") {
            ".json"
        } else {
            ".yaml"
        };
        let lower = name.to_ascii_lowercase();
        let path = if path.extension().is_none() {
            path.with_file_name(filename(name, target)?)
        } else if lower.ends_with(expected) || (expected == ".yaml" && lower.ends_with(".yml")) {
            filename(name, target)?;
            path
        } else {
            return Err("Choose a file extension matching the export format.");
        };
        let existing = stamp(&path)?;
        Ok(Self { path, existing })
    }

    pub fn needs_confirmation(&self) -> bool {
        self.existing.is_some()
    }

    pub fn save(self, doc: &Document, replace: bool) -> Check<PathBuf> {
        if doc.text.is_empty() || !doc.conflicts.is_empty() {
            return Err("Resolve conflicts before saving.");
        }
        if self.needs_confirmation() && !replace {
            return Err("Confirm replacement first.");
        }
        let dir = self.path.parent().ok_or(WRITE)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| WRITE)?;
        temp.write_all(doc.text.as_bytes()).map_err(|_| WRITE)?;
        temp.as_file().sync_all().map_err(|_| WRITE)?;
        if stamp(&self.path)? != self.existing {
            return Err(CHANGE);
        }
        if self.needs_confirmation() {
            temp.persist(&self.path).map_err(|_| WRITE)?;
        } else {
            temp.persist_noclobber(&self.path).map_err(|_| WRITE)?;
        }
        Ok(self.path)
    }
}

fn stamp(path: &Path) -> Check<Option<(u64, std::time::SystemTime)>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.is_file() && !meta.permissions().readonly() => {
            Ok(Some((meta.len(), meta.modified().map_err(|_| WRITE)?)))
        }
        _ => Err("Choose a writable regular file or a new name."),
    }
}
