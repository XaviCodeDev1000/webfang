//! Default seeding for the normalization pipeline (#3566 phase 2).
//!
//! Every spec-backed seed derives from its `OptionSpec` default through
//! the strict `require_*` accessors: a seed that cannot resolve against
//! the spec fails loud with [`CliExit::ConfigError`] (exit 78) naming the
//! field and the conflicting values — never a panic, never an invented
//! default. Fields with no spec default are seeded explicitly at the
//! call site, each with its reason, instead of hiding behind a fallback.

use std::path::PathBuf;

use tracing::instrument;

use crate::domain::budget::BudgetOverrides;
use crate::domain::config_value::{ConfigSource, ConfigValue};
use crate::domain::options_spec::{crawler, export, obsidian, OptionSpec};
use crate::{CliExit, ConcurrencyConfig, ExportFormat, OutputFormat};

use super::field_book::FieldBook;

/// Map a domain spec error to the pipeline's configuration error.
fn spec_error<T>(
    result: Result<T, crate::domain::options_spec::OptionSpecError>,
) -> Result<T, CliExit> {
    result.map_err(|e| CliExit::ConfigError(e.to_string()))
}

/// The spec's declared unsigned-integer default, or a loud config error.
pub(super) fn require_u64(spec: &OptionSpec) -> Result<u64, CliExit> {
    spec_error(spec.require_uint())
}

/// The spec's declared default narrowed to `usize`, failing loud on
/// overflow instead of truncating or substituting a fallback.
pub(super) fn require_usize(spec: &OptionSpec) -> Result<usize, CliExit> {
    let value = require_u64(spec)?;
    usize::try_from(value).map_err(|_| {
        CliExit::ConfigError(format!(
            "option `{}` default {value} does not fit in usize",
            spec.id
        ))
    })
}

/// The spec's declared default narrowed to `u8`, failing loud on
/// overflow instead of truncating or substituting a fallback.
pub(super) fn require_u8(spec: &OptionSpec) -> Result<u8, CliExit> {
    let value = require_u64(spec)?;
    u8::try_from(value).map_err(|_| {
        CliExit::ConfigError(format!(
            "option `{}` default {value} does not fit in u8",
            spec.id
        ))
    })
}

/// The spec's declared boolean default, or a loud config error.
pub(super) fn require_bool(spec: &OptionSpec) -> Result<bool, CliExit> {
    spec_error(spec.require_bool())
}

/// The spec's declared string default, or a loud config error.
pub(super) fn require_str(spec: &OptionSpec) -> Result<&'static str, CliExit> {
    spec_error(spec.require_str())
}

/// Parse an [`OutputFormat`] token strictly: an unknown token is a
/// configuration error naming the field and the token, never a wildcard
/// default. Shared by the seed stage and the config-file stage so both
/// wire deliveries accept and reject exactly the same tokens.
pub(super) fn output_format_from_token(token: &str, field: &str) -> Result<OutputFormat, CliExit> {
    match token.to_lowercase().as_str() {
        "markdown" => Ok(OutputFormat::Markdown),
        "json" => Ok(OutputFormat::Json),
        "text" => Ok(OutputFormat::Text),
        _ => {
            let valid = export::FORMAT.enum_variants().map_or_else(
                || "markdown, json, text".to_string(),
                |variants| variants.join(", "),
            );
            Err(CliExit::ConfigError(format!(
                "invalid {field} '{token}': expected one of {valid}"
            )))
        },
    }
}

/// Parse an [`ExportFormat`] token strictly through the domain parser: an
/// unknown token is a configuration error naming the field and the token,
/// never a wildcard default. Shared by the seed stage and the config-file
/// stage.
pub(super) fn export_format_from_token(token: &str, field: &str) -> Result<ExportFormat, CliExit> {
    ExportFormat::parse_str(token)
        .map_err(|e| CliExit::ConfigError(format!("invalid {field} '{token}': {e}")))
}

