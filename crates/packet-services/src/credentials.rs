use packet_core::{Check, Credentials, Id};

/// Use only from a background task. Unsupported platforms must fail closed:
/// keyring's mock backend is not a durable credential store.
pub struct Vault;
const UNAVAILABLE: &str = "Credential store unavailable or locked. No plaintext fallback is used.";

impl Vault {
    // Best effort: a key may already have been removed outside Packet.
    pub fn discard(&self, scope: Id, key: Id) {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        if let Ok(entry) = entry(Some(scope), key) {
            let _ = entry.delete_credential();
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn entry(scope: Option<Id>, key: Id) -> Check<keyring::Entry> {
    keyring::Entry::new("Packet", &format!("{}:{key}", scope.unwrap_or_default()))
        .map_err(|_| UNAVAILABLE)
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
impl Credentials for Vault {
    fn read(&self, scope: Option<Id>, key: Id) -> Check<String> {
        entry(scope, key)?
            .get_password()
            .map_err(|error| match error {
                keyring::Error::NoEntry => "Missing secret. Set its value for this environment.",
                _ => UNAVAILABLE,
            })
    }

    fn write(&self, scope: Option<Id>, key: Id, value: &str) -> Check<()> {
        if value.is_empty() {
            return Err("Enter a nonempty secret.");
        }
        entry(scope, key)?
            .set_password(value)
            .map_err(|_| UNAVAILABLE)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl Credentials for Vault {
    fn read(&self, _: Option<Id>, _: Id) -> Check<String> {
        Err(UNAVAILABLE)
    }
    fn write(&self, _: Option<Id>, _: Id, _: &str) -> Check<()> {
        Err(UNAVAILABLE)
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes and removes a disposable entry in the desktop credential store"]
    fn native_vault_round_trip() {
        let key = Id::new_v4();
        let scope = Some(Id::new_v4());
        let value = Id::new_v4().to_string();
        Vault.write(scope, key, &value).unwrap();
        let same = Vault.read(scope, key);
        let other = Vault.read(Some(Id::new_v4()), key);
        let unscoped = Vault.read(None, key);
        entry(scope, key).unwrap().delete_credential().unwrap();
        assert!(same.is_ok_and(|text| text == value));
        assert!(other.is_err() && unscoped.is_err());
        assert!(Vault.read(scope, key).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "run in a process with an unavailable session bus"]
    fn unavailable_secret_service_blocks_reads_and_writes() {
        assert_eq!(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").as_deref(),
            Ok("unix:path=/dev/null")
        );
        let key = Id::new_v4();
        let scope = Some(Id::new_v4());
        assert_eq!(Vault.write(scope, key, "test-secret"), Err(UNAVAILABLE));
        assert_eq!(Vault.read(scope, key).err(), Some(UNAVAILABLE));
    }
}
