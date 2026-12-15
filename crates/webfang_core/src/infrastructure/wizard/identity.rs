//! Generation of the local `age` identity (first run, §8a).
//!
//! The identity lives in `<config>/webfang/identity.key` with single-owner
//! confidentiality (0600 on unix; profile-default ACLs on Windows).
//! ATOMIC write with restrictive permissions from creation: never
//! write-then-chmod (it leaves a window readable by others).

use std::path::{Path, PathBuf};

use crate::domain::auth_source::default_identity_path;

/// Wizard setup error (user-facing messages in English).
#[derive(Debug, thiserror::Error)]
pub enum WizardError {
    /// The identity file already exists: the wizard never overwrites in
    /// silence — rotate is the explicit path ([`crate::infrastructure::wizard::RotationPlan`]).
    #[error("identity already exists at {}: use rotate, do not overwrite", .0.display())]
    IdentityAlreadyExists(PathBuf),
    /// I/O failure with the affected path (e.g. `~/.config/webfang/` not
    /// writable: the wizard fails with the original error, no silent
    /// fallback).
    #[error("could not write identity to {}: {source}", .path.display())]
    Io {
        /// Path that was being written.
        path: PathBuf,
        /// Original system error.
        #[source]
        source: std::io::Error,
    },
}

/// Default path where the wizard generates the identity (the same one
/// `resolve_identity` reads — a single definition, not two that diverge).
#[must_use]
pub fn wizard_default_identity_path() -> PathBuf {
    default_identity_path()
}

/// Generates a new `age` identity and writes it to `path` with atomic 0600.
///
/// # Errors
///
/// - [`WizardError::IdentityAlreadyExists`] if the file already exists (never
///   overwrites; rotate is the path).
/// - [`WizardError::Io`] if the parent dirs cannot be created or the file
///   cannot be written (e.g. no permission: fails with the original).
pub fn generate_identity_file(path: &Path) -> Result<age::x25519::Identity, WizardError> {
    if path.exists() {
        return Err(WizardError::IdentityAlreadyExists(path.to_path_buf()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| WizardError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    }
    let identity = age::x25519::Identity::generate();
    use age::secrecy::ExposeSecret as _;
    let secret = identity.to_string();
    write_0600_atomic(path, secret.expose_secret().as_bytes()).map_err(|source| {
        WizardError::Io {
            path: path.to_path_buf(),
            source,
        }
    })?;
    Ok(identity)
}

/// Write with 0600 from creation (never write-then-chmod).
#[cfg(unix)]
fn write_0600_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    // `create_new` + mode 0600 already guarantees the mode; defensive check
    // against umask/filesystems with odd semantics: if the final mode is
    // not exactly 0600, delete and fail before leaving a badly protected secret.
    let mode = std::fs::metadata(path)?.permissions().mode() & 0o777;
    if mode != 0o600 {
        std::fs::remove_file(path)?;
        return Err(std::io::Error::other(format!(
            "the filesystem does not honor mode 0600 (got {mode:o}): move the config to a POSIX FS"
        )));
    }
    Ok(())
}

/// Windows (XP-F-01, #1608): there are no POSIX mode bits to verify — no
/// direct mapping of 0600 exists. The confidentiality equivalent comes from
/// NTFS default ACLs on the user profile (`%USERPROFILE%` /
/// `%APPDATA%` are only accessible to the user and administrators); this
/// fact is documented here and CANNOT be asserted with a mode-bit check
/// as on unix.
///
/// Atomicity: temporary file in the SAME directory (same volume ⇒
/// `rename` is atomic) + final rename. The temporary file is opened with
/// `share_mode(0)` — no `FILE_SHARE_READ` or `FILE_SHARE_WRITE` — so no
/// other process reads the secret while it is being written.
#[cfg(windows)]
fn write_0600_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::windows::fs::OpenOptionsExt as _;

    let file_name = path.file_name().ok_or_else(|| {
        std::io::Error::other(format!(
            "identity path has no file name: {}",
            path.display()
        ))
    })?;
    let tmp = path.with_file_name(format!(".{}.tmp", file_name.to_string_lossy()));
    // An orphaned .tmp from a previous run would make create_new fail:
    // cleaning it is safe (it is our artifact, never a user file).
    std::fs::remove_file(&tmp).ok();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&tmp)?;
    file.write_all(contents)?;
    file.sync_all()?;
    drop(file);
    // `std::fs::rename` on Windows replaces the destination (MoveFileEx with
    // MOVEFILE_REPLACE_EXISTING): if the rename fails, clean up the temporary file.
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(source) => {
            std::fs::remove_file(&tmp).ok();
            Err(source)
        },
    }
}