/// Seed the book at `Default` rank from the options spec (#3566).
///
/// Every spec-backed field reads its default from its `OptionSpec`
/// entry through the strict accessors above, so the spec is the single
/// source of truth and a broken entry fails loud instead of seeding a
/// restated literal. Fields without a usable spec default keep an
/// explicit seed, each with its reason:
///
/// - `use_sitemap`: the spec declares no default because clap's implicit
///   `SetTrue` default is not introspectable; the effective default is
///   `false`.
/// - `sitemap_url` / `obsidian_tags` / `vault`: absent by definition;
///   the empty seed (`None` / no tags) is the value itself, not a
///   fallback.
/// - `concurrency`: spec-deferred (custom `ConcurrencyConfig` parser);
///   `ConcurrencyConfig::default()` is the seed.
/// - `budget_overrides`: no spec entry; `BudgetOverrides::default()`.
///
/// `sitemap_depth` derives from its spec entry like every other field
/// (decision D1): the spec's `3` is the single truth.
///
/// # Errors
///
/// Returns [`CliExit::ConfigError`] (exit 78) naming the field and the
/// conflicting values when a spec-backed default cannot resolve.
#[instrument(skip_all, fields(fields_written))]
pub(super) fn stage_defaults() -> Result<FieldBook, CliExit> {
    let cookie_jar_token = require_str(&crawler::COOKIE_JAR_SCOPE)?;
    let cookie_jar_scope = cookie_jar_token
        .parse::<crate::domain::JarScope>()
        .map_err(|e| CliExit::ConfigError(format!("cookie_jar_scope: {e}")))?;
    Ok(FieldBook {
        max_pages: ConfigValue::new(require_usize(&crawler::MAX_PAGES)?, ConfigSource::Default),
        max_depth: ConfigValue::new(require_u8(&crawler::MAX_DEPTH)?, ConfigSource::Default),
        sitemap_depth: ConfigValue::new(
            require_u8(&crawler::SITEMAP_DEPTH)?,
            ConfigSource::Default,
        ),
        sitemap_url: ConfigValue::new(None, ConfigSource::Default),
        use_sitemap: ConfigValue::new(false, ConfigSource::Default),
        selector: ConfigValue::new(
            require_str(&crawler::SELECTOR)?.to_string(),
            ConfigSource::Default,
        ),
        delay_ms: ConfigValue::new(require_u64(&crawler::DELAY_MS)?, ConfigSource::Default),
        jitter_ms: ConfigValue::new(require_u64(&crawler::JITTER_MS)?, ConfigSource::Default),
        timeout_secs: ConfigValue::new(require_u64(&crawler::TIMEOUT_SECS)?, ConfigSource::Default),
        concurrency: ConfigValue::new(ConcurrencyConfig::default(), ConfigSource::Default),
        output: ConfigValue::new(
            PathBuf::from(require_str(&export::OUTPUT)?),
            ConfigSource::Default,
        ),
        format: ConfigValue::new(
            output_format_from_token(require_str(&export::FORMAT)?, "format")?,
            ConfigSource::Default,
        ),
        export_format: ConfigValue::new(
            export_format_from_token(require_str(&export::EXPORT_FORMAT)?, "export_format")?,
            ConfigSource::Default,
        ),
        obsidian_tags: ConfigValue::new(Vec::new(), ConfigSource::Default),
        obsidian_wiki_links: ConfigValue::new(
            require_bool(&obsidian::OBSIDIAN_WIKI_LINKS)?,
            ConfigSource::Default,
        ),
        obsidian_relative_assets: ConfigValue::new(
            require_bool(&obsidian::OBSIDIAN_RELATIVE_ASSETS)?,
            ConfigSource::Default,
        ),
        obsidian_rich_metadata: ConfigValue::new(
            require_bool(&obsidian::OBSIDIAN_RICH_METADATA)?,
            ConfigSource::Default,
        ),
        vault: ConfigValue::new(None, ConfigSource::Default),
        quick_save: ConfigValue::new(require_bool(&obsidian::QUICK_SAVE)?, ConfigSource::Default),
        ignore_waf: ConfigValue::new(require_bool(&crawler::IGNORE_WAF)?, ConfigSource::Default),
        cookie_jar_scope: ConfigValue::new(cookie_jar_scope, ConfigSource::Default),
        adaptive_selectors: ConfigValue::new(
            require_bool(&crawler::ADAPTIVE_SELECTORS)?,
            ConfigSource::Default,
        ),
        budget_overrides: ConfigValue::new(BudgetOverrides::default(), ConfigSource::Default),
    })
}
