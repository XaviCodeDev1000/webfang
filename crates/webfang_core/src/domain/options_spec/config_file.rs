//! Config-file surface derived from the options spec (#3130).
//!
//! The TOML root document used to be hand-written in parallel with the
//! spec (`ConfigDefaults` fields in `cli/config.rs` plus the root-key
//! allowlist in `cli/config_report.rs`), so the two surfaces drifted:
//! `adaptive_selectors` had a spec and a flag but no config key (#3432).
//!
//! This module is the one registry of which spec entries the config file
//! backs. Every spec-backed binding names its [`OptionSpec`] directly, so
//! the key, the kind, the default and the bounds have exactly one home;
//! the config report derives its root allowlist from
//! [`CONFIG_FILE_BINDINGS`] instead of restating the keys, and the parity
//! tests in `options_spec_tests` pin the registry against the spec groups.
//!
//! Bindings with `spec: None` are deliberately config-only or deferred:
//!
//! - `concurrency` / `rate_limit_burst`: spec-deferred fields (custom
//!   parsers that cannot be expressed as a plain spec entry — see the
//!   `crawler` group docs). Their TOML keys exist and are staged, but no
//!   spec entry carries them yet.
//! - `log_level`: has no CLI flag; it is read straight from
//!   `ConfigDefaults` by the binary's logging resolver.
//! - `providers` / `proxies` / `model_profiles`: structural sections
//!   (arrays/tables), not scalar options.
//!
//! The one key whose TOML name differs from its spec id is `vault_path`
//! (spec id `vault`), preserved for config-file compatibility.

use super::OptionSpec;

/// One config-file root key and, when the option has a spec entry, that
/// entry. `spec: None` marks the deliberately config-only/deferred keys
/// listed in the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigFileBinding {
    /// TOML root key as written in `config.toml`.
    pub key: &'static str,
    /// The spec entry backing this key, if one exists.
    pub spec: Option<&'static OptionSpec>,
}

const fn spec(key: &'static str, spec: &'static OptionSpec) -> ConfigFileBinding {
    ConfigFileBinding {
        key,
        spec: Some(spec),
    }
}

const fn config_only(key: &'static str) -> ConfigFileBinding {
    ConfigFileBinding { key, spec: None }
}

/// Every root key the config file models, in `ConfigDefaults` field order.
/// Spec-backed entries reference their [`OptionSpec`] — adding an option to
/// the config surface means adding its spec here, and the report plus the
/// parity tests follow from this list.
pub const CONFIG_FILE_BINDINGS: &[ConfigFileBinding] = &[
    spec("format", &super::export::FORMAT),
    spec("export_format", &super::export::EXPORT_FORMAT),
    config_only("concurrency"),
    spec("selector", &super::crawler::SELECTOR),
    spec("max_pages", &super::crawler::MAX_PAGES),
    spec("delay_ms", &super::crawler::DELAY_MS),
    spec("jitter_ms", &super::crawler::JITTER_MS),
    config_only("log_level"),
    spec("use_sitemap", &super::crawler::USE_SITEMAP),
    spec("sitemap_depth", &super::crawler::SITEMAP_DEPTH),
    spec("obsidian_wiki_links", &super::obsidian::OBSIDIAN_WIKI_LINKS),
    spec("obsidian_tags", &super::obsidian::OBSIDIAN_TAGS),
    spec(
        "obsidian_relative_assets",
        &super::obsidian::OBSIDIAN_RELATIVE_ASSETS,
    ),
    // Key exception (see module docs): TOML `vault_path`, spec id `vault`.
    spec("vault_path", &super::obsidian::VAULT),
    spec("ignore_waf", &super::crawler::IGNORE_WAF),
    config_only("rate_limit_burst"),
    spec("cookie_jar_scope", &super::crawler::COOKIE_JAR_SCOPE),
    // #3432: backed by the same spec entry as `--adaptive-selectors`, so
    // the flag and the config key can never again exist independently.
    spec("adaptive_selectors", &super::crawler::ADAPTIVE_SELECTORS),
    config_only("providers"),
    config_only("proxies"),
    config_only("model_profiles"),
];

/// The root keys of the config file, derived from
/// [`CONFIG_FILE_BINDINGS`] — the allowlist the ignored-key report diffs
/// against, stated once here instead of in the report module.
#[must_use]
pub fn root_keys() -> Vec<&'static str> {
    CONFIG_FILE_BINDINGS
        .iter()
        .map(|binding| binding.key)
        .collect()
}

/// Whether `key` is a modeled config-file root key.
#[must_use]
pub fn is_config_file_key(key: &str) -> bool {
    CONFIG_FILE_BINDINGS
        .iter()
        .any(|binding| binding.key == key)
}
