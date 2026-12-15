//! AuthSource — where a provider AI credential comes from.
//!
//! Specification: `docs/architecture/ai-providers-design.md` §1–§3.
//!
//! Design decisions (settled, do not re-litigate):
//! - No `Inline` variant in v1 (secrets in config = risk with no real mitigation).
//! - No implicit fallback between sources: the configured source is the only
//!   one attempted; if it fails, it fails explicitly with its own error.
//! - `Env` is legacy (CI/development), never the default.
//! - `None` (B1) is a declared source, not an absence: the endpoint is
//!   anonymous **by design**, and that is the difference from "a credential
//!   that could not be resolved". See [`AuthSource::resolve`].

use std::path::PathBuf;

use crate::domain::credentials::ApiKey;

/// Credential resolution errors (`docs/architecture/ai-providers-design.md` §2).
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    /// The keyring backend is not available on this system.
    #[error("keyring not available on this system")]
    KeyringUnavailable,
    /// No credential exists for the requested service/account pair.
    #[error("no credential found for {service}/{account}")]
    CredentialNotFound {
        /// Requested service.
        service: String,
        /// Requested account.
        account: String,
    },
    /// The keyring backend exists but failed to operate.
    #[error("keyring error: {0}")]
    KeyringFailure(String),
    /// The credentials file does not exist at the configured path.
    #[error("credentials file not found: {0}")]
    FileNotFound(PathBuf),
    /// I/O error reading the credentials file.
    #[error("could not read the credentials file {0}: {1}")]
    FileRead(PathBuf, String),
    /// The file could not be decrypted (missing/invalid identity or format).
    #[error("could not decrypt the credentials file {0}: {1}")]
    Decrypt(PathBuf, String),
    /// The file decrypted but contains no usable credential.
    #[error("invalid credential format in {0}")]
    FileFormat(PathBuf),
    /// The configured environment variable does not exist.
    #[error("environment variable {0} is not set")]
    EnvNotSet(String),
    /// The obtained credential is not usable (empty, non-Unicode, etc.).
    #[error("invalid credential: {0}")]
    Invalid(String),
}

/// Where a provider's API key comes from.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum AuthSource {
    /// Credential in the system secret store
    /// (Linux: kernel keyutils; macOS: keychain; Windows: Credential Manager).
    Keyring {
        /// Service (application name) the credential was stored under.
        service: String,
        /// Account (user/field) within the service.
        account: String,
    },
    /// Credential in an `age`-encrypted file on disk.
    EncryptedFile {
        /// Path to the encrypted credentials file.
        path: PathBuf,
    },
    /// Credential in an environment variable (legacy, CI or development only).
    Env {
        /// Name of the environment variable holding the API key.
        var: String,
    },
    /// No credential: the endpoint is anonymous by design (B1).
    ///
    /// Exists so that a local keyless endpoint (Ollama, LM Studio, a
    /// self-hosted embeddings server) is **expressible**. Before this
    /// variant, `resolve()` had no "no credential" return: every provider
    /// needed a key source, and ADR condition 1 was
    /// unreachable by construction.
    ///
    /// It is not an alias for "no `auth`": the field remains mandatory in the
    /// config file. `{"source": "none"}` is an explicit
    /// statement, and its absence is still a parse error.
    ///
    /// ## Invariants (they are the product, not implementation details)
    ///
    /// 1. `resolve()` returns [`None`] **without** attempting any other source
    ///    and **without** touching the environment: a valid key present in the
    ///    environment must not be able to leak into an endpoint the user
    ///    declared anonymous.
    /// 2. It never synthesizes an `Authorization` header: a missing
    ///    credential is expressed as a missing header, never as an
    ///    empty one (`Bearer `) that a server could interpret as an invalid
    ///    key instead of as an anonymous request.
    /// 3. A credential that is **configured but unresolvable** remains a hard
    ///    error ([`AuthError`]); there is no path from a resolution failure
    ///    to this variant.
    None,
}

impl AuthSource {
    /// Resolves the credential from its source. No fallback: the configured
    /// source is the only one attempted (doc §3).
    ///
    /// `Ok(None)` means **"this endpoint is anonymous"**, and only the
    /// [`AuthSource::None`] variant produces it. `Err` always means "there
    /// was a credential and it could not be obtained" — the two cases are
    /// never confused, and they are precisely what a 401 needs to tell
    /// apart afterwards.
    ///
    /// # Errors
    ///
    /// Any [`AuthError`] if the configured source cannot deliver a usable
    /// credential.
    pub fn resolve(&self) -> Result<Option<ApiKey>, AuthError> {
        match self {
            Self::None => Ok(None),
            Self::Keyring { service, account } => resolve_keyring(service, account).map(Some),
            Self::EncryptedFile { path } => resolve_encrypted_file(path).map(Some),
            Self::Env { var } => resolve_env(var).map(Some),
        }
    }

