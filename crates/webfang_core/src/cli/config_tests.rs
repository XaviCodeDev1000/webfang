use super::*;

/// A missing path that is absolute on every platform. A literal like
/// `/nonexistent/...` is only *rooted* on Windows — `Path::is_absolute`
/// there demands a drive prefix — so `load_explicit` would reject it as
/// `NotAbsolute` before ever discovering the file does not exist.
/// `temp_dir()` is absolute on all supported platforms.
fn missing_absolute_path() -> std::path::PathBuf {
    std::env::temp_dir().join("webfang-nonexistent-config/config.toml")
}

#[test]
fn test_load_defaults_when_no_file() {
    let config = load_platform_default(Path::new("/nonexistent/path/config.toml"))
        .expect("a missing platform default is a fresh install, not an error");
    assert!(config.format.is_none());
    assert!(config.concurrency.is_none());
    assert!(config.log_level.is_none());
}

#[test]
fn test_load_from_valid_toml() {
    let tmp = std::env::temp_dir().join("webfang_test_config.toml");
    let content = r#"
format = "json"
concurrency = "auto"
log_level = "debug"
max_pages = 20
"#;
    std::fs::write(&tmp, content).unwrap();
    let config = ConfigDefaults::load_explicit(&tmp).expect("a valid file must load");
    assert_eq!(config.format, Some("json".to_string()));
    assert_eq!(config.concurrency, Some("auto".to_string()));
    assert_eq!(config.log_level, Some("debug".to_string()));
    assert_eq!(config.max_pages, Some(20));
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn test_load_ignore_waf_from_toml() {
    // REQ-WAF-07: persistent ignore_waf config field round-trips via TOML.
    let tmp = std::env::temp_dir().join("webfang_test_config_ignore_waf.toml");
    std::fs::write(&tmp, "ignore_waf = true\n").unwrap();
    let config = ConfigDefaults::load_explicit(&tmp).expect("a valid file must load");
    assert_eq!(config.ignore_waf, Some(true));
    let _ = std::fs::remove_file(&tmp);
}

/// #3432: `adaptive_selectors` round-trips through TOML like every
/// other spec-backed key, and stays absent (`None`) when undeclared.
#[test]
fn test_adaptive_selectors_from_toml() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "adaptive_selectors = true\n").expect("write config");
    let config = ConfigDefaults::load_explicit(&path).expect("a valid file must load");
    assert_eq!(config.adaptive_selectors, Some(true));
    assert!(ConfigDefaults::default().adaptive_selectors.is_none());
}

#[test]
fn test_ignore_waf_defaults_to_none() {
    let config = load_platform_default(Path::new("/nonexistent/path/config.toml"))
        .expect("a missing platform default is a fresh install, not an error");
    assert!(config.ignore_waf.is_none());
}

#[test]
fn test_is_no_color_default() {
    // Default should be false (no env var set in test)
    let val = is_no_color();
    assert!(!val);
}

/// Issue #1814 (defect 1): `init_logging_dual` must propagate a failed
/// subscriber install as a typed [`CliError`] instead of swallowing it
/// with `.ok()`.
///
/// Deterministic under cargo-nextest (one process per test): the
/// `set_global_default` below is the install that makes `try_init` fail.
/// Under a shared-process libtest run an earlier test may have installed a
/// global subscriber already — either way the fallible init must return
/// `Err`, so the assertion holds in both runners.
#[test]
fn init_logging_dual_fails_when_global_subscriber_is_set() {
    // Arrange: a global subscriber is already installed.
    let _ = tracing::subscriber::set_global_default(tracing::subscriber::NoSubscriber::new());

    // Act
    let result = init_logging_dual("info", false, true, None);

    // Assert: a typed CliError whose English message names the cause.
    let Err(err) = result else {
        panic!("init must fail when a global subscriber is already installed");
    };
    assert!(
        err.to_string()
            .contains("could not install the logging subscriber"),
        "error must name the subscriber failure in English, got: {err}"
    );
}

#[test]
fn test_should_emit_emoji_default() {
    assert!(should_emit_emoji());
}

/// A malformed TOML file at the platform-default path must stop the load:
/// `load_platform_default` returns the parse error instead of swapping the
/// operator's file for defaults (#3129). The end-to-end pin is
/// `malformed_platform_default_config_exits_78`; this is the unit half.
#[test]
fn platform_default_policy_refuses_a_malformed_file() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, "this is [[[ not valid toml")
        .expect("config file should be written");

    assert!(matches!(
        load_platform_default(&config_path),
        Err(ConfigLoadError::Malformed { .. })
    ));
}

// ---------------------------------------------------------------------
// #1659 — the loader must not degrade silently on anything but NotFound
// ---------------------------------------------------------------------

