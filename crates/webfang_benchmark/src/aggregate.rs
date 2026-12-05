//! Trace JSONL parsing + metric computation (FR-3).
//!
//! Normative shape contract: the records `scripts/analyze-trace.sh` queries —
//! engine summary (`message == "crawl completed"` with numeric fields under
//! `fields`), `span_close` records with top-level `span_duration_ms`, ERROR
//! events carrying `fields.url`, and WAF challenge events. Pinned by golden
//! fixtures (ADR-B6); any drift breaks `golden_parser_test`.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{BenchmarkError, Result};
use crate::measurements::from_spans;
use webfang_core::domain::JsStrategy;

/// Lenient stage-1 model: every FileTraceLayer line deserializes into this.
#[derive(Debug, Deserialize)]
pub struct TraceLine {
    /// Raw `timestamp` field from the trace line, if present.
    #[serde(default)]
    pub timestamp: Option<String>,
    /// Raw `level` field from the trace line (e.g. `INFO`), if present.
    #[serde(default)]
    pub level: Option<String>,
    /// Raw `target` field from the trace line (module path), if present.
    #[serde(default)]
    pub target: Option<String>,
    /// Raw `message` field from the trace line, if present.
    #[serde(default)]
    pub message: Option<String>,
    /// Top-level `span` field (span-close records; the `slow`, `stages` and
    /// `counts` queries in `scripts/analyze-trace.sh` read it).
    #[serde(default)]
    pub span: Option<String>,
    /// Top-level correlation id of the trace line (`trace <trace_id>` query).
    #[serde(default)]
    pub trace_id: Option<String>,
    /// `"span_close"` on span-close records (top-level, per FileTraceLayer).
    #[serde(default)]
    pub record: Option<String>,
    /// Top-level wall-clock duration on span_close records.
    #[serde(default)]
    pub span_duration_ms: Option<f64>,
    /// Event fields (numeric summary fields land here via `record_u64`).
    #[serde(default)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}

/// Strict stage-2 classification with line provenance.
#[derive(Debug, Clone, PartialEq)]
pub enum TraceRecord {
    /// Engine summary line (`message == "crawl completed"`), fields lifted.
    Summary(CrawlSummary),
    /// Span close with its wall-clock duration in milliseconds.
    SpanClose {
        /// Wall-clock duration of the span, in milliseconds.
        duration_ms: f64,
    },
    /// ERROR event naming a failed URL (`fields.url`, per analyze-trace.sh
    /// urls-failed query).
    UrlsFailed {
        /// Number of failed URLs reported by the event.
        count: u64,
    },
    /// WAF challenge / banned-domain event (analyze-trace.sh waf query).
    WafEvent,
    /// Any benign line that carries no metric we consume.
    Ignored,
}

/// The engine's `crawl completed` payload (11 numeric fields + duration +
/// throughput + optional trace id). Exact-equality pinned by goldens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrawlSummary {
    /// Total pages the engine attempted to crawl.
    pub total_pages: u64,
    /// Pages that completed successfully.
    pub succeeded: u64,
    /// Total error count across all buckets.
    pub errors: u64,
    /// Links deferred by an UNREACHABLE robots.txt at vetting time (D4
    /// #3137) — counted APART from `errors`: a robots outage defers pages,
    /// it does not fail them. Defaults to 0 for traces written before D4.
    #[serde(default)]
    pub robots_unreachable: u64,
    /// Errors attributed to WAF challenges / banned domains.
    pub errors_waf: u64,
    /// Errors attributed to HTTP-level failures.
    pub errors_http: u64,
    /// Errors attributed to request timeouts.
    pub errors_timeout: u64,
    /// Errors attributed to network-level failures.
    pub errors_network: u64,
    /// Errors attributed to rate-limiting (429) responses.
    pub errors_rate_limit: u64,
    /// Errors attributed to content extraction failures.
    pub errors_extraction: u64,
    /// Errors attributed to internal engine faults.
    pub errors_internal: u64,
    /// Errors attributed to engine panics.
    pub errors_panic: u64,
    /// Total wall-clock crawl duration, in seconds.
    pub duration_secs: f64,
    /// Throughput of the crawl, in pages per second.
    pub pages_per_sec: f64,
    /// Optional correlation id for the crawl trace, if emitted.
    #[serde(default)]
    pub trace_id: Option<String>,
}