    /// Short, stable label of the configured source, for structured logs
    /// and diagnostics.
    ///
    /// It is the **declared source**, not the outcome: it exists precisely so
    /// a log can say `auth_source="none"` (nothing was sent) versus
    /// `auth_source="env"` (something was sent and the server rejected it).
    /// It never contains or derives from the secret.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Keyring { .. } => "keyring",
            Self::EncryptedFile { .. } => "encrypted_file",
            Self::Env { .. } => "env",
        }
    }

    /// Whether this source explicitly declares an anonymous endpoint.
    #[must_use]
    pub fn is_anonymous(&self) -> bool {
        matches!(self, Self::None)
    }
}

fn resolve_keyring(service: &str, account: &str) -> Result<ApiKey, AuthError> {
    #[cfg(miri)]
    {
        // Miri cannot execute the kernel keyctl syscall (linux-keyutils:
        // "unsupported syscall number 250", #1514). Under Miri the keyring
        // backend is reported as unavailable — `AuthError::KeyringUnavailable`
        // is already a documented outcome of this resolver and the no-fallback
        // contract is unaffected.
        let _ = (service, account);
        return Err(AuthError::KeyringUnavailable);
    }
    #[cfg(not(miri))]
    {
        // The store (and the key it addresses the credential with) is
        // decided by `domain::keyring_store`: it is the only place that knows
        // which store this platform has. The contract does not change — no
        // fallback, `Ok(None)` only for `AuthSource::None`.
        let entry = crate::domain::keyring_store::entry(service, account)
            .map_err(|_| AuthError::KeyringUnavailable)?;
        match entry.get_password() {
            Ok(secret) if secret.is_empty() => Err(AuthError::Invalid(format!(
                "empty credential in keyring {service}/{account}"
            ))),
            Ok(secret) => Ok(ApiKey::new(secret)),
            Err(keyring_core::Error::NoEntry) => Err(AuthError::CredentialNotFound {
                service: service.to_string(),
                account: account.to_string(),
            }),
            Err(err) => Err(AuthError::KeyringFailure(err.to_string())),
        }
    }
}

/// Environment variable holding the `age` identity (X25519 private key). ONLY
/// an explicit override for CI/headless environments with no reliable user
/// disk. On a normal machine the identity lives in
/// `~/.config/webfang/identity.key` with 0600 permissions (`~/.ssh/id_ed25519` model).
///
/// Security rule (settled decision): the identity is NOT designed to live in
/// env permanently — `/proc/<pid>/environ` is readable by any process of the
/// same user and shows up in crash dumps. Env is the CI shortcut, never the
/// default the wizard recommends.
const AGE_IDENTITY_ENV: &str = "WEBFANG_AGE_IDENTITY";

/// Default path of the local `age` identity
/// (`<config>/webfang/identity.key`, per platform via
/// [`crate::domain::paths`]: XDG on Linux, %APPDATA% on Windows).
///
/// `pub(crate)`: the wizard (`infrastructure::wizard`) reuses this path to
/// create the file — a single definition of "where the identity lives", not
/// two that can diverge.
pub(crate) use crate::domain::paths::default_identity_path;

