//! Keyring store — the ONLY place that decides which credential store
//! backs the keyring on each platform, and with what key the credential
//! is addressed.
//!
//! # Why this module exists
//!
//! The `keyring` 3 crate (the facade the project used) leaves the graph:
//! every version declares the secret-service backends as **optional**
//! dependencies, and `Cargo.lock` records the optional ones too — so the
//! unmaintained `zbus 4` chain only leaves the lock when the `keyring`
//! PACKAGE leaves the graph, not by changing features. In its place come
//! `keyring-core` (the platform-independent model: traits + errors) and
//! each platform's concrete store, which is **the same backend as today**:
//! keyutils on Linux, the keychain on macOS, Credential Manager on Windows.
//!
//! # The requirement: the key does NOT change (D20)
//!
//! A security-dependency refactor must not orphan the user's credentials.
//! There is a single verifiable acceptance criterion: **the key a
//! credential `(service, account)` is addressed with must be
//! byte-identical to `keyring` 3's**.
//!
//! - Linux: `keyring` 3 built the keyutils key *description* as
//!   `keyring-rs:{user}@{service}` (`keyring-3.6.3/src/keyutils.rs`,
//!   `new_with_target`, no explicit target). The new store builds it as
//!   `{prefix}{user}{divider}{service}{suffix}` and its default is
//!   `prefix = "keyring:"`, `divider = "@"`, `suffix = ""` ⇒ the key
//!   WOULD CHANGE (`keyring:{user}@{service}`) and already-stored
//!   credentials would become unfindable. That is why the store is
//!   CONFIGURED here with the legacy prefix (`keyring-rs:`).
//! - macOS: the `service` attribute is the service and the `account`
//!   attribute is the account — identical by construction to `keyring` 3.
//! - Windows: the `target_name` is `{account}.{service}` — identical by
//!   construction to `keyring` 3.
//!
//! Chosen mechanism: **(a) configure the store**. No migration, no new
//! state, no double read, and no touching the "no fallback" contract of
//! credential resolution.
//!
//! # Why not a migration
//!
//! A migration writes a new credential and deletes the old one: it leaves
//! new state, leaves residue if it fails midway, and does not fix whoever
//! already had it stored if the delete fails. A key that does not change
//! has none of those problems.

use keyring_core::{Entry, Error};

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use keyring_core::api::CredentialStoreApi;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Linux: the key must be byte-identical to `keyring` 3's.
// ---------------------------------------------------------------------------

/// Prefix of the key that addresses the credential on Linux.
///
/// `keyring` 3 (keyutils) used `keyring-rs:{user}@{service}`. The new
/// store uses `keyring:{user}@{service}` by default: a different prefix,
/// and therefore a DIFFERENT credential for the same
/// (service, account) pair.
#[cfg(target_os = "linux")]
const LEGACY_PREFIX: &str = "keyring-rs:";

/// Divider between user and service (`keyring` 3's).
#[cfg(target_os = "linux")]
const LEGACY_DIVIDER: &str = "@";

/// Key suffix (empty in `keyring` 3).
#[cfg(target_os = "linux")]
const LEGACY_SUFFIX: &str = "";

/// Store name in logs (English: tracing fields are in English, like the
/// user-facing messages).
#[cfg(target_os = "linux")]
const STORE_NAME: &str = "linux-keyutils";
#[cfg(target_os = "macos")]
const STORE_NAME: &str = "apple-keychain";
#[cfg(target_os = "windows")]
const STORE_NAME: &str = "windows-credential-manager";

/// Key configuration of the Linux store.
///
/// It is the SAME one [`store`] uses in production: the contract test
/// (D20) reads this function, not a repeated constant, so the
/// configuration and the key it produces cannot diverge.
#[cfg(target_os = "linux")]
fn store_config() -> std::collections::HashMap<&'static str, &'static str> {
    std::collections::HashMap::from([
        ("prefix", LEGACY_PREFIX),
        ("divider", LEGACY_DIVIDER),
        ("suffix", LEGACY_SUFFIX),
    ])
}

/// This platform's credential store.
///
/// Linux: kernel keyutils, configured to produce the byte-identical
/// legacy key (D20).
#[cfg(target_os = "linux")]
fn store() -> Result<Arc<linux_keyutils_keyring_store::Store>, Error> {
    linux_keyutils_keyring_store::Store::new_with_configuration(&store_config())
}

/// This platform's credential store.
///
/// macOS: the "legacy" keychain (User/login), the one `keyring` 3 used
/// with `apple-native`. The key does NOT change: the `service` attribute
/// is the service and `account` is the account.
#[cfg(target_os = "macos")]
fn store() -> Result<Arc<apple_native_keyring_store::keychain::Store>, Error> {
    apple_native_keyring_store::keychain::Store::new()
}

/// This platform's credential store.
///
/// Windows: Credential Manager, the one `keyring` 3 used with
/// `windows-native`. The key does NOT change: the `target_name` is
/// `{account}.{service}`.
#[cfg(target_os = "windows")]
fn store() -> Result<Arc<windows_native_keyring_store::Store>, Error> {
    windows_native_keyring_store::Store::new()
}