/// The sharpest statement of the fix: for one and the same missing file,
/// the platform default degrades while the explicit override fails. Before
/// #1659 both paths returned defaults and the run could not tell an
/// operator that their config was never read.
#[test]
fn explicit_override_fails_where_the_platform_default_degrades() {
    let missing = missing_absolute_path();

    let config = load_platform_default(&missing)
        .expect("a missing platform default is a fresh install, not an error");
    assert!(
        config.format.is_none(),
        "a missing platform default must still degrade to defaults"
    );

    assert!(
        matches!(
            ConfigDefaults::load_explicit(&missing),
            Err(ConfigLoadError::NotFound { .. })
        ),
        "a missing explicit override must be an error, not a silent default"
    );
}

/// The classification `load` branches on. `NotFound` is the only variant
/// that degrades silently; every other one is loud. This is the invariant
/// that the pre-#1659 `let Ok(content) = … else { return default() }` threw
/// away.
#[test]
fn only_a_missing_file_classifies_as_not_found() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");

    // A path that does not exist: the one benign case.
    assert!(matches!(
        ConfigDefaults::read_and_parse(&tmp.path().join("absent.toml")),
        Err(ConfigLoadError::NotFound { .. })
    ));

    // A path that exists but is a directory: `EISDIR`, NOT NotFound.
    let dir_path = tmp.path().join("config.toml");
    std::fs::create_dir(&dir_path).expect("create directory");
    assert!(
        matches!(
            ConfigDefaults::read_and_parse(&dir_path),
            Err(ConfigLoadError::Io { .. })
        ),
        "a directory must classify as Io, never as NotFound"
    );

    // An existing file that is not valid UTF-8: `InvalidData`, NOT
    // NotFound — and never a parse error either, since `read_to_string`
    // rejects the bytes before TOML is involved.
    let utf8_path = tmp.path().join("invalid-utf8.toml");
    std::fs::write(&utf8_path, [0xff_u8, 0xfe, 0x00]).expect("write invalid UTF-8");
    assert!(
        matches!(
            ConfigDefaults::read_and_parse(&utf8_path),
            Err(ConfigLoadError::Io { .. })
        ),
        "invalid UTF-8 must classify as Io"
    );
}

/// A relative `WEBFANG_CONFIG` is rejected outright: under a daemon or
/// service manager the working directory is whatever the supervisor chose,
/// so the same variable would name a different file depending on who
/// started the process.
#[test]
fn load_explicit_rejects_a_relative_path() {
    let relative = Path::new("config.toml");
    match ConfigDefaults::load_explicit(relative) {
        Err(ConfigLoadError::NotAbsolute { path }) => {
            assert_eq!(
                path, "config.toml",
                "the message must name the rejected value"
            );
        },
        other => panic!("a relative override must be NotAbsolute, got {other:?}"),
    }
}

/// The typo case from the issue report: a path that does not exist is an
/// error, never a silent fallback.
#[test]
fn load_explicit_rejects_a_missing_file() {
    let missing = missing_absolute_path();
    assert!(matches!(
        ConfigDefaults::load_explicit(&missing),
        Err(ConfigLoadError::NotFound { .. })
    ));
}

#[test]
fn load_explicit_rejects_a_directory() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let dir_path = tmp.path().join("config.toml");
    std::fs::create_dir(&dir_path).expect("create directory");
    assert!(matches!(
        ConfigDefaults::load_explicit(&dir_path),
        Err(ConfigLoadError::Io { .. })
    ));
}

#[test]
fn load_explicit_rejects_invalid_utf8() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, [0xff_u8, 0xfe, 0x00]).expect("write invalid UTF-8");
    assert!(matches!(
        ConfigDefaults::load_explicit(&path),
        Err(ConfigLoadError::Io { .. })
    ));
}

#[test]
fn load_explicit_rejects_malformed_toml() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "this is [[[ not valid toml").expect("write malformed TOML");

    assert!(matches!(
        ConfigDefaults::load_explicit(&path),
        Err(ConfigLoadError::Malformed { .. })
    ));
}

#[test]
fn load_explicit_accepts_a_valid_file() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "format = \"json\"\nmax_pages = 7\n").expect("write valid TOML");

    let config = ConfigDefaults::load_explicit(&path).expect("a valid override must load");
    assert_eq!(config.format, Some("json".to_string()));
    assert_eq!(config.max_pages, Some(7));
}