/// Resolves the `age` identity: env if set (CI override), otherwise the
/// default local file. Verifies 0600 permissions on the file.
///
/// Operations (wizard contract):
/// - **Generation**: the wizard creates it on the first run (`age` generates
///   the identity, writes it with 0600). If `~/.config/webfang/` is not
///   writable, the wizard fails with the original `io::Error` — no silent
///   fallback. The wizard says so out loud (doc `ai-providers-design.md` §8a):
///   without that message the user assumes "safe by magic" and never backs up.
/// - **Loss → rotate, not "re-configure"**: if `identity.key` is lost,
///   ALL ciphertexts encrypted with it become undecryptable at once
///   (as many providers as use that identity). The only way out is the
///   wizard's explicit **rotate** command: new identity + re-encrypt whatever
///   the user provides again + delete the orphaned `.age` files. "Re-configuring"
///   leaves dead files lying around that look in use.
/// - **Fail closed on permissions**: filesystems without POSIX permissions (FAT32,
///   WSL's `/mnt/c`, ACL-less NFS) always report lax modes and the `0600`
///   check rejects them — deliberate. The way out is moving the config to a
///   POSIX FS or using the env override consciously, never relaxing the
///   global check.
fn resolve_identity() -> Result<age::x25519::Identity, AuthError> {
    use std::io::Read as _;

    if let Ok(env_identity) = std::env::var(AGE_IDENTITY_ENV) {
        return env_identity.trim().parse().map_err(|e| {
            AuthError::Invalid(format!("invalid identity in {AGE_IDENTITY_ENV}: {e}"))
        });
    }
    let path = default_identity_path();
    if !path.exists() {
        return Err(AuthError::FileNotFound(path));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path)
            .map_err(|e| AuthError::FileRead(path.clone(), e.to_string()))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(AuthError::Invalid(format!(
                "unsafe permissions on {}: {:o} (0600 required, visible to group/others)",
                path.display(),
                mode & 0o777
            )));
        }
    }
    #[cfg(not(unix))]
    {
        // XP-F-02 (#1608): without POSIX there are no mode bits to audit; NTFS
        // and macOS ACLs cannot be read from std, so this check
        // CANNOT assert "0600" here. The expected confidentiality is the
        // user profile's default ACLs. This is not a silent pass:
        // the limitation is documented in this block and recorded in the
        // log so diagnostics show it.
        tracing::debug!(
            path = %path.display(),
            "identity permission check unavailable on this platform; \
             relying on profile-default ACLs (XP-F-02)"
        );
    }
    let mut key = String::new();
    std::fs::File::open(&path)
        .and_then(|mut f| f.read_to_string(&mut key))
        .map_err(|e| AuthError::FileRead(path.clone(), e.to_string()))?;
    key.trim()
        .parse()
        .map_err(|e| AuthError::Invalid(format!("invalid identity in {}: {e}", path.display())))
}

fn resolve_encrypted_file(path: &std::path::Path) -> Result<ApiKey, AuthError> {
    use std::io::Read as _;

    if !path.exists() {
        return Err(AuthError::FileNotFound(path.to_path_buf()));
    }
    let identity = resolve_identity()?;
    let ciphertext =
        std::fs::read(path).map_err(|e| AuthError::FileRead(path.to_path_buf(), e.to_string()))?;
    let decryptor = age::Decryptor::new(ciphertext.as_slice())
        .map_err(|e| AuthError::Decrypt(path.to_path_buf(), e.to_string()))?;
    let mut reader = decryptor
        .decrypt(std::iter::once(&identity as _))
        .map_err(|e| AuthError::Decrypt(path.to_path_buf(), e.to_string()))?;
    let mut secret = String::new();
    reader
        .read_to_string(&mut secret)
        .map_err(|e| AuthError::Decrypt(path.to_path_buf(), e.to_string()))?;
    let secret = secret.trim().to_string();
    if secret.is_empty() {
        return Err(AuthError::FileFormat(path.to_path_buf()));
    }
    Ok(ApiKey::new(secret))
}

