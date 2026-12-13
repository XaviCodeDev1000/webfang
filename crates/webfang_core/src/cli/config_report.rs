//! Warn-and-name the configuration keys the system did not apply (#3129).
//!
//! The config file is deliberately policy-split: `[[providers]]` entries are
//! strict (`deny_unknown_fields`) so a typo there already stops the run,
//! while the ROOT document, the `[[proxies]]` catalog, the per-provider
//! inline `proxy` table and the `[[model_profiles.profiles]]` patches are
//! permissive — `ProxyConfig` cannot even take `deny_unknown_fields` (serde
//! forbids the combination under `flatten`). The permissiveness is not the
//! defect; the SILENCE is: a key this version does not model vanished without
//! a trace, so the operator believed a setting was applied while the run
//! never saw it.
//!
//! This module walks the raw `toml::Value` document and names every key a
//! permissive surface would drop — on stderr (the platform default loads
//! before the tracing subscriber exists, so the structured event alone would
//! be discarded, #2242) AND as a structured `warn!` event for every caller
//! that already has one. It never rejects: `connect`'s round-trip depends on
//! the permissive root (#3074), and warn-and-name must not share a mechanism
//! with the parse contract of the same issue (a report is not an exit).
//!
//! Technique without a new dependency (`serde_ignored` is not in the tree):
//! diff each surface's keys against an explicit allowlist. The allowlists
//! cannot rot silently — the behavioral fixture that exercises EVERY declared
//! key expects a silent run, so a struct field added without its allowlist
//! entry turns that fixture red.
//!
//! Scoped deliberately to the surfaces the issue names, at their entry level:
//! tables nested beneath a modeled field (`proxies[i].network_policy`,
//! `proxies[i].auth`) are validated or defaulted by their own types and stay
//! outside this walk.

use std::path::Path;

/// The root keys [`ConfigDefaults`](crate::cli::config::ConfigDefaults)
/// models, derived from the spec registry
/// ([`CONFIG_FILE_BINDINGS`](crate::domain::options_spec::CONFIG_FILE_BINDINGS))
/// instead of a hand-written parallel list (#3130): adding a spec-backed
/// config key is one registry entry, and this allowlist follows.
fn root_keys() -> Vec<&'static str> {
    crate::domain::options_spec::config_file::root_keys()
}

/// The keys one `[[proxies]]` catalog entry models: `ProxyConfig` plus its
/// flattened `ProxyDefinition`.
const PROXY_ENTRY_KEYS: &[&str] = &["id", "url", "allow_loopback", "network_policy", "auth"];

/// The keys a per-provider inline `proxy` table models (`ProxyDefinition` —
/// no `id`, which only the catalog entry carries).
const INLINE_PROXY_KEYS: &[&str] = &["url", "allow_loopback", "network_policy", "auth"];

/// The keys one `[[model_profiles.profiles]]` patch models
/// (`ModelProfileOverride`).
const MODEL_PROFILE_OVERRIDE_KEYS: &[&str] = &[
    "id",
    "schema_version",
    "dim",
    "batch_max",
    "query_prefix",
    "passage_prefix",
    "context",
    "chars_per_token",
    "matryoshka",
];

/// Name every key the permissive surfaces would drop, and warn about them.
///
/// Called from the shared parse core AFTER the typed parse succeeded, so a
/// reported key is one the parse accepted and then discarded — never a parse
/// failure. The report is additive: a config with no unknown keys produces
/// byte-identical output to the pre-report loader (pinned by the behavioral
/// fixture).
pub(crate) fn warn_ignored_keys(path: &Path, content: &str) {
    let Some(ignored) = detect_ignored_keys(content) else {
        return;
    };
    if ignored.is_empty() {
        return;
    }
    let list = ignored.join(", ");
    // stderr first (#2242): the platform default is loaded before the tracing
    // subscriber is installed, so the structured event alone would be dropped.
    eprintln!(
        "Warning: the configuration file {} declares {list} but this version does \
         not apply them; the run continues without them. Fix the spelling or \
         remove them.",
        path.display()
    );
    tracing::warn!(
        path = %path.display(),
        keys = %list,
        count = ignored.len(),
        "config_keys_not_applied"
    );
}

/// The dotted paths of the keys the permissive surfaces would drop.
///
/// `None` when the raw document cannot be parsed — the typed pass has
/// already reported that as `Malformed`, so there is nothing left to name.
fn detect_ignored_keys(content: &str) -> Option<Vec<String>> {
    let raw: toml::Value = toml::from_str(content).ok()?;
    let root = raw.as_table()?;
    let mut ignored = Vec::new();
    walk_table(root, &root_keys(), "", &mut ignored);
    if let Some(entries) = root.get("proxies").and_then(toml::Value::as_array) {
        for (i, entry) in entries.iter().enumerate() {
            walk_entry(
                entry,
                PROXY_ENTRY_KEYS,
                &format!("proxies[{i}]"),
                &mut ignored,
            );
        }
    }
    if let Some(entries) = root
        .get("model_profiles")
        .and_then(|section| section.get("profiles"))
        .and_then(toml::Value::as_array)
    {
        for (i, entry) in entries.iter().enumerate() {
            walk_entry(
                entry,
                MODEL_PROFILE_OVERRIDE_KEYS,
                &format!("model_profiles.profiles[{i}]"),
                &mut ignored,
            );
        }
    }
    if let Some(entries) = root.get("providers").and_then(toml::Value::as_array) {
        for (i, entry) in entries.iter().enumerate() {
            // `proxy = "id"` is the NAMED reference form: a string has no keys
            // to drop, and only the inline table can hide a typo.
            if let Some(proxy) = entry.get("proxy") {
                walk_entry(
                    proxy,
                    INLINE_PROXY_KEYS,
                    &format!("providers[{i}].proxy"),
                    &mut ignored,
                );
            }
        }
    }
    Some(ignored)
}

