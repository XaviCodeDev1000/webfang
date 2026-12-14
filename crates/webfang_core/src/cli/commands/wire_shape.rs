//! The EFFECTIVE wire shape of a provider: the five selectors a request
//! carries (#3173).
//!
//! `show` and `doctor` render this ONE module, so the two diagnostics cannot
//! disagree about a value. Nothing here reads the file text: every line
//! reports what a request will carry once the config defaults were applied —
//! the fact an operator cannot get from the TOML, because "absent" means a
//! different payload for each selector.

use crate::domain::providers::{
    merge_extra_body, ExtraBody, MaxTokensParameter, ProviderConfig, ResponseFormatMode,
};

/// Opening line of the section. Shared so both surfaces word it identically.
pub const WIRE_SHAPE_HEADING: &str =
    "Wire shape — effective values this provider's requests carry:";

/// Name fragments that mark an `extra_body` key as credential-bearing.
///
/// `extra_body` is operator-authored vendor JSON and WebFang rejects only the
/// keys IT writes ([`crate::domain::providers::RESERVED_REQUEST_KEYS`]), so a
/// vendor field can legitimately be an API key or a token. A match reports
/// presence (`set`) and never the value (S3): the cost of a false positive is
/// one hidden vendor value, the cost of a false negative is a credential in a
/// log or a bug report.
const CREDENTIAL_SHAPED: &[&str] = &[
    "key",
    "token",
    "secret",
    "password",
    "passwd",
    "auth",
    "credential",
    "bearer",
];

/// Whether `provider` departs from the pre-#3074/#3092 request payload.
///
/// The diagnostics this slice adds are ADDITIVE: a provider that declares none
/// of the five selectors renders exactly the bytes it rendered before, which
/// `tests/wire_shape_diagnostics_test.rs` pins byte for byte (S4). A provider
/// that DOES declare one gets the whole set, defaults included, because the
/// effective value of an absent selector is not "nothing".
#[must_use]
pub fn declares_wire_shape(provider: &ProviderConfig) -> bool {
    !provider.extra_body.is_empty()
        || !provider.query_extra_body.is_empty()
        || provider.send_encoding_format
        || provider.response_format_mode != ResponseFormatMode::default()
        || provider.max_tokens_parameter != MaxTokensParameter::default()
}

/// The section: five selectors, named, with the value the wire will carry.
#[must_use]
pub fn wire_shape_lines(provider: &ProviderConfig) -> Vec<String> {
    let mut lines = vec![WIRE_SHAPE_HEADING.to_string()];
    lines.extend(extra_body_lines(
        "extra_body",
        "flattened at the body root of every /embeddings and /chat/completions request",
        "nothing is flattened into any request body",
        &provider.extra_body,
    ));

    if provider.query_extra_body.is_empty() {
        lines.push(
            "  query_extra_body: not set — vault-search queries send extra_body unchanged"
                .to_string(),
        );
    } else {
        lines.push(format!(
            "  query_extra_body: {} key(s), overlaid on extra_body for vault-search queries",
            provider.query_extra_body.len()
        ));
        lines.extend(map_lines(&provider.query_extra_body));
        // The run merges through this same helper: a diagnostic that re-derived
        // the merged body could disagree with the request it describes.
        let merged = merge_extra_body(&provider.extra_body, &provider.query_extra_body);
        let keys = merged
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("    vault query body keys: {keys}"));
    }

    lines.push(encoding_format_line(provider.send_encoding_format));
    lines.push(response_format_line(provider.response_format_mode));
    lines.push(max_tokens_line(provider.max_tokens_parameter));
    lines
}

/// Print [`wire_shape_lines`].
pub fn print_wire_shape(provider: &ProviderConfig) {
    for line in wire_shape_lines(provider) {
        println!("{line}");
    }
}

/// The `extra_body` / `query_extra_body` block: a count plus one line per key.
fn extra_body_lines(label: &str, effect: &str, absent: &str, body: &ExtraBody) -> Vec<String> {
    if body.is_empty() {
        return vec![format!("  {label}: not set — {absent}")];
    }
    let mut lines = vec![format!("  {label}: {} key(s), {effect}", body.len())];
    lines.extend(map_lines(body));
    lines
}

/// One line per top-level key, values rendered by [`render_value`].
fn map_lines(body: &ExtraBody) -> Vec<String> {
    body.iter()
        .map(|(key, value)| format!("    {key}: {}", render_value(key, value)))
        .collect()
}

/// `encoding_format` is the WIRE selector; `send_encoding_format` is the config
/// key that produces it, named so the operator can find it in the file.
fn encoding_format_line(send: bool) -> String {
    if send {
        "  encoding_format: sent as \"float\" on /embeddings (send_encoding_format = true)"
            .to_string()
    } else {
        "  encoding_format: not sent on /embeddings (send_encoding_format = false)".to_string()
    }
}

/// `/chat/completions` carries `response_format` in the default mode only.
fn response_format_line(mode: ResponseFormatMode) -> String {
    match mode {
        ResponseFormatMode::JsonObject => {
            "  response_format_mode: json_object — /chat/completions sends response_format \
             {\"type\":\"json_object\"}"
                .to_string()
        },
        ResponseFormatMode::None => {
            "  response_format_mode: none — /chat/completions sends no response_format".to_string()
        },
    }
}