/// The entry that addresses the `(service, account)` credential in this
/// platform's credential store.
///
/// This is the function the rest of the code uses: it returns the
/// ALREADY-built `Entry`, with the key this platform addresses. There is
/// no global state, no flags, no default-store registry: the store is
/// chosen here and nowhere else.
///
/// # Errors
///
/// Returns the crate error (`keyring_core::Error`) if the store is not
/// available or does not accept the (service, account) pair.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) fn entry(service: &str, account: &str) -> Result<Entry, Error> {
    let store = store()?;
    let entry = store.build(service, account, None)?;
    tracing::debug!(
        store = STORE_NAME,
        service = %service,
        "keyring entry built"
    );
    Ok(entry)
}

/// The entry that addresses the `(service, account)` credential.
///
/// On a platform without a native store (Android, iOS, BSD…) there is no
/// credential store to address: it is reported as unsupported, which the
/// resolver translates to "keyring not available on this system".
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub(crate) fn entry(_service: &str, _account: &str) -> Result<Entry, Error> {
    Err(Error::NotSupportedByStore(
        "no credential store for this platform".to_string(),
    ))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// D20 — a credential's key does NOT change.
    ///
    /// `keyring` 3 (keyutils) addressed the credential with
    /// `keyring-rs:{user}@{service}`. The new store, by default, uses
    /// `keyring:{user}@{service}`: same order, DIFFERENT prefix. Without
    /// this module's configuration, the credential the user already has
    /// stored would be orphaned — and under the "no fallback" contract
    /// there would be no way out.
    ///
    /// Linux only: on macOS the key is the `service`/`account` attribute
    /// pair and on Windows the `target_name = {account}.{service}`,
    /// identical by construction.
    ///
    /// The configuration and the REAL key are checked separately: building
    /// the entry requires the kernel keyring (`keyctl`, syscall 250),
    /// which Miri does not execute. That half lives in
    /// `the_real_keyring_key_is_byte_identical_to_the_legacy_key` with its
    /// own gate; this half keeps running under the interpreter.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_production_store_addresses_the_legacy_key() {
        // RED: the DEFAULT store does NOT address the legacy key: without
        // this module's configuration it would address a different credential
        // and the user's would be orphaned ("no fallback" contract).
        let default_store =
            linux_keyutils_keyring_store::Store::new().expect("default store must build");
        assert_ne!(
            default_store.delimiters[0], LEGACY_PREFIX,
            "the default store uses the \"keyring:\" prefix and therefore \
             addresses a DIFFERENT credential: without this module's \
             configuration the user's key would be orphaned"
        );

        // GREEN: the production store is configured with the legacy key.
        let store = super::store().expect("production store must build");
        assert_eq!(
            store.delimiters,
            [
                LEGACY_PREFIX.to_string(),
                LEGACY_DIVIDER.to_string(),
                LEGACY_SUFFIX.to_string()
            ],
            "the production store must use the legacy configuration"
        );
        assert!(
            !store.service_no_divider,
            "`keyring` 3 did not reject a service containing the divider: \
             rejecting it now would lock out existing credentials"
        );
    }

    /// The key the REAL store produces is byte-for-byte the legacy one.
    ///
    /// Requires the kernel keyring: Miri aborts with "unsupported syscall
    /// number 250" on `keyctl`. If the environment lacks it, the check is
    /// skipped with a notice (so the skip does not pass as green) and the
    /// contract is held up by the configuration in
    /// `the_production_store_addresses_the_legacy_key`.
    ///
    /// Closed by the 2026-11-09 scheduled run: `Miri (domain)` aborted
    /// on this `build` after 443 green tests.
    #[cfg(target_os = "linux")]
    #[test]
    #[cfg_attr(miri, ignore = "keyctl syscall 250 unsupported by Miri")]
    fn the_real_keyring_key_is_byte_identical_to_the_legacy_key() {
        const SERVICE: &str = "webfang-legacy-key-service";
        const ACCOUNT: &str = "webfang-legacy-key-account";
        let legacy_key = format!("keyring-rs:{ACCOUNT}@{SERVICE}");

        // And the key the REAL store produces is byte-for-byte the legacy
        // one. This requires the kernel keyring; if the environment lacks
        // it, the check is skipped with a notice (so the skip does not
        // pass as green) and the contract is held up by the configuration,
        // which `the_production_store_addresses_the_legacy_key` checks.
        let store = super::store().expect("production store must be built");
        match store.build(SERVICE, ACCOUNT, None) {
            Ok(entry) => {
                let description = entry
                    .as_any()
                    .downcast_ref::<linux_keyutils_keyring_store::Cred>()
                    .expect("the keyutils store entry")
                    .description
                    .clone();
                assert_eq!(
                    description, legacy_key,
                    "the credential key must be byte-identical to the legacy one"
                );
            },
            Err(keyring_core::Error::NoStorageAccess(_)) => {
                eprintln!(
                    "NOTICE: no kernel keyring in this environment; the real-key \
                     check is skipped and the contract is held up by the \
                     store configuration"
                );
            },
            Err(err) => panic!("unexpected error building the entry: {err}"),
        }
    }

    /// The configuration the store uses is the legacy one, not a repeated
    /// constant: the previous test and production read the same function.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_store_configuration_is_the_legacy_one() {
        let config = super::store_config();
        assert_eq!(config.get("prefix"), Some(&LEGACY_PREFIX));
        assert_eq!(config.get("divider"), Some(&LEGACY_DIVIDER));
        assert_eq!(config.get("suffix"), Some(&LEGACY_SUFFIX));
    }
}