/// An EMPTY file yields exactly the all-`None` defaults the old absent
/// file produced. This is the equivalence the shared behavioral harness
/// now depends on: it points every spawned binary at an empty config
/// because an absent one is no longer accepted as an override.
#[test]
fn load_explicit_accepts_an_empty_file_as_all_defaults() {
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "").expect("write empty config");

    let config = ConfigDefaults::load_explicit(&path).expect("an empty override must load");
    assert!(config.format.is_none());
    assert!(config.concurrency.is_none());
    assert!(config.log_level.is_none());
    assert!(config.max_pages.is_none());
    assert!(config.providers.is_empty());
}

/// User-facing messages are in English AND carry the path. The path is the
/// load-bearing half: an operator who cannot see WHICH file failed cannot
/// act on the message, which is the whole defect #1659 closes.
#[test]
fn load_explicit_messages_are_spanish_and_name_the_path() {
    let missing = missing_absolute_path();
    let msg = ConfigDefaults::load_explicit(&missing)
        .expect_err("a missing override must fail")
        .to_string();
    assert!(
        msg.starts_with("the configuration file does not exist"),
        "user-facing config errors are in English, got: {msg}"
    );
    assert!(
        msg.contains(&missing.display().to_string()),
        "the message must name the offending path, got: {msg}"
    );

    let relative = Path::new("config.toml");
    let msg = ConfigDefaults::load_explicit(relative)
        .expect_err("a relative override must fail")
        .to_string();
    assert!(
        msg.starts_with("WEBFANG_CONFIG must be an absolute path"),
        "user-facing config errors are in English, got: {msg}"
    );
}

/// `PermissionDenied` is the case the issue names first, and the one a
/// developer hits most often in practice. Unix-only because the mode bits
/// are the mechanism; root ignores them, so the test returns early there
/// rather than asserting something the OS will not enforce.
#[cfg(unix)]
#[test]
fn load_explicit_reports_permission_denied() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "format = \"json\"\n").expect("write config");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("chmod 000");

    if std::fs::read_to_string(&path).is_ok() {
        // Running with privileges that bypass the mode bits: the case is
        // untestable here, not broken.
        return;
    }

    match ConfigDefaults::load_explicit(&path) {
        Err(ConfigLoadError::Io { source, .. }) => {
            assert_eq!(source.kind(), std::io::ErrorKind::PermissionDenied);
        },
        other => panic!("an unreadable override must be an Io error, got {other:?}"),
    }
}

// ========================================================================
// load_config_defaults_or_diag — the diagnostic policy (R4-1)
//
// The binary tests cannot pin the fresh-install arm: they always set
// WEBFANG_CONFIG (the fail-closed arm of the same function), so the
// default-path degradation is asserted here, against a path directly.
// ========================================================================

/// A nonexistent platform-default path degrades to empty defaults: that
/// is a fresh install, and "no provider configured" is the CORRECT
/// diagnosis for it. `EnvGuard` keeps the ambient environment from
/// flipping the call into the explicit-override arm (issue #926 class).
#[test]
fn or_diag_degrades_only_a_missing_default_path() {
    let _guard = webfang_test_utils::EnvGuard::clean(&["WEBFANG_CONFIG"]);
    let config = load_config_defaults_or_diag(&missing_absolute_path())
        .expect("a missing default-path file is a fresh install, not an error");
    assert!(config.format.is_none());
    assert!(config.providers.is_empty());
    assert!(config.model_profiles.is_empty());
}

/// A malformed platform-default path is an `Err`, never a degraded
/// diagnosis: this is the exact case `doctor`/`show` used to render as
/// "There is no provider in the configuration file".
#[test]
fn or_diag_refuses_a_malformed_default_path() {
    let _guard = webfang_test_utils::EnvGuard::clean(&["WEBFANG_CONFIG"]);
    let tmp = tempfile::tempdir().expect("tempdir should be created");
    let path = tmp.path().join("config.toml");
    std::fs::write(&path, "format = ").expect("write broken TOML");
    let err = load_config_defaults_or_diag(&path)
        .expect_err("a malformed config must not degrade a diagnostic");
    assert!(matches!(err, ConfigLoadError::Malformed { .. }));
    let msg = err.to_string();
    assert!(
        msg.contains("could not be loaded"),
        "the error must name the file problem in English, got: {msg}"
    );
}

/// S17: an invalid tenant-or-run identifier is a configuration error, not
/// a silent fallback to the shared default root. The check runs before any
/// path is resolved, so no state can be written unscoped.
#[test]
fn invalid_tenant_identifier_fails_the_config_load() {
    use webfang_test_utils::EnvGuard;

    let _guard = EnvGuard::with(&[("WEBFANG_TENANT_ID", "../escape")]);
    let error =
        load_config_defaults().expect_err("an invalid identifier must fail closed, not degrade");
    assert!(
        matches!(error, ConfigLoadError::InvalidTenantId { .. }),
        "expected InvalidTenantId, got: {error}"
    );
}
