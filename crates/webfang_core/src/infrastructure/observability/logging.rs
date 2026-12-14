//! JSON Logging Initialization Module
//!
//! Provides JSON-formatted logging with file rotation for production use.
//! Uses tracing-subscriber with json feature.
//!
//! Also provides async logging via AsyncLogWriter for non-blocking writes.

use std::io::IsTerminal as _;
use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::error::{Result as ScraperResult, ScraperError};

/// Guard for JSON logging - ensures flush on drop (RAII)
///
/// Dropping this guard ensures all pending log writes are flushed
/// to the file before the application exits.
pub struct LogGuard {
    _guard: Option<WorkerGuard>,
}

impl LogGuard {
    /// Create a no-op guard (when not logging to file)
    fn no_op() -> Self {
        Self { _guard: None }
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        // WorkerGuard automatically flushes on drop
        // If Some(_), logs are flushed. If None, no-op.
    }
}

/// Log format enum for CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFormat {
    /// Human-readable text format (default)
    #[default]
    Text,
    /// JSON format for machine parsing
    Json,
}

impl std::str::FromStr for LogFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "text" => Ok(Self::Text),
            _ => Err(format!("Invalid log format: {s}. Valid: text, json")),
        }
    }
}

impl std::fmt::Display for LogFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::Text => "text",
                Self::Json => "json",
            }
        )
    }
}

/// Initialize JSON logging with file rotation.
///
/// # Arguments
///
/// * `level` - Log level: "error", "warn", "info", "debug", "trace"
/// * `log_dir` - Optional directory for log files. If None, logs to stderr only.
/// * `app_name` - Application name for log file naming (default: "webfang")
///
/// # Returns
///
/// `Ok(LogGuard)` on success - keep this guard alive until program exit.
/// The guard ensures all logs are flushed when dropped.
///
/// # Example
///
/// ```rust,ignore
/// fn main() {
///     let _guard = init_json_logging("info", Some("/var/log"), "myapp").unwrap();
///     // ... application runs ...
///     // Logs are flushed when _guard is dropped at end of main
/// }
/// ```
pub fn init_json_logging(
    level: &str,
    log_dir: Option<&Path>,
    app_name: &str,
) -> ScraperResult<LogGuard> {
    init_json_logging_dual(level, false, false, log_dir, app_name)
}

