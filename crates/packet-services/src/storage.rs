//! Call only on a background worker. A single versioned document keeps tab state
//! and the collection tree in the same SQLite transaction.
use packet_core::Library;
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;

pub struct Store {
    pub history: crate::history::History,
    connection: Connection,
    revision: i64,
}

const READ_ERROR: &str = "Could not read the workspace. Check the file and its permissions.";
const WRITE_ERROR: &str = "Could not save the workspace. Check disk space and permissions.";

impl Store {
    pub fn load() -> Result<(Self, Library), &'static str> {
        let directory = std::env::var_os("PACKET_DATA_DIR")
            .map(Into::into)
            .or_else(|| dirs::data_local_dir().map(|dir| dir.join("packet")))
            .ok_or(READ_ERROR)?;
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&directory).map_err(|_| READ_ERROR)?;
        Self::open(&directory.join("workspace.sqlite3"))
    }

    pub fn open(path: &Path) -> Result<(Self, Library), &'static str> {
        let fresh = !path.try_exists().map_err(|_| READ_ERROR)?;
        let flags = if fresh {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        };
        let db = Connection::open_with_flags(path, flags).map_err(|_| READ_ERROR)?;
        if fresh {
            let empty = serde_json::to_string(&Library::default()).map_err(|_| WRITE_ERROR)?;
            let tx = db.unchecked_transaction().map_err(|_| WRITE_ERROR)?;
            tx.execute_batch("CREATE TABLE workspace (id INTEGER PRIMARY KEY, revision INTEGER NOT NULL, data TEXT NOT NULL); PRAGMA user_version=3;").map_err(|_| WRITE_ERROR)?;
            tx.execute("INSERT INTO workspace VALUES (1,0,?1)", [empty])
                .map_err(|_| WRITE_ERROR)?;
            tx.commit().map_err(|_| WRITE_ERROR)?;
        }
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| READ_ERROR)?;
        if !matches!(version, 1..=3) {
            return Err("Unsupported workspace version. The file was left unchanged.");
        }
        let (revision, data): (i64, String) = db
            .query_row(
                "SELECT revision, data FROM workspace WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| READ_ERROR)?;
        let library: Library = serde_json::from_str(&data).map_err(|_| READ_ERROR)?;
        library.validate()?;
        Ok((
            Self {
                history: crate::history::History::new(path),
                connection: db,
                revision,
            },
            library,
        ))
    }

    pub fn save(&mut self, library: &Library) -> Result<(), &'static str> {
        library.validate()?;
        for request in library.entries.iter().filter_map(|entry| entry.request()) {
            request.safe_to_store()?;
        }
        let data = serde_json::to_string(library).map_err(|_| WRITE_ERROR)?;
        let tx = self.connection.transaction().map_err(|_| WRITE_ERROR)?;
        let rows = tx
            .execute(
                "UPDATE workspace SET data=?1, revision=revision+1 WHERE id=1 AND revision=?2",
                params![data, self.revision],
            )
            .map_err(|_| WRITE_ERROR)?;
        if rows != 1 {
            return Err("Another window changed this workspace. Reopen Packet before saving.");
        }
        tx.pragma_update(None, "user_version", 3)
            .map_err(|_| WRITE_ERROR)?;
        tx.commit().map_err(|_| WRITE_ERROR)?;
        self.revision += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use packet_core::{Entry, Kind, Method, Request};

    #[test]
    fn upgrade_v1_only_when_saving() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        let (db, _) = Store::open(&path).unwrap();
        db.connection.execute_batch(r#"PRAGMA user_version=1; UPDATE workspace SET data='{"entries":[],"tabs":[],"active":null,"recent":[]}';"#).unwrap();
        let (mut db, library) = Store::open(&path).unwrap();
        assert_eq!(library, Library::default());
        let version = |db: &Store| {
            db.connection
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!(version(&db), 1);
        db.save(&library).unwrap();
        assert_eq!(version(&db), 3);
    }

    #[test]
    fn preferences_validate_on_save_and_tls_exceptions_expire() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        let (mut db, mut library) = Store::open(&path).unwrap();
        for timeout in [0, 301] {
            library.preferences.network.timeout = timeout;
            assert!(db.save(&library).is_err());
        }
        library.preferences.network.timeout = 300;
        library.preferences.network.local_tls_exception = Some("https://localhost".into());
        library.preferences.restore_tabs = false;
        db.save(&library).unwrap();
        library.preferences.network.local_tls_exception = None;
        assert_eq!(Store::open(&path).unwrap().1, library);
    }

    #[test]
    fn restore_nested_requests_and_reject_stale_writers() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        let (mut db, mut library) = Store::open(&path).unwrap();
        let (mut other, old) = Store::open(&path).unwrap();
        let collection = Entry::new("Store", None, Kind::Collection);
        let folder = Entry::new("Orders", Some(collection.id), Kind::Folder);
        let mut request = Request::new(Method::Post, "http://localhost".into());
        request.cases[0].body = " {\"x\": 1}\n".into();
        let entry = Entry::new("Preview", Some(folder.id), Kind::Request(request.into()));
        library.tabs.push(entry.id);
        library.active = Some(entry.id);
        library.remember(entry.id);
        library.entries.extend([collection, folder, entry]);
        db.save(&library).unwrap();
        assert!(other.save(&old).is_err());
        assert_eq!(Store::open(&path).unwrap().1, library);
    }

    #[test]
    fn refuse_embedded_url_credentials_without_writing() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        let (mut db, mut library) = Store::open(&path).unwrap();
        for address in [
            "http://name:secret@localhost/",
            "http://localhost/?api_key=secret",
        ] {
            let request = Request::new(Method::Get, address.into());
            library.entries = vec![Entry::new("test", None, Kind::Request(request.into()))];
            assert!(db.save(&library).is_err());
        }
        assert_eq!(Store::open(&path).unwrap().1, Library::default());
    }

    #[test]
    fn never_reset_damaged_or_unknown_files() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("db");
        for bytes in [b"not sqlite".as_slice(), b""] {
            std::fs::write(&path, bytes).unwrap();
            assert!(Store::open(&path).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        Connection::open(&path)
            .unwrap()
            .execute_batch("PRAGMA user_version=99")
            .unwrap();
        let original = std::fs::read(&path).unwrap();
        assert!(Store::open(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
}