/// Which key carries the completion budget; the numeric value is never rewritten.
fn max_tokens_line(parameter: MaxTokensParameter) -> String {
    let key = match parameter {
        MaxTokensParameter::MaxTokens => "max_tokens",
        MaxTokensParameter::MaxCompletionTokens => "max_completion_tokens",
    };
    format!("  max_tokens_parameter: {key} — the completion budget travels as `{key}`")
}

/// One `extra_body` value: a scalar verbatim, a container by shape only, and a
/// credential-shaped KEY as `set`.
///
/// Containers are reported by presence on purpose: WebFang rejects reserved
/// keys at the TOP level only, so a nested object may legitimately carry a
/// vendor token that no name heuristic can spot.
fn render_value(key: &str, value: &serde_json::Value) -> String {
    if is_credential_shaped(key) {
        return "set".to_string();
    }
    match value {
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => value.to_string(),
        serde_json::Value::Array(_) => "[array — reported by presence only]".to_string(),
        serde_json::Value::Object(_) => "{object — reported by presence only}".to_string(),
    }
}

/// Whether `key` names something an operator could have put a secret in.
fn is_credential_shaped(key: &str) -> bool {
    let lowered = key.to_ascii_lowercase();
    CREDENTIAL_SHAPED
        .iter()
        .any(|fragment| lowered.contains(fragment))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider() -> ProviderConfig {
        crate::domain::providers::test_provider_config()
    }

    /// A provider that declares nothing must not grow a section (S4).
    #[test]
    fn a_default_provider_declares_no_wire_shape() {
        assert!(!declares_wire_shape(&provider()));
    }

    /// Every single selector, alone, is enough to make the shape reportable.
    #[test]
    fn any_declared_selector_makes_the_shape_reportable() {
        let base = provider();

        let mut with_extra = base.clone();
        with_extra
            .extra_body
            .insert("dimensions".into(), serde_json::Value::from(512));
        assert!(declares_wire_shape(&with_extra));

        let mut with_query = base.clone();
        with_query
            .query_extra_body
            .insert("input_type".into(), serde_json::Value::from("query"));
        assert!(declares_wire_shape(&with_query));

        let mut with_encoding = base.clone();
        with_encoding.send_encoding_format = true;
        assert!(declares_wire_shape(&with_encoding));

        let mut with_format = base.clone();
        with_format.response_format_mode = ResponseFormatMode::None;
        assert!(declares_wire_shape(&with_format));

        let mut with_budget_key = base.clone();
        with_budget_key.max_tokens_parameter = MaxTokensParameter::MaxCompletionTokens;
        assert!(declares_wire_shape(&with_budget_key));
    }

    /// A credential-shaped key reports presence; a plain vendor key keeps its
    /// value; a container is reported by shape, never by content.
    #[test]
    fn values_are_rendered_by_name_and_never_leak() {
        assert_eq!(
            render_value("api_key", &serde_json::Value::from("sk-leak")),
            "set"
        );
        assert_eq!(
            render_value("Authorization", &serde_json::Value::from("Bearer sk-leak")),
            "set"
        );
        assert_eq!(
            render_value("dimensions", &serde_json::Value::from(512)),
            "512"
        );
        assert_eq!(
            render_value("input_type", &serde_json::Value::from("passage")),
            "\"passage\""
        );
        assert_eq!(
            render_value("vendor", &serde_json::json!({"token": "sk-leak"})),
            "{object — reported by presence only}"
        );
        assert_eq!(
            render_value("vendor", &serde_json::json!(["sk-leak"])),
            "[array — reported by presence only]"
        );
    }

    /// The overlay reports both its own keys and the merged body a vault query
    /// sends, through the run's own `merge_extra_body`.
    #[test]
    fn the_query_overlay_reports_the_merged_body_keys() {
        let mut provider = provider();
        provider
            .extra_body
            .insert("input_type".into(), serde_json::Value::from("passage"));
        provider
            .extra_body
            .insert("dimensions".into(), serde_json::Value::from(512));
        provider
            .query_extra_body
            .insert("input_type".into(), serde_json::Value::from("query"));

        let rendered = wire_shape_lines(&provider).join("\n");

        assert!(
            rendered.contains("    vault query body keys: dimensions, input_type"),
            "merged keys, got:\n{rendered}"
        );
        assert!(
            rendered.contains("    input_type: \"query\""),
            "the overlay wins in the merge, got:\n{rendered}"
        );
    }

    /// Absent selectors are reported with the value the wire will carry.
    #[test]
    fn absent_selectors_report_their_effective_default() {
        let rendered = wire_shape_lines(&provider()).join("\n");

        assert!(
            rendered.starts_with(WIRE_SHAPE_HEADING),
            "heading: {rendered}"
        );
        assert!(
            rendered.contains("encoding_format: not sent on /embeddings"),
            "got:\n{rendered}"
        );
        assert!(
            rendered.contains("response_format_mode: json_object — /chat/completions sends response_format {\"type\":\"json_object\"}"),
            "got:\n{rendered}"
        );
        assert!(
            rendered.contains(
                "max_tokens_parameter: max_tokens — the completion budget travels as `max_tokens`"
            ),
            "got:\n{rendered}"
        );
    }
}
