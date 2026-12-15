//! LocalSecretStore — setup helper, NOT a runtime resolver.
//!
//! Specification: `docs/architecture/ai-providers-design.md` §7. During
//! normal execution, `AuthSource::resolve()` obtains the credentials. This
//! module is only used by the initial-configuration wizard to report which
//! credential sources are available on the user's system.

use std::path::PathBuf;

use serde::Serialize;

use super::auth_source::AuthSource;

/// Informational diagnostic of available credential sources.
#[derive(Debug, Clone, Serialize)]
pub struct DetectedStore {
    /// System secret store available (Linux: kernel keyutils;
    /// macOS: keychain; Windows: Credential Manager).
    pub keyring_available: bool,
    /// Path of a detected encrypted credential store, if any.
    pub encrypted_file_path: Option<PathBuf>,
    /// Candidate environment variables detected (`WEBFANG_` prefix).
    pub env_vars_detected: Vec<String>,
    /// Recommended source for storing the next credential.
    ///
    /// Standing rule on Linux (evidence: official `linux-keyutils-keyring-store`
    /// docs): the kernel keyring is
    /// "completely in-memory and will not persist across reboots", the
    /// persistent keyring expires within days
    /// (`/proc/sys/kernel/keys/persistent_keyring_expiry`) and "a reboot
    /// clears all keyrings". That is why `recommendation` on Linux is
    /// `EncryptedFile` (age, persistent), with `Keyring` as an explicit
    /// override only if the user already knowingly uses the keyring.
    ///
    /// macOS/Windows: their backends (keychain / Credential Manager) ARE
    /// persistent; `Keyring` is the recommendation when available.
    pub recommendation: AuthSource,
}

/// Prefix of the environment variables `detect` reports as candidates.
const ENV_VAR_PREFIX: &str = "WEBFANG_";

impl DetectedStore {
    /// Probes the system and returns a setup diagnostic.
    ///
    /// It does not resolve credentials and its result must not be used as a
    /// runtime resolver (doc §7 acceptance criterion).
    pub fn detect() -> Self {
        let keyring_available = detect_keyring();
        let encrypted_file_path = detect_default_encrypted_file();
        let env_vars_detected: Vec<String> = std::env::vars()
            .filter(|(name, _)| name.starts_with(ENV_VAR_PREFIX))
            .map(|(name, _)| name)
            .collect();
        let recommendation = recommendation_for(keyring_available, &encrypted_file_path);
        Self {
            keyring_available,
            encrypted_file_path,
            env_vars_detected,
            recommendation,
        }
    }
}

/// Per-platform recommendation. Extracted from `detect` so it can be tested
/// by injecting the observed facts, without depending on the real environment.
fn recommendation_for(keyring_available: bool, detected: &Option<PathBuf>) -> AuthSource {
    #[cfg(target_os = "linux")]
    let recommendation = {
        // The kernel keyring does not persist: NEVER recommended on Linux.
        let _ = keyring_available;
        AuthSource::EncryptedFile {
            path: detected.clone().unwrap_or_else(default_encrypted_file_path),
        }
    };
    #[cfg(not(target_os = "linux"))]
    let recommendation = if keyring_available {
        // The canonical service constant arrives with the provider
        // wire-up; for now the wizard proposes this explicit pair.
        AuthSource::Keyring {
            service: "webfang".to_string(),
            account: "default".to_string(),
        }
    } else {
        AuthSource::EncryptedFile {
            path: detected.clone().unwrap_or_else(default_encrypted_file_path),
        }
    };
    recommendation
}

/// Default path of the encrypted store (`<config>/webfang/credentials.age`).
///
/// XP-F-05 (#1608): the base comes from the single platform-paths helper
/// (`dirs::config_dir`); on Linux it still honors `XDG_CONFIG_HOME`.
fn default_encrypted_file_path() -> PathBuf {
    // S17: tenant-scoped when an identifier is set, so two identifiers never
    // share one secret file.
    crate::domain::paths::default_credentials_path()
}

/// Checks the keyring backend compiled for the current platform.
fn detect_keyring() -> bool {
    #[cfg(miri)]
    {
        // Miri cannot execute the kernel `keyctl` syscall
        // (linux-keyutils: "unsupported syscall number 250", #1514). The
        // wizard diagnostic is informational: under Miri the backend is
        // reported as unavailable and the tests already tolerate any
        // `keyring_available` value.
        false
    }
    #[cfg(not(miri))]
    {
        let Ok(entry) = crate::domain::keyring_store::entry("webfang-setup-probe", "detect") else {
            return false;
        };
        probe_reports_operational_backend(&entry.get_password())
    }
}