/// The 8 error-bucket field names the engine emits (issue #374).
const BUCKET_KEYS: [&str; 8] = [
    "errors_waf",
    "errors_http",
    "errors_timeout",
    "errors_network",
    "errors_rate_limit",
    "errors_extraction",
    "errors_internal",
    "errors_panic",
];

/// Parse a trace JSONL file into classified records (design §3 two-stage flow).
///
/// Lenient by design: partial traces parse fine ([`TraceRecord::Ignored`] for
/// benign lines). Required-shape enforcement happens in [`summary_of`] and
/// [`compute`] so partial-shape acceptance and loud pipeline failure coexist.
///
/// # Errors
///
/// - [`BenchmarkError::Io`] if the file cannot be opened/read.
/// - [`BenchmarkError::Jsonl`] with the 1-based line number for invalid JSON.
/// - [`BenchmarkError::Shape`] with the 1-based line number for a summary line
///   carrying an unknown error-bucket key or non-numeric required field.
pub fn parse_file(path: &Path) -> Result<Vec<TraceRecord>> {
    let reader = BufReader::new(File::open(path)?);
    let mut records = Vec::new();
    for (idx, line) in reader.lines().enumerate() {
        let line_no = idx + 1;
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let parsed: TraceLine =
            serde_json::from_str(&line).map_err(|source| BenchmarkError::Jsonl {
                line: line_no,
                source,
            })?;
        classify(parsed, line_no, &mut records)?;
    }
    Ok(records)
}

/// Extract the engine summary from classified records.
///
/// # Errors
///
/// [`BenchmarkError::MissingSummary`] when no summary record is present.
pub fn summary_of<'a>(records: &'a [TraceRecord], path: &str) -> Result<&'a CrawlSummary> {
    for record in records {
        if let TraceRecord::Summary(summary) = record {
            return Ok(summary);
        }
    }
    Err(BenchmarkError::MissingSummary {
        path: path.to_string(),
    })
}

fn classify(line: TraceLine, line_no: usize, out: &mut Vec<TraceRecord>) -> Result<()> {
    if line.record.as_deref() == Some("span_close") {
        match line.span_duration_ms {
            Some(duration_ms) => out.push(TraceRecord::SpanClose { duration_ms }),
            None => {
                return Err(BenchmarkError::Shape {
                    line: line_no,
                    detail: "span_close record without span_duration_ms".to_string(),
                });
            },
        }
        return Ok(());
    }

    if line.message.as_deref() == Some("crawl completed") {
        let summary = lift_summary(&line.fields, line_no)?;
        out.push(TraceRecord::Summary(summary));
        return Ok(());
    }

    // urls-failed: ERROR event carrying fields.url (analyze-trace.sh query).
    if line.level.as_deref() == Some("ERROR") && line.fields.contains_key("url") {
        out.push(TraceRecord::UrlsFailed { count: 1 });
        return Ok(());
    }

    // WAF events: message matches the analyze-trace.sh wad... waf query shape.
    if let Some(message) = line.message.as_deref() {
        if message.contains("WAF") || message.contains("Banned domain") {
            out.push(TraceRecord::WafEvent);
            return Ok(());
        }
    }

    out.push(TraceRecord::Ignored);
    Ok(())
}

