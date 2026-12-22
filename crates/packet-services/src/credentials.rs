use packet_core::{Check, Credentials, Id};

/// Use only from a background task. Unsupported platforms must fail closed:
/// keyring's mock backend is not a durable credential store.
pub struct Vault;
const UNAVAILABLE: &str = "Credential store unavailable or locked. No plaintext fallback is used.";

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
