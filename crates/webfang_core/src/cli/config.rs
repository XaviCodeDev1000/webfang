//! CLI Configuration Module
//!
//! T-010, T-011, T-012: Configuration defaults loading, NO_COLOR support.

use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};

use crate::cli::args::crawler::deserialize_jar_scope as de_scope;
use crate::cli::error::CliError;
use crate::cli::error::CliExit;

/// TOML defaults. Root keys stay permissive for `connect`'s round-trip; provider entries are strict (#3074).
/// Deserialized with `#[serde(default)]`: absent keys fall back to each field's default.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct ConfigDefaults {
    /// Default output format (markdown, text, json)
    pub format: Option<String>,
    /// Default export format (jsonl, vector, auto)
    pub export_format: Option<String>,
    /// Default concurrency level (number or "auto")
    pub concurrency: Option<String>,
    /// Default CSS selector
    pub selector: Option<String>,
    /// Default maximum pages to scrape
    pub max_pages: Option<usize>,
    /// Default delay between requests (ms)
    pub delay_ms: Option<u64>,
    /// Default random addition to the delay between requests (ms, #2610)
    pub jitter_ms: Option<u64>,
    /// Default log level
    pub log_level: Option<String>,
    /// Whether to use sitemap by default
    pub use_sitemap: Option<bool>,
    /// Default sitemap recursion depth
    pub sitemap_depth: Option<u8>,
    /// Default Obsidian wiki-links setting
    pub obsidian_wiki_links: Option<bool>,
    /// Default Obsidian tags (comma-separated string)
    pub obsidian_tags: Option<String>,
    /// Default Obsidian relative assets setting
    pub obsidian_relative_assets: Option<bool>,
    /// Default Obsidian vault path
    pub vault_path: Option<String>,
    /// Bypass WAF/CAPTCHA detection by default (REQ-WAF-07)
    pub ignore_waf: Option<bool>,
    /// Default explicit rate-limiter burst permits (budget model Q1 knob;
    /// 0 is rejected at staging with an error).
    pub rate_limit_burst: Option<u32>,
    /// Default cookie jar scope (#3161), parsed by `JarScope::FromStr`.
    #[serde(default, deserialize_with = "de_scope")]
    pub cookie_jar_scope: Option<crate::domain::JarScope>,
    /// Whether adaptive selector repair is requested by default (#3432).
    /// Config-file backing for the `--adaptive-selectors` spec entry: the
    /// binding lives in `options_spec::CONFIG_FILE_BINDINGS`, and the
    /// normalization pipeline stages it at `ConfigFile` rank like every
    /// other spec-backed key, so flag, env and TOML share one semantic.
    pub adaptive_selectors: Option<bool>,
    /// LLM provider declarations (`ai-providers-design.md` §4): `[[providers]]`
    /// entries with `id`, `display_name`, `kind`, `base_url`, `auth`,
    /// `capabilities` and optional `model` / `embedding_dim`. Absent = none;
    /// a malformed entry fails the whole file, and the run exits 78 (#3129).
    #[serde(default)]
    pub providers: Vec<crate::domain::providers::ProviderConfig>,
    /// The per-provider `[[proxies]]` catalog; absent = direct egress.
    #[serde(default)]
    pub proxies: Vec<crate::domain::proxy_config::ProxyConfig>,
    /// Per-profile overrides of the shipped model profiles; no run dials a profile.
    ///
    /// TOML shape: `[[model_profiles.profiles]]` entries with `id` plus the
    /// fields to patch (`dim`, `matryoshka`, `context`, `chars_per_token`, …).
    /// An override only ever patches a shipped profile: a new model is a
    /// repo-side change, never an invented number in a config file. Absent
    /// section = the repo's verified defaults, unchanged.
    #[serde(default)]
    pub model_profiles: crate::domain::model_profile::ModelProfilesConfig,
}

/// Why a configuration file could not be used (#1659).
///
/// Every variant carries the offending path (InvalidTenantId carries the rejected reason instead). That is
/// not decoration: the defect this type exists to close is a run that used defaults for a file the operator
/// believed was applied, so a message that omits the path is the same bug in a different costume. Messages
/// are user-facing and therefore in English, as are the `tracing` events that accompany them.
// Explicit `#[path]`: a bare `mod X;` here resolves against `cli/config/`, not `cli/`.
#[path = "config_error.rs"]
mod config_error;

// Same `#[path]`: the warn-and-name report of the dropped keys (#3129).
#[path = "config_report.rs"]
mod config_report;

pub use config_error::ConfigLoadError;