fn resolve_env(var: &str) -> Result<ApiKey, AuthError> {
    match std::env::var(var) {
        Ok(value) if !value.trim().is_empty() => Ok(ApiKey::new(value.trim())),
        Ok(_) => Err(AuthError::Invalid(format!(
            "variable {var} is set but empty"
        ))),
        Err(std::env::VarError::NotPresent) => Err(AuthError::EnvNotSet(var.to_string())),
        Err(std::env::VarError::NotUnicode(_)) => Err(AuthError::Invalid(format!(
            "variable {var} is not valid Unicode"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use webfang_test_utils::{env_remove, env_set};

    #[test]
    fn env_resolves_configured_var() {
        let var = "WEBFANG_TEST_AUTHSOURCE_ENV_OK";
        env_set(var, "sk-test-123");
        let source = AuthSource::Env {
            var: var.to_string(),
        };
        let key = source
            .resolve()
            .expect("must resolve")
            .expect("Env must return a credential, not None");
        assert_eq!(key.expose_secret(), "sk-test-123");
        env_remove(var);
    }

    #[test]
    fn env_not_set_fails_with_envnotset() {
        let source = AuthSource::Env {
            var: "WEBFANG_TEST_AUTHSOURCE_MISSING_VAR_XYZ".to_string(),
        };
        let err = source.resolve().expect_err("must fail");
        assert!(matches!(err, AuthError::EnvNotSet(_)));
        assert!(err
            .to_string()
            .contains("WEBFANG_TEST_AUTHSOURCE_MISSING_VAR_XYZ"));
    }

    #[test]
    fn env_empty_value_is_invalid() {
        let var = "WEBFANG_TEST_AUTHSOURCE_ENV_EMPTY";
        env_set(var, "   ");
        let source = AuthSource::Env {
            var: var.to_string(),
        };
        let err = source.resolve().expect_err("an empty value must fail");
        assert!(matches!(err, AuthError::Invalid(_)));
        env_remove(var);
    }

    #[test]
    fn encrypted_file_missing_fails_with_filenotfound() {
        let source = AuthSource::EncryptedFile {
            path: "/nonexistent/webfang-test-key.age".into(),
        };
        let err = source.resolve().expect_err("must fail");
        assert!(matches!(err, AuthError::FileNotFound(_)));
    }

    #[test]
    fn no_implicit_fallback_from_keyring_to_env() {
        // A keyring with a nonexistent credential must fail with CredentialNotFound
        // (or KeyringUnavailable if the backend does not exist) and NEVER try Env,
        // even though the trap is set in the environment.
        let var = "WEBFANG_TEST_AUTHSOURCE_FALLBACK_TRAP";
        env_set(var, "sk-should-not-be-used");
        let source = AuthSource::Keyring {
            service: "webfang-test-nonexistent-service".to_string(),
            account: "no-such-account".to_string(),
        };
        let err = source.resolve().expect_err("must fail without fallback");
        assert!(matches!(
            err,
            AuthError::CredentialNotFound { .. }
                | AuthError::KeyringUnavailable
                | AuthError::KeyringFailure(_)
        ));
        env_remove(var);
    }

    #[test]
    fn serde_tag_parsing_snake_case() {
        let env: AuthSource = serde_json::from_str(r#"{"source": "env", "var": "FOO"}"#).unwrap();
        assert!(matches!(env, AuthSource::Env { .. }));
        let kr: AuthSource =
            serde_json::from_str(r#"{"source": "keyring", "service": "s", "account": "a"}"#)
                .unwrap();
        assert!(matches!(kr, AuthSource::Keyring { .. }));
        let ef: AuthSource =
            serde_json::from_str(r#"{"source": "encrypted_file", "path": "/tmp/k.age"}"#).unwrap();
        assert!(matches!(ef, AuthSource::EncryptedFile { .. }));
        // There is no inline variant in v1 (doc acceptance criterion).
        let inline: Result<AuthSource, _> =
            serde_json::from_str(r#"{"source": "inline", "value": "sk-x"}"#);
        assert!(inline.is_err());
        // `none` is a real variant (B1), expressed with the same
        // tagged form as the others.
        let anon: AuthSource = serde_json::from_str(r#"{"source": "none"}"#).unwrap();
        assert!(matches!(anon, AuthSource::None));
    }

    /// Invariant 1 (domain level): `None` resolves to `None` without looking
    /// at **any** other source, even if the environment holds a valid key.
    #[test]
    fn none_resolves_to_no_credential_without_touching_the_environment() {
        let var = "WEBFANG_TEST_AUTHSOURCE_NONE_TRAP";
        env_set(var, "sk-must-not-be-used");
        let resolved = AuthSource::None
            .resolve()
            .expect("None is never an error: it is a declared absence");
        assert!(
            resolved.is_none(),
            "None must return Ok(None), not a credential nor an error"
        );
        assert!(AuthSource::None.is_anonymous());
        assert_eq!(AuthSource::None.label(), "none");
        env_remove(var);
    }

    /// The four sources expose a distinct stable label: a 401 log relies on
    /// it to not read "invalid credential" when what was there was an
    /// anonymous request.
    #[test]
    fn every_source_has_a_distinct_stable_label() {
        assert_eq!(AuthSource::None.label(), "none");
        assert_eq!(
            AuthSource::Env {
                var: "X".to_string()
            }
            .label(),
            "env"
        );
        assert_eq!(
            AuthSource::Keyring {
                service: "s".to_string(),
                account: "a".to_string()
            }
            .label(),
            "keyring"
        );
        assert_eq!(
            AuthSource::EncryptedFile {
                path: "/tmp/k.age".into()
            }
            .label(),
            "encrypted_file"
        );
    }

    #[test]
    fn encrypted_file_roundtrip_with_age() {
        use age::secrecy::ExposeSecret as _;
        // Generates identity + recipient, encrypts a credential with age, and
        // verifies resolve() recovers it intact through WEBFANG_AGE_IDENTITY.
        let identity = age::x25519::Identity::generate();
        let recipient = identity.to_public();
        let plaintext = "sk-age-roundtrip-secret";
        use std::io::Write as _;
        let ciphertext = {
            let mut out =
                age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
                    .expect("encryptor")
                    .wrap_output(Vec::new())
                    .expect("wrap_output");
            out.write_all(plaintext.as_bytes()).expect("write");
            out.finish().expect("finish")
        };

        let tmp = tempfile::TempDir::new().expect("tmpdir");
        let path = tmp.path().join("cred.age");
        std::fs::write(&path, &ciphertext).expect("write ciphertext");

        // The identity lives in the local file (~/.ssh/id_ed25519 model),
        // NOT in env. A SINGLE guard: two simultaneous EnvGuards = deadlock
        // (ENV_LOCK, policy #1349).
        let identity_str = identity.to_string().expose_secret().to_string();
        let mut env = webfang_test_utils::EnvGuard::with(&[(
            "XDG_CONFIG_HOME",
            tmp.path().to_str().expect("utf8 tmp"),
        )]);
        let id_path = default_identity_path();
        std::fs::create_dir_all(id_path.parent().expect("parent")).expect("mkdir identity dir");
        std::fs::write(&id_path, identity_str.trim()).expect("write identity");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&id_path, std::fs::Permissions::from_mode(0o600))
                .expect("chmod 0600");
        }
        env.remove(AGE_IDENTITY_ENV);
        let source = AuthSource::EncryptedFile { path };
        let key = source
            .resolve()
            .expect("roundtrip must resolve")
            .expect("EncryptedFile must return a credential, not None");
        assert_eq!(key.expose_secret(), plaintext);
    }

    /// Security rule: the identity is NEVER taken from env by default nor
    /// recommended there; `EncryptedFile` on Linux is real only because the
    /// identity lives on disk with 0600 (~/.ssh/id_ed25519 model).
    #[cfg(unix)]
    #[test]
    fn identity_file_with_loose_permissions_is_rejected() {
        use age::secrecy::ExposeSecret as _;
        use std::os::unix::fs::PermissionsExt as _;

        let identity = age::x25519::Identity::generate();
        let tmp = tempfile::TempDir::new().expect("tmpdir");
        let mut env = webfang_test_utils::EnvGuard::with(&[(
            "XDG_CONFIG_HOME",
            tmp.path().to_str().expect("utf8 tmp"),
        )]);
        // No env override: if WEBFANG_AGE_IDENTITY existed, it would mask the
        // file-permission check.
        env.remove(AGE_IDENTITY_ENV);
        let id_path = default_identity_path();
        std::fs::create_dir_all(id_path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&id_path, identity.to_string().expose_secret().trim()).expect("write");
        // 0644: readable by group/others — must be rejected before parsing.
        std::fs::set_permissions(&id_path, std::fs::Permissions::from_mode(0o644))
            .expect("chmod 0644");

        let err = match resolve_identity() {
            Err(e) => e,
            Ok(_) => panic!("0644 must be rejected"),
        };
        assert!(
            err.to_string().contains("unsafe permissions"),
            "the error must name the permissions, not fail with something else: {err}"
        );
    }

    /// The CI override: if WEBFANG_AGE_IDENTITY is set, it wins over
    /// the file (and does not require the local file to exist).
    #[test]
    fn env_identity_overrides_file() {
        use age::secrecy::ExposeSecret as _;

        let identity = age::x25519::Identity::generate();
        // XDG points at a dir WITHOUT identity.key: if env did not win, this
        // would be FileNotFound. With env, it must resolve. A single guard (#1349).
        let tmp = tempfile::TempDir::new().expect("tmpdir");
        let mut env = webfang_test_utils::EnvGuard::with(&[(
            "XDG_CONFIG_HOME",
            tmp.path().to_str().expect("utf8 tmp"),
        )]);
        env.set(
            AGE_IDENTITY_ENV,
            identity.to_string().expose_secret().trim(),
        );
        let resolved = match resolve_identity() {
            Ok(id) => id,
            Err(e) => panic!("the env override must resolve, got: {e}"),
        };
        assert_eq!(
            resolved.to_string().expose_secret().trim(),
            identity.to_string().expose_secret().trim()
        );
    }
}