/// Diff one entry's keys against its surface allowlist.
fn walk_entry(entry: &toml::Value, allow: &[&str], prefix: &str, ignored: &mut Vec<String>) {
    if let Some(table) = entry.as_table() {
        walk_table(table, allow, prefix, ignored);
    }
}

/// Diff one table's keys against its allowlist; `prefix` names the surface in
/// the report (`""` for the root document, whose keys need no path).
fn walk_table(table: &toml::Table, allow: &[&str], prefix: &str, ignored: &mut Vec<String>) {
    for key in table.keys() {
        if !allow.contains(&key.as_str()) {
            if prefix.is_empty() {
                ignored.push(key.clone());
            } else {
                ignored.push(format!("{prefix}.{key}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #3432: `adaptive_selectors` is a modeled root key (its OptionSpec is
    /// config-file backed), so the report must not name it as dropped.
    #[test]
    fn adaptive_selectors_is_a_modeled_root_key() {
        let ignored = detect_ignored_keys("adaptive_selectors = true\n").expect("parses");
        assert!(
            ignored.is_empty(),
            "adaptive_selectors must be applied, not reported as ignored: {ignored:?}"
        );
    }

    /// A root typo is named, bare — the root document needs no path.
    #[test]
    fn a_root_typo_is_named_bare() {
        let ignored = detect_ignored_keys("formt = \"json\"\n").expect("parses");
        assert_eq!(ignored, vec!["formt".to_string()]);
    }

    /// An unknown key inside a permissive entry is named with its path, and
    /// the strict surfaces contribute nothing (they reject on their own).
    #[test]
    fn permissive_entry_typos_are_named_with_their_path() {
        let content = "\
[[proxies]]
id = \"corp\"
url = \"http://proxy.corp.internal:3128\"
allow_loopbck = true

[[model_profiles.profiles]]
id = \"granite-97m\"
schema_version = 1
dims = 512
";
        let ignored = detect_ignored_keys(content).expect("parses");
        assert_eq!(
            ignored,
            vec![
                "proxies[0].allow_loopbck".to_string(),
                "model_profiles.profiles[0].dims".to_string(),
            ]
        );
    }

    /// The named proxy reference form is a STRING: no keys, nothing to walk,
    /// nothing to report.
    #[test]
    fn a_named_proxy_reference_has_nothing_to_report() {
        let content = "\
[[providers]]
id = \"p\"
display_name = \"P\"
kind = \"open_ai_compatible\"
base_url = \"https://api.example.test/v1\"
auth = { source = \"none\" }
capabilities = [\"embedding\"]
proxy = \"corp\"
";
        let ignored = detect_ignored_keys(content).expect("parses");
        assert!(ignored.is_empty(), "got: {ignored:?}");
    }

    /// An unknown key inside an inline proxy table is named with the full
    /// provider path.
    #[test]
    fn an_inline_proxy_typo_is_named_with_the_provider_path() {
        let content = "\
[[providers]]
id = \"p\"
display_name = \"P\"
kind = \"open_ai_compatible\"
base_url = \"https://api.example.test/v1\"
auth = { source = \"none\" }
capabilities = [\"embedding\"]

[providers.proxy]
url = \"http://proxy.corp.internal:3128\"
allw_loopback = true
";
        let ignored = detect_ignored_keys(content).expect("parses");
        assert_eq!(
            ignored,
            vec!["providers[0].proxy.allw_loopback".to_string()]
        );
    }

    /// A document that exercises every declared key of every permissive
    /// surface yields an empty report.
    ///
    /// The full-fixture half of the drift pin lives ONCE, end to end, in the
    /// behavioral test (`a_config_with_every_declared_key_is_silent`) — a
    /// second copy here would be the clone the duplication ratchet counts.
    /// This unit asserts the same guarantee on the surfaces the behavioral
    /// fixture does not reach: the walk itself, against the modeled tables.
    #[test]
    fn the_modeled_surfaces_yield_an_empty_report() {
        let content = "\
[[proxies]]
id = \"unit-catalog\"
url = \"http://unit.proxy.internal:3129\"
allow_loopback = false
network_policy = {}
auth = { user = \"unit\", password = { source = \"none\" } }

[[model_profiles.profiles]]
id = \"granite-97m\"
schema_version = 1
dim = 768
batch_max = 64
query_prefix = \"q\"
passage_prefix = \"p\"
context = 1024
chars_per_token = 4.0
matryoshka = false
";
        let ignored = detect_ignored_keys(content).expect("parses");
        assert!(
            ignored.is_empty(),
            "a fully-modeled entry must be silent — a report here means a \
             struct field was added without its allowlist entry: {ignored:?}"
        );
    }
}