impl ConfigDefaults {
    /// Load configuration from an EXPLICIT `WEBFANG_CONFIG` override,
    /// failing instead of degrading (#1659).
    ///
    /// An override is a statement of intent, so nothing about it is
    /// best-effort:
    ///
    /// - It must be **absolute**: a relative path would resolve against
    ///   whatever working directory the process inherited.
    /// - It must **exist**. A typo must fail, not read as "use defaults".
    /// - It must **parse**. The operator named this file; ignoring its
    ///   contents is the silent degradation this variant exists to forbid.
    ///
    /// # Errors
    /// [`ConfigLoadError::NotAbsolute`] for a relative path;
    /// [`ConfigLoadError::NotFound`] when nothing is there;
    /// [`ConfigLoadError::Io`] when it exists but cannot be read;
    /// [`ConfigLoadError::Malformed`] when the TOML document cannot be deserialized.
    pub fn load_explicit(path: &Path) -> Result<Self, ConfigLoadError> {
        if !path.is_absolute() {
            return Err(ConfigLoadError::NotAbsolute {
                path: path.display().to_string(),
            });
        }
        Self::read_and_parse(path)
    }

    /// Read and parse, classifying every failure.
    ///
    /// The single core every policy delegates to: the platform-default rule
    /// (`load_platform_default`) degrades only a missing file, and
    /// [`Self::load_explicit`] decides that none may. Keeping the
    /// classification here is what stops the two from disagreeing about what
    /// counts as "the file is not there".
    fn read_and_parse(path: &Path) -> Result<Self, ConfigLoadError> {
        let content = std::fs::read_to_string(path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                ConfigLoadError::NotFound {
                    path: path.display().to_string(),
                }
            } else {
                // Includes invalid UTF-8 (`InvalidData`): `read_to_string`
                // rejects it before any TOML is seen, and the operator still
                // needs to hear about it.
                ConfigLoadError::Io {
                    path: path.display().to_string(),
                    source,
                }
            }
        })?;
        toml::from_str(&content)
            .map_err(|source| ConfigLoadError::Malformed {
                path: path.display().to_string(),
                source,
            })
            // Every loader shares this core, so every one of them names the
            // keys the permissive surfaces silently dropped (#3129 axis 2).
            // The report never rejects — see the module's own docs.
            .inspect(|_| config_report::warn_ignored_keys(path, &content))
    }
}

/// Resolve the webfang config file path.
///
/// This resolves a PATH only — whether that path must exist is the caller's
/// policy. The run goes through [`load_config_defaults`], which requires an
/// explicit override to be absolute and present and refuses a found-but-
/// unusable file however it was found (#3129). Reach for this function
/// directly only when neither rule applies.
///
/// Shared by the CLI and MCP composition roots so both read the same
/// `[[providers]]` declarations (#1462): the daemon owns no argv, and only
/// this file can carry its embedding-slot selection. The base comes from
/// the single platform-paths helper (XP-F-05, #1608): `dirs::config_dir()`
/// — XDG on Linux (unchanged behavior), %APPDATA% on Windows,
/// ~/Library/Application Support on macOS. The `.` fallback keeps this
/// site's previous fail-soft behavior when no user home exists.
///
/// One explicit override is honored ahead of that base. It is not redundant
/// with the `XDG_CONFIG_HOME` support above, which has two gaps it does not
/// close: it only applies when the variable is ABSOLUTE, and it names a
/// DIRECTORY while this names the file itself — so a test or user can point at
/// a `config.toml` that is not in the `webfang/` subdirectory, which is what
/// the budget tests need (#1631).
#[must_use]
pub fn resolve_config_path() -> PathBuf {
    explicit_config_path().unwrap_or_else(default_config_path)
}