/// Platforms without POSIX or Win32 (exotic builds): fail closed with a
/// clear message (move the config to a POSIX FS or use the env override
/// consciously).
#[cfg(not(any(unix, windows)))]
fn write_0600_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    std::fs::remove_file(path).ok();
    Err(std::io::Error::other(format!(
        "without POSIX permissions, {} cannot be protected: use a POSIX FS or the {} override",
        path.display(),
        "WEBFANG_AGE_IDENTITY"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use age::secrecy::ExposeSecret as _;

    fn tmp_identity() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::TempDir::new().expect("tmpdir");
        let path = tmp_path(&tmp);
        (tmp, path)
    }

    fn tmp_path(tmp: &tempfile::TempDir) -> PathBuf {
        tmp.path().join("webfang").join("identity.key")
    }

    #[test]
    fn generates_parseable_identity_with_0600() {
        let (_tmp, path) = tmp_identity();
        // Parent dirs do not exist: generate creates them.
        let identity = match generate_identity_file(&path) {
            Ok(i) => i,
            Err(e) => panic!("generates: {e}"),
        };
        let on_disk = std::fs::read_to_string(&path).expect("readable");
        assert_eq!(on_disk.trim(), identity.to_string().expose_secret().trim());
        // Re-parse: what was written is a valid identity.
        let _: age::x25519::Identity = on_disk.trim().parse().expect("parses");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "identity with exact 0600 mode");
        }
        #[cfg(windows)]
        {
            // XP-F-01 (#1608): on Windows there are no mode bits; the
            // invariants verifiable here are: the file landed on disk and
            // the atomic-write temporary file was cleaned up by the rename.
            assert!(
                !path.with_file_name(".identity.key.tmp").exists(),
                "the atomic-write temporary file must disappear after the rename"
            );
        }
    }

    #[test]
    fn second_generate_fails_without_overwriting() {
        let (_tmp, path) = tmp_identity();
        generate_identity_file(&path).expect("first generate");
        let before = std::fs::read(&path).expect("previous content");
        let err = match generate_identity_file(&path) {
            Err(e) => e,
            Ok(_) => panic!("second call must fail"),
        };
        assert!(
            matches!(err, WizardError::IdentityAlreadyExists(_)),
            "must be AlreadyExists, got: {err}"
        );
        let after = std::fs::read(&path).expect("later content");
        assert_eq!(before, after, "the existing file stays intact");
    }

    #[test]
    fn write_is_not_world_readable_from_creation() {
        let (_tmp, path) = tmp_identity();
        generate_identity_file(&path).expect("generates");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o077;
            assert_eq!(mode, 0o000, "no bits for group/other: {mode:o}");
        }
        #[cfg(windows)]
        {
            // XP-F-01 (#1608): no mode bits to verify on NTFS — the profile's
            // default ACLs are the confidentiality equivalent.
            // Verifiable from std: the file exists, is non-empty, and no
            // temporary file with the half-written secret survived.
            assert!(path.exists(), "identity must exist");
            assert!(
                !std::fs::read(&path).expect("readable").is_empty(),
                "identity must not be empty"
            );
            assert!(
                !path.with_file_name(".identity.key.tmp").exists(),
                "no temporary file must survive the atomic write"
            );
        }
    }

    #[test]
    fn unreadable_parent_dir_fails_with_original_io_error() {
        let tmp = tempfile::TempDir::new().expect("tmpdir");
        let blocked = tmp.path().join("blocked");
        std::fs::create_dir_all(&blocked).expect("mkdir");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o500))
                .expect("chmod 0500");
            let path = blocked.join("sub").join("identity.key");
            match generate_identity_file(&path) {
                Err(WizardError::Io { .. }) => {},
                Err(other) => panic!("must be Io with the original error, got: {other}"),
                // Entorno privilegiado (root/CI): los bits 0500 no bloquean y
                // el test no aplica. Se documenta, no se fuerza el fallo.
                Ok(_) => eprintln!("skip: entorno privilegiado ignora 0500"),
            }
        }
    }

    #[test]
    fn wizard_default_path_matches_resolver() {
        assert_eq!(wizard_default_identity_path(), default_identity_path());
    }
}
