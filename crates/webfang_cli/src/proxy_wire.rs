//! `[[proxies]]` catalog loading for the binary. `ProxyRegistry::try_new`
//! answers a malformed catalog or an unusable config file with exit 78 —
//! never a silent partial list, #3129.

use webfang_core::cli::config::{load_run_defaults_or_exit, ConfigDefaults};
use webfang_core::cli::error::CliExit;
use webfang_core::domain::providers::ProviderConfig;
use webfang_core::domain::proxy_config::ProxyRegistry;
use webfang_core::infrastructure::llm::provider::OpenAiCompatibleProvider;

/// Load the catalog. Duplicate ids are a startup config error, and so is a
/// config file that exists but cannot be loaded: the catalog would otherwise
/// come back EMPTY and the provider would fail with a misleading
/// `UnknownProxyReference` for an id the file did declare (#3129).
///
/// # Errors
///
/// [`CliExit::ConfigError`] when two entries share an id or the config file
/// the catalog was declared in cannot be loaded.
pub(super) fn load_proxy_registry() -> Result<ProxyRegistry, CliExit> {
    let providers_cfg = load_run_defaults_or_exit()?;
    ProxyRegistry::try_new(providers_cfg.proxies).map_err(|e| CliExit::ConfigError(e.to_string()))
}

/// Resolve the `[[proxies]]` catalog and build the completion provider from
/// one already-resolved `ProviderConfig` (the binary's production path).
///
/// # Errors
///
/// A duplicate proxy id or any provider initialization failure, as exit 78.
pub(super) fn build_completion_provider(
    cfg: &ConfigDefaults,
    provider_cfg: &ProviderConfig,
) -> Result<OpenAiCompatibleProvider, CliExit> {
    let registry = ProxyRegistry::try_new(cfg.proxies.clone())
        .map_err(|e| CliExit::ConfigError(e.to_string()))?;
    OpenAiCompatibleProvider::new_with_registry(provider_cfg.clone(), &registry)
        .map_err(|e| CliExit::ConfigError(format!("provider LLM: {e}")))
}