/// The explicit `WEBFANG_CONFIG` override, when one is set.
///
/// An **empty** value counts as unset, so a script that exports the variable
/// before it has a value falls through to the platform lookup instead of
/// failing (#1651).
fn explicit_config_path() -> Option<PathBuf> {
    std::env::var_os("WEBFANG_CONFIG")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

/// The platform-default config path: `<config base>/webfang/config.toml`.
fn default_config_path() -> PathBuf {
    // S17: tenant-scoped when `WEBFANG_TENANT_ID` is set; an explicit
    // `WEBFANG_CONFIG` still wins, because `explicit_config_path()` is
    // consulted before this default everywhere.
    crate::domain::paths::default_config_path()
}

/// Validate the ambient tenant-or-run identifier before any path is resolved.
fn validate_tenant_scope() -> Result<(), ConfigLoadError> {
    crate::domain::paths::TenantScope::from_env()
        .map(|_| ())
        .map_err(|error| ConfigLoadError::InvalidTenantId {
            reason: error.to_string(),
        })
}

/// Load the configuration the CLI runs with, enforcing the override contract.
///
/// This is the CLI's single entry point for configuration, and it owns the
/// asymmetry between the two sources:
///
/// - **Platform default** → the platform-default policy (see
///   `load_platform_default`): a missing file is the normal state of a fresh
///   install, so it degrades silently; a file that exists but cannot be read
///   or parsed stops the run (#3129) — the same verdict an explicit override
///   already gets.
/// - **Explicit `WEBFANG_CONFIG`** → [`ConfigDefaults::load_explicit`]. The
///   operator named that file, so a typo, a relative path, or an unreadable
///   file stops the run instead of quietly running with defaults.
///
/// The degrading loader this function used to delegate to is gone (#3129):
/// the caller re-check found no live consumer of warn-and-degrade, and a
/// config the daemon cannot parse has no honest server behind it. The
/// diagnostics and the run's reload sites share this policy through
/// [`load_config_defaults_or_diag`] and [`load_run_defaults_or_exit`].
pub fn load_config_defaults() -> Result<ConfigDefaults, ConfigLoadError> {
    validate_tenant_scope()?;
    match explicit_config_path() {
        Some(path) => ConfigDefaults::load_explicit(&path),
        None => load_platform_default(&default_config_path()),
    }
}

/// The platform-default policy, shared verbatim by the run and the
/// diagnostics: a file that exists but cannot be read or parsed is an error
/// (#3129) — the operator's settings were never applied, and silence about
/// that is the defect — while only a MISSING file degrades, because no file
/// is a fresh install, not a defect.
fn load_platform_default(path: &Path) -> Result<ConfigDefaults, ConfigLoadError> {
    match ConfigDefaults::read_and_parse(path) {
        Ok(config) => Ok(config),
        Err(ConfigLoadError::NotFound { .. }) => Ok(ConfigDefaults::default()),
        Err(e) => Err(e),
    }
}

/// Load the configuration a DIAGNOSTIC renders, refusing to degrade.
///
/// Sister of [`load_config_defaults`] for `doctor` / `show`: the SAME
/// override asymmetry, the SAME platform-default policy (the run may no
/// longer proceed on defaults for an unusable config either, #3129). A
/// diagnostic may never degrade on one: a tool whose whole job is to describe
/// the config, handed a degraded `Self::default()`, describes a config that
/// does not exist — it prints "There is no provider in the configuration
/// file" about a file the operator filled with providers. The error is
/// therefore RETURNED, never logged.
///
/// `config_path` is the path the caller resolved ([`resolve_config_path`]).
/// When it is the explicit `WEBFANG_CONFIG` override the policy is
/// [`ConfigDefaults::load_explicit`] — fail-closed on everything, exactly
/// like the run. Otherwise it is the platform default, where ONLY
/// [`ConfigLoadError::NotFound`] degrades to [`ConfigDefaults::default`]:
/// a fresh install legitimately has no file yet, and "no provider configured"
/// is the correct diagnosis for it. Every other failure —
/// unreadable, invalid UTF-8, malformed TOML — is an `Err` the caller
/// renders.
///
/// # Errors
///
/// [`ConfigLoadError`] verbatim from [`ConfigDefaults::load_explicit`] or
/// from the same read-and-parse core both loaders share; nothing is logged
/// (see above).
pub fn load_config_defaults_or_diag(config_path: &Path) -> Result<ConfigDefaults, ConfigLoadError> {
    validate_tenant_scope()?;
    match explicit_config_path() {
        // Identical to the override the caller resolved — this arm is what
        // keeps an explicit `WEBFANG_CONFIG` fail-closed (#1659) for
        // diagnostics too.
        Some(explicit) if explicit == config_path => ConfigDefaults::load_explicit(config_path),
        // Platform default: only a missing file may degrade (#3129 policy).
        _ => load_platform_default(config_path),
    }
}

/// Load the diagnostic config, mapping a load failure to the exit the run
/// uses for the identical failure.
///
/// Shared contract for the `doctor` / `show` prologues (and any future
/// diagnostic): the [`Ok`] value is the [`ConfigDefaults`] the diagnostic
/// renders, and the [`Err`] is [`CliExit::ConfigError`] carrying the exact
/// rendering the run uses for the identical failure (`main.rs`:
/// `Err(e) => CliExit::ConfigError(e.to_string())`), so the diagnostic and
/// the run can never disagree on the message. Behavior-identical to the
/// inline match this replaces in both callers.
pub fn load_diagnostic_defaults_or_exit(config_path: &Path) -> Result<ConfigDefaults, CliExit> {
    match load_config_defaults_or_diag(config_path) {
        Ok(defaults) => Ok(defaults),
        // The exact rendering the run uses for the identical failure — kept
        // here once so the two diagnostics cannot drift apart.
        Err(e) => Err(CliExit::ConfigError(e.to_string())),
    }
}

/// Load the configuration the CLI runs with, mapping a load failure to the
/// exit the run reports.
///
/// Sister of [`load_diagnostic_defaults_or_exit`] for the RUN path and its
/// reload sites (the completion provider, the `[[proxies]]` catalog, the
/// embedding resolvers): the [`Ok`] value is the [`ConfigDefaults`] the run
/// uses, and the [`Err`] is [`CliExit::ConfigError`] carrying the same
/// rendering, so startup and the reloads can never disagree about an
/// unusable file (#3129).
pub fn load_run_defaults_or_exit() -> Result<ConfigDefaults, CliExit> {
    load_config_defaults().map_err(|e| CliExit::ConfigError(e.to_string()))
}

/// Check if NO_COLOR env var is set (any non-empty value).
pub fn is_no_color() -> bool {
    std::env::var("NO_COLOR")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

/// Whether ANSI styling should be emitted on the console stream.
///
/// Pure decision ([`crate::domain::console::ansi_enabled`]): ANSI only on an
/// interactive terminal, unless NO_COLOR / `--no-color` opted out (XP-K-04).
#[must_use]
pub fn ansi_enabled(is_terminal: bool, no_color: bool) -> bool {
    crate::domain::console::ansi_enabled(is_terminal, no_color)
}

/// Whether emoji should be emitted in output.
pub fn should_emit_emoji() -> bool {
    !is_no_color()
}

/// Initialize logging with configurable level, routing ALL output to stderr.
///
/// # Errors
///
/// Returns [`CliError::ConfigFile`] when the tracing subscriber cannot be
/// installed (e.g. a global subscriber already exists in this process).
pub fn init_logging(level: &str) -> Result<(), CliError> {
    init_logging_dual(level, false, is_no_color(), None)
}

/// Dual-mode logging: forces stderr, supports quiet mode and NO_COLOR.
///
/// # Arguments
///
/// * `level` - Log level: "error", "warn", "info", "debug", "trace"
/// * `quiet` - If true, only warn+level output is shown
/// * `no_color` - If true, ANSI colors are disabled
/// * `file_trace_layer` - Optional file trace layer for JSONL output
///
/// # Errors
///
/// Returns [`CliError::ConfigFile`] when the tracing subscriber cannot be
/// installed: the run would proceed without its requested log output, so the
/// failure must abort the caller instead of being swallowed (issue #1814,
/// fail closed). It fails legitimately in test processes that already hold a
/// global subscriber.
pub fn init_logging_dual(
    level: &str,
    quiet: bool,
    no_color: bool,
    file_trace_layer: Option<crate::infrastructure::observability::FileTraceLayer>,
) -> Result<(), CliError> {
    use tracing_subscriber::{fmt, prelude::*, EnvFilter};

    // Per-layer filters (#489): the console filter respects the user's
    // verbosity choice, while the file trace layer ALWAYS runs at TRACE
    // level so `--trace-file` captures everything independently of `-v`/`-vv`.
    let console_filter = if quiet {
        EnvFilter::new("webfang=warn,tokio=warn,reqwest=warn")
    } else {
        EnvFilter::new(format!("webfang={level},tokio=warn,reqwest=warn"))
    };
    let trace_filter = EnvFilter::new("webfang=trace,tokio=warn,reqwest=warn");

    // XP-K-04 (#1608): ANSI only on an interactive terminal — redirected
    // stderr (files, pipes, CI logs, legacy conhost) gets clean text.
    let ansi = crate::domain::console::ansi_enabled(std::io::stderr().is_terminal(), no_color);

    let fmt_layer = fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(ansi)
        .with_target(true)
        .pretty()
        .with_filter(console_filter);

    tracing_subscriber::registry()
        .with(file_trace_layer.with_filter(trace_filter))
        .with(fmt_layer)
        .try_init()
        .map_err(|e| CliError::ConfigFile {
            msg: format!("could not install the logging subscriber: {e}"),
            suggestion:
                "verify that this process does not already have a global tracing subscriber installed before invoking webfang"
                    .to_string(),
        })
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
