//! Normalization stages: config file merge.

use std::path::PathBuf;

use crate::cli::config::ConfigDefaults;
use crate::domain::config_value::ConfigSource;
use crate::domain::options_spec::crawler::MAX_PAGES;
use crate::domain::options_spec::BoundError;
use crate::{CliExit, ConcurrencyConfig};

use super::defaults::{export_format_from_token, output_format_from_token};
use super::field_book::FieldBook;
use tracing::instrument;

use super::normalization::try_write;

#[instrument(skip_all, fields(fields_written))]
pub(super) fn stage_config_file(
    book: &mut FieldBook,
    config: &ConfigDefaults,
) -> Result<usize, CliExit> {
    let mut n = 0;
    n += stage_config_file_crawl(book, config)?;
    n += stage_config_file_output(book, config)?;
    n += stage_config_file_obsidian(book, config);
    Ok(n)
}

/// Stage the config-file `max_pages` through its spec cap. The `MAX_PAGES`
/// upper bound is the single truth for every front door: argv/env reach it
/// through `OptionSpec::parse_uint` and MCP through
/// `OptionSpec::check_bound`, so the config-file route enforces it here
/// too. An over-cap TOML value fails loud (exit 78) instead of staging a
/// page budget the other deliveries would have rejected. The lower bound
/// deliberately falls through: `max_pages == 0` keeps the long-standing
/// `validate_stage` rejection (and its exact message) on every channel, so
/// gate parity across deliveries is unchanged. Returns whether the
/// rank-guarded write landed.
fn stage_config_file_max_pages(
    book: &mut FieldBook,
    config: &ConfigDefaults,
) -> Result<bool, CliExit> {
    let Some(v) = config.max_pages else {
        return Ok(false);
    };
    if let Err(bound @ BoundError::MaxViolated { .. }) =
        MAX_PAGES.check_bound(u64::try_from(v).unwrap_or(u64::MAX))
    {
        return Err(CliExit::ConfigError(format!(
            "invalid max_pages '{v}': {bound}"
        )));
    }
    Ok(try_write(
        &mut book.max_pages,
        v,
        ConfigSource::ConfigFile,
        "max_pages",
    ))
}

fn stage_config_file_crawl(
    book: &mut FieldBook,
    config: &ConfigDefaults,
) -> Result<usize, CliExit> {
    let mut n = 0;
    if stage_config_file_max_pages(book, config)? {
        n += 1;
    }
    if let Some(v) = config.delay_ms {
        if try_write(&mut book.delay_ms, v, ConfigSource::ConfigFile, "delay_ms") {
            n += 1;
        }
    }
    // #3161: the file route. The value arrived already parsed — through
    // `JarScope::FromStr`, which is what makes an invalid one a load failure
    // instead of a default — so the stage only ranks it.
    if let Some(scope) = config.cookie_jar_scope {
        if try_write(
            &mut book.cookie_jar_scope,
            scope,
            ConfigSource::ConfigFile,
            "cookie_jar_scope",
        ) {
            n += 1;
        }
    }
    if let Some(v) = config.jitter_ms {
        if try_write(
            &mut book.jitter_ms,
            v,
            ConfigSource::ConfigFile,
            "jitter_ms",
        ) {
            n += 1;
        }
    }
    if let Some(ref s) = config.selector {
        if try_write(
            &mut book.selector,
            s.clone(),
            ConfigSource::ConfigFile,
            "selector",
        ) {
            n += 1;
        }
    }
    if let Some(v) = config.use_sitemap {
        if try_write(
            &mut book.use_sitemap,
            v,
            ConfigSource::ConfigFile,
            "use_sitemap",
        ) {
            n += 1;
        }
    }
    if let Some(v) = config.sitemap_depth {
        if try_write(
            &mut book.sitemap_depth,
            v,
            ConfigSource::ConfigFile,
            "sitemap_depth",
        ) {
            n += 1;
        }
    }
    // #3432: TOML delivery of `--adaptive-selectors`, staged at
    // ConfigFile rank like every other spec-backed key (the binding is
    // derived from the ADAPTIVE_SELECTORS spec entry).
    if let Some(v) = config.adaptive_selectors {
        if try_write(
            &mut book.adaptive_selectors,
            v,
            ConfigSource::ConfigFile,
            "adaptive_selectors",
        ) {
            n += 1;
        }
    }
    if let Some(v) = config.ignore_waf {
        if try_write(
            &mut book.ignore_waf,
            v,
            ConfigSource::ConfigFile,
            "ignore_waf",
        ) {
            n += 1;
        }
    }
    // concurrency via string tag (mirrors apply_config_defaults)
    if let Some(ref c) = config.concurrency {
        let target = ConcurrencyConfig::from(c.as_str());
        // enact rank guard even when target equals default 'auto'
        if try_write(
            &mut book.concurrency,
            target,
            ConfigSource::ConfigFile,
            "concurrency",
        ) {
            n += 1;
        }
    }
    Ok(n)
}

fn stage_config_file_output(
    book: &mut FieldBook,
    config: &ConfigDefaults,
) -> Result<usize, CliExit> {
    let mut n = 0;
    if let Some(ref fmt) = config.format {
        let target = output_format_from_token(fmt, "format")?;
        if try_write(&mut book.format, target, ConfigSource::ConfigFile, "format") {
            n += 1;
        }
    }
    if let Some(ref fmt) = config.export_format {
        let target = export_format_from_token(fmt, "export_format")?;
        if try_write(
            &mut book.export_format,
            target,
            ConfigSource::ConfigFile,
            "export_format",
        ) {
            n += 1;
        }
    }
    Ok(n)
}

fn stage_config_file_obsidian(book: &mut FieldBook, config: &ConfigDefaults) -> usize {
    let mut n = 0;
    if let Some(v) = config.obsidian_wiki_links {
        if try_write(
            &mut book.obsidian_wiki_links,
            v,
            ConfigSource::ConfigFile,
            "obsidian_wiki_links",
        ) {
            n += 1;
        }
    }
    if let Some(v) = config.obsidian_relative_assets {
        if try_write(
            &mut book.obsidian_relative_assets,
            v,
            ConfigSource::ConfigFile,
            "obsidian_relative_assets",
        ) {
            n += 1;
        }
    }
    if let Some(ref vault) = config.vault_path {
        if try_write(
            &mut book.vault,
            Some(PathBuf::from(vault)),
            ConfigSource::ConfigFile,
            "vault",
        ) {
            n += 1;
        }
    }
    // Rank-guarded by `try_write` alone: at this fixed pipeline position the
    // slot can only be `Default`-sourced, so value-emptiness must not gate
    // the write (spec R2 forbids value-equality merge logic).
    if let Some(ref tags_str) = config.obsidian_tags {
        let parsed: Vec<String> = tags_str
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        if try_write(
            &mut book.obsidian_tags,
            parsed,
            ConfigSource::ConfigFile,
            "obsidian_tags",
        ) {
            n += 1;
        }
    }
    n
}