fn lift_summary(
    fields: &serde_json::Map<String, serde_json::Value>,
    line_no: usize,
) -> Result<CrawlSummary> {
    // Unknown error buckets are shape violations: they mean the engine's
    // breakdown contract changed under us (AC-3.3 drift detection at parse time).
    for key in fields.keys() {
        if key.starts_with("errors_") && !BUCKET_KEYS.contains(&key.as_str()) && key != "errors" {
            return Err(BenchmarkError::Shape {
                line: line_no,
                detail: format!("unknown error bucket `{key}`"),
            });
        }
    }

    let shape_err = |name: &str| BenchmarkError::Shape {
        line: line_no,
        detail: format!("summary field `{name}` missing or not a number"),
    };

    let get_u64 = |name: &str| -> Result<u64> {
        fields
            .get(name)
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| BenchmarkError::Shape {
                line: line_no,
                detail: format!("summary field `{name}` missing or not an integer"),
            })
    };
    let get_f64 = |name: &str| -> Result<f64> {
        match fields.get(name) {
            Some(serde_json::Value::Number(n)) => n.as_f64().ok_or_else(|| shape_err(name)),
            // FileTraceLayer has no record_f64: engine float fields (e.g.
            // `pages_per_sec`) reach JSONL as Debug strings via
            // record_debug. Accept both encodings; never touch core.
            Some(serde_json::Value::String(s)) => {
                s.trim().parse::<f64>().map_err(|_| shape_err(name))
            },
            _ => Err(shape_err(name)),
        }
    };

    Ok(CrawlSummary {
        total_pages: get_u64("total_pages")?,
        succeeded: get_u64("succeeded")?,
        errors: get_u64("errors")?,
        // Tolerant read: traces written before D4 (#3137) carry no
        // robots_unreachable field — 0 is the honest reading for them.
        robots_unreachable: fields
            .get("robots_unreachable")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        errors_waf: get_u64("errors_waf")?,
        errors_http: get_u64("errors_http")?,
        errors_timeout: get_u64("errors_timeout")?,
        errors_network: get_u64("errors_network")?,
        errors_rate_limit: get_u64("errors_rate_limit")?,
        errors_extraction: get_u64("errors_extraction")?,
        errors_internal: get_u64("errors_internal")?,
        errors_panic: get_u64("errors_panic")?,
        duration_secs: get_f64("duration_secs")?,
        pages_per_sec: get_f64("pages_per_sec")?,
        trace_id: fields
            .get("trace_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    })
}

/// The 8-bucket error breakdown, passed through from the summary (design §3).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ErrorBuckets {
    /// Errors attributed to WAF challenges / banned domains.
    pub waf: u64,
    /// Errors attributed to HTTP-level failures.
    pub http: u64,
    /// Errors attributed to request timeouts.
    pub timeout: u64,
    /// Errors attributed to network-level failures.
    pub network: u64,
    /// Errors attributed to rate-limiting (429) responses.
    pub rate_limit: u64,
    /// Errors attributed to content extraction failures.
    pub extraction: u64,
    /// Errors attributed to internal engine faults.
    pub internal: u64,
    /// Errors attributed to engine panics.
    pub panic: u64,
}

/// Computed metrics for one strategy run over the Tier A corpus.
///
/// Volatile quantities ([`Self::p50_ms`], [`Self::p95_ms`],
/// [`Self::pages_per_sec`], [`Self::wall_clock_secs`]) are rendered under
/// `<!-- volatile -->` sentinels in reports (ADR-B4) — they are NOT part of
/// the byte-compared Block A.
#[derive(Debug, Clone)]
pub struct StrategyMetrics {
    /// JS rendering strategy this run exercised.
    pub strategy: JsStrategy,
    /// succeeded / total attempted.
    pub success_rate: f64,
    /// Nearest-rank median of span durations, ms (volatile).
    pub p50_ms: f64,
    /// Nearest-rank 95th percentile of span durations, ms (volatile).
    pub p95_ms: f64,
    /// From the engine summary (volatile).
    pub pages_per_sec: f64,
    /// From the engine summary duration_secs (volatile).
    pub wall_clock_secs: f64,
    /// Per-bucket error breakdown lifted from the engine summary.
    pub error_buckets: ErrorBuckets,
    /// Declared per-downloader memory cost from `Downloader::memory_cost()`,
    /// captured by the runner. This is a static estimate, not measured RSS.
    /// The field name stays stable because the harness cost model consumes it.
    pub ram_cost_bytes: usize,
    /// Current RSS sampled when the metrics were computed, from
    /// `/proc/self/status` `VmRSS` on Linux; `None` elsewhere. Unlike the
    /// declared estimate this is a measurement, so it is volatile and never
    /// rendered in the byte-compared Block A.
    pub measured_rss_bytes: Option<u64>,
    /// Challenge events divided by attempted pages. The challenge forms are
    /// `WafTier::Challenge`, `DownloadError::WafChallenge` and
    /// `ScraperError::WafBlocked`, counted in the engine's WAF bucket; a
    /// presence flag such as `errors_waf > 0` is deliberately NOT a rate.
    pub challenge_rate: f64,
    /// Nearest-rank 50th percentile of open-loop latency, ms (volatile).
    pub open_loop_p50_ms: f64,
    /// Nearest-rank 95th percentile of open-loop latency, ms (volatile).
    pub open_loop_p95_ms: f64,
}

/// Compute metrics from classified records for one strategy run.
///
/// Percentile convention (ADR-B3): nearest-rank on sorted-ascending durations,
/// `idx = ceil(p / 100 * n)` (1-based), NO interpolation.
///
/// # Errors
///
/// - [`BenchmarkError::MissingSummary`] when records lack a summary.
/// - [`BenchmarkError::EmptyCrawl`] when the summary reports zero attempts.
pub fn compute(
    records: &[TraceRecord],
    strategy: JsStrategy,
    declared_ram_cost_bytes: usize,
) -> Result<StrategyMetrics> {
    let summary = summary_of(records, "<records>")?;

    if summary.total_pages == 0 {
        return Err(BenchmarkError::EmptyCrawl);
    }

    let mut durations: Vec<f64> = records
        .iter()
        .filter_map(|r| match r {
            TraceRecord::SpanClose { duration_ms } => Some(*duration_ms),
            _ => None,
        })
        .collect();
    // Review M2: a crawled-pages summary without span samples means the
    // trace lost its per-page spans (e.g. off-thread emission). Silent
    // p50/p95 = 0.0 would corrupt the report; fail loudly instead.
    if durations.is_empty() {
        return Err(BenchmarkError::MissingSpans {
            total_pages: summary.total_pages,
            path: "<records>".to_string(),
        });
    }

    // Open-loop percentiles use the unsorted samples and the fixed-rate
    // timeline derived from the engine's throughput, never the wall clock.
    // Computed AFTER the MissingSpans tripwire so that contract stays intact.
    let open_loop = from_spans(summary.pages_per_sec, &durations)?;
    durations.sort_by(f64::total_cmp);

    Ok(StrategyMetrics {
        strategy,
        success_rate: summary.succeeded as f64 / summary.total_pages as f64,
        p50_ms: nearest_rank(&durations, 50),
        p95_ms: nearest_rank(&durations, 95),
        pages_per_sec: summary.pages_per_sec,
        wall_clock_secs: summary.duration_secs,
        error_buckets: ErrorBuckets {
            waf: summary.errors_waf,
            http: summary.errors_http,
            timeout: summary.errors_timeout,
            network: summary.errors_network,
            rate_limit: summary.errors_rate_limit,
            extraction: summary.errors_extraction,
            internal: summary.errors_internal,
            panic: summary.errors_panic,
        },
        ram_cost_bytes: declared_ram_cost_bytes,
        measured_rss_bytes: webfang_core::infrastructure::observability::memory_probe::rss_bytes(),
        challenge_rate: summary.errors_waf as f64 / summary.total_pages as f64,
        open_loop_p50_ms: open_loop.p50_ms,
        open_loop_p95_ms: open_loop.p95_ms,
    })
}

/// Nearest-rank percentile over ascending-sorted values (ADR-B3):
/// 1-based `idx = ceil(p / 100 * n)`, no interpolation. Empty input yields 0.0
/// (no samples ⇒ no percentile); callers gate meaningful runs via EmptyCrawl.
///
/// Public because it is the house convention: the permanent
/// `RecordStore::update` benchmark ([`crate::record_store_update`]) reports
/// its latency through this same function instead of defining a second
/// percentile style.
#[must_use]
pub fn nearest_rank(sorted: &[f64], pct: u32) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let n = sorted.len();
    let rank = (f64::from(pct) / 100.0) * n as f64;
    let rank = rank.ceil().clamp(1.0, n as f64);
    sorted[rank as usize - 1]
}