/// Keyring probe verdict (XP-K-02, #1608). Pure: tested without
/// depending on the environment.
///
/// The backend counts as available ONLY if `get_password` answers fine
/// (`Ok`) or reports `NoEntry` — the documented shape of "operational
/// backend, missing entry". Any other error (`PlatformFailure`,
/// `NoStorageAccess`, `Ambiguous`, `BadEncoding`, ...) is evidence that
/// the backend is NOT reliably usable, and the wizard must not
/// recommend it. The previous version treated "any non-platform error"
/// as available, which waved through a broken backend.
fn probe_reports_operational_backend(result: &Result<String, keyring_core::Error>) -> bool {
    matches!(result, Ok(_) | Err(keyring_core::Error::NoEntry))
}

fn detect_default_encrypted_file() -> Option<PathBuf> {
    let candidate = default_encrypted_file_path();
    candidate.exists().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_returns_a_diagnostic_without_panicking() {
        let store = DetectedStore::detect();
        // Only observable structure is checked: the keyring_available value
        // depends on the environment (headless CI may have no backend).
        let _ = store.keyring_available;
        let _ = store.encrypted_file_path;
        // It must never contain the variables' values, only their names.
        for name in &store.env_vars_detected {
            assert!(name.starts_with(ENV_VAR_PREFIX));
            assert!(!name.contains('='), "names only, never values");
        }
    }

    #[test]
    fn detected_store_never_leaks_env_values() {
        let var = "WEBFANG_TEST_DETECT_LEAK_CHECK";
        let guard = webfang_test_utils::EnvGuard::with(&[(var, "sk-secret-value-must-not-appear")]);
        let json = serde_json::to_string(&DetectedStore::detect()).unwrap();
        assert!(!json.contains("sk-secret-value-must-not-appear"));
        drop(guard);
    }

    // ---- XP-K-02 (#1608) — the probe verdict is conservative ------------

    #[test]
    fn probe_ok_or_noentry_means_backend_available() {
        assert!(probe_reports_operational_backend(&Ok("secret".into())));
        assert!(probe_reports_operational_backend(&Err(
            keyring_core::Error::NoEntry
        )));
    }

    /// XP-K-02 core: EVERY other error — including non-platform ones the old
    /// logic treated as "available" — means the backend must not be
    /// recommended.
    #[test]
    fn probe_any_other_error_means_backend_unavailable() {
        let platform: Box<dyn std::error::Error + Send + Sync> =
            std::io::Error::other("locked keyring").into();
        assert!(!probe_reports_operational_backend(&Err(
            keyring_core::Error::PlatformFailure(platform)
        )));
        let access: Box<dyn std::error::Error + Send + Sync> =
            std::io::Error::other("store unreachable").into();
        assert!(!probe_reports_operational_backend(&Err(
            keyring_core::Error::NoStorageAccess(access)
        )));
        assert!(!probe_reports_operational_backend(&Err(
            keyring_core::Error::BadEncoding(vec![0xff])
        )));
        assert!(!probe_reports_operational_backend(&Err(
            keyring_core::Error::TooLong("service".into(), 32)
        )));
        assert!(!probe_reports_operational_backend(&Err(
            keyring_core::Error::Ambiguous(Vec::new())
        )));
    }

    /// Standing rule pinned with the persistence evidence (linux-keyutils-keyring-store
    /// docs): on Linux the recommendation is ALWAYS `EncryptedFile` — the
    /// kernel keyring does not survive a reboot.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_recommendation_is_always_encrypted_file() {
        let rec = recommendation_for(true, &None);
        assert!(
            matches!(rec, AuthSource::EncryptedFile { .. }),
            "Linux must recommend EncryptedFile even when the keyring is available"
        );
    }

    /// On platforms with a persistent native store, an available keyring
    /// implies a `Keyring` recommendation.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn persistent_platforms_recommend_keyring_when_available() {
        assert!(matches!(
            recommendation_for(true, &None),
            AuthSource::Keyring { .. }
        ));
    }
}