/// Extended JSON logging with quiet mode and no-color support.
///
/// # Arguments
///
/// * `level` - Log level
/// * `quiet` - If true, only warn+ output
/// * `no_color` - If true, disable ANSI colors
/// * `log_dir` - Optional directory for log files
/// * `app_name` - Application name for log file naming
///
/// # Errors
///
/// Returns [`ScraperError::Config`] when the tracing subscriber cannot be
/// installed (e.g. a global subscriber already exists in this process): the
/// process would run without the requested log output, so the failure must
/// surface instead of being swallowed (issue #1814, fail closed).
pub fn init_json_logging_dual(
    level: &str,
    quiet: bool,
    no_color: bool,
    log_dir: Option<&Path>,
    app_name: &str,
) -> ScraperResult<LogGuard> {
    let filter = if quiet {
        EnvFilter::new("webfang=warn,tokio=warn,reqwest=warn")
    } else {
        EnvFilter::new(format!("webfang={level},tokio=warn,reqwest=warn"))
    };

    // Build subscriber layers
    let subscriber = tracing_subscriber::registry().with(filter);

    #[cfg(feature = "dev-tracing")]
    let subscriber = {
        use tracing_tree::HierarchicalLayer;
        subscriber.with(
            HierarchicalLayer::new(2)
                .with_targets(true)
                .with_bracketed_fields(true),
        )
    };

    // Text layer for stderr (always). XP-K-04 (#1608): ANSI only on an
    // interactive terminal — redirected stderr gets clean text.
    let text_layer = fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(crate::domain::console::ansi_enabled(
            std::io::stderr().is_terminal(),
            no_color,
        ))
        .with_target(true)
        .pretty();

    let subscriber = subscriber.with(text_layer);

    // JSON file layer if log_dir provided
    if let Some(dir) = log_dir {
        let file_appender =
            RollingFileAppender::new(Rotation::DAILY, dir, format!("{app_name}.log"));
        let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
        let log_guard = LogGuard {
            _guard: Some(guard),
        };

        let json_layer = fmt::layer()
            .with_writer(non_blocking)
            .with_ansi(false)
            .with_target(true)
            .json();

        subscriber.with(json_layer).try_init().map_err(|e| {
            ScraperError::Config(format!("failed to install the logging subscriber: {e}"))
        })?;
        Ok(log_guard)
    } else {
        subscriber.try_init().map_err(|e| {
            ScraperError::Config(format!("failed to install the logging subscriber: {e}"))
        })?;
        Ok(LogGuard::no_op())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn test_log_format_from_str() {
        assert_eq!(LogFormat::from_str("text").unwrap(), LogFormat::Text);
        assert_eq!(LogFormat::from_str("json").unwrap(), LogFormat::Json);
        assert_eq!(LogFormat::from_str("TEXT").unwrap(), LogFormat::Text);
        assert_eq!(LogFormat::from_str("JSON").unwrap(), LogFormat::Json);
    }

    #[test]
    fn test_log_format_from_str_invalid() {
        assert!(LogFormat::from_str("invalid").is_err());
    }

    #[test]
    fn test_log_format_display() {
        assert_eq!(LogFormat::Text.to_string(), "text");
        assert_eq!(LogFormat::Json.to_string(), "json");
    }

    #[test]
    fn test_init_json_logging_default() {
        // Should not panic - initializes with default settings.
        //
        // The Coverage lane runs the lib target under shared-process libtest
        // (not nextest), and
        // `init_json_logging_dual_propagates_subscriber_install_failure`
        // deliberately installs a global subscriber: alphabetically it sorts
        // first, and under parallel scheduling the install race can go either
        // way. Both outcomes are contract-correct (#1814): `Ok` on a fresh
        // process, or the typed English conflict error when a global
        // subscriber already exists. Any OTHER error is a real regression and
        // still fails this assertion.
        match init_json_logging("info", None, "test-app") {
            Ok(_guard) => {},
            Err(err) => assert!(
                err.to_string()
                    .contains("failed to install the logging subscriber"),
                "the only acceptable failure is the typed subscriber conflict, got: {err}"
            ),
        }
    }

    /// Issue #1814 (defect 1): a subscriber that cannot be installed must
    /// surface as a typed error, not be swallowed by `.ok()`.
    ///
    /// Deterministic under cargo-nextest (one process per test): the
    /// `set_global_default` below is the install that makes `try_init` fail.
    /// Under a shared-process libtest run an earlier test may have installed a
    /// global subscriber already — either way the fallible init must return
    /// `Err`, so the assertion holds in both runners.
    #[test]
    fn init_json_logging_dual_propagates_subscriber_install_failure() {
        // Arrange: a global subscriber is already installed.
        let _ = tracing::subscriber::set_global_default(tracing::subscriber::NoSubscriber::new());

        // Act
        let result = init_json_logging_dual("info", false, false, None, "subscriber-conflict");

        // Assert: a typed Config error naming the failure, in English.
        let Err(err) = result else {
            panic!("init must fail when a global subscriber is already installed");
        };
        assert!(
            err.to_string()
                .contains("failed to install the logging subscriber"),
            "error must name the subscriber failure in English, got: {err}"
        );
    }

    #[test]
    #[ignore = "tracing global subscriber may already be set in test context"]
    fn test_init_json_logging_with_temp_dir() {
        let temp_dir = std::env::temp_dir();
        // Note: tracing subscriber may already be initialized in test context
        // This test verifies the function works when called with a temp dir
        let _ = init_json_logging("info", Some(&temp_dir), "test-app");

        // Clean up log file if created
        let log_file = temp_dir.join("test-app.log");
        let _ = std::fs::remove_file(log_file);
    }
}
