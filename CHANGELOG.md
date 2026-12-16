# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [14.0.1] - 2026-12-16


### 🏗️ Architecture Improvements

- Share one query-collapse criterion and signal poison recovery ([#3667](https://github.com/XaviCodeDev1000/webfang/pull/3667))

### 📖 Documentation

- State what the link-repeat check actually does (R-16) ([#3681](https://github.com/XaviCodeDev1000/webfang/pull/3681))

### 🔧 Fixed

- Attribute a resolution failure to the attempt that owns it ([#3680](https://github.com/XaviCodeDev1000/webfang/pull/3680))

### 🧪 Testing

- Derive the exit-code pin from the constants and document 70/71 ([#3683](https://github.com/XaviCodeDev1000/webfang/pull/3683))
## [14.0.0] - 2026-12-15


### ⚠️ Breaking Changes

- Remove WafTier::label_es and rename message_es to message ([#3634](https://github.com/XaviCodeDev1000/webfang/pull/3634))
- Remove unused SitemapError::DecompressedTooLarge ([#3661](https://github.com/XaviCodeDev1000/webfang/pull/3661))

### 🏗️ Architecture Improvements

- Delete dead http/obsidian/ai fields from legacy Config ([#3638](https://github.com/XaviCodeDev1000/webfang/pull/3638))

### 📖 Documentation

- Correct the DecompressedTooLarge comment pending removal ([#3649](https://github.com/XaviCodeDev1000/webfang/pull/3649))
- Translate Spanish comments in production sources to English ([#3645](https://github.com/XaviCodeDev1000/webfang/pull/3645))

### 🔧 Fixed

- Enforce the --max-pages cap on config-file values ([#3623](https://github.com/XaviCodeDev1000/webfang/pull/3623))
- Pick a distinct user agent for the 403 rotation retry ([#3630](https://github.com/XaviCodeDev1000/webfang/pull/3630))
- Make config-file concurrency fail loud on invalid values ([#3654](https://github.com/XaviCodeDev1000/webfang/pull/3654))
- Reserve the crawl-delay slot before sleeping ([#3660](https://github.com/XaviCodeDev1000/webfang/pull/3660))
- Pin the no-retry policy for mid-body errors ([#2948](https://github.com/XaviCodeDev1000/webfang/pull/2948)) ([#3669](https://github.com/XaviCodeDev1000/webfang/pull/3669))

### 🔧 Other

- Drop unused arapuca dependency, check vendored tree in CI ([#3625](https://github.com/XaviCodeDev1000/webfang/pull/3625))

### 🧪 Testing

- Rename tests claiming Spanish over English assertions ([#3626](https://github.com/XaviCodeDev1000/webfang/pull/3626))
- Pin Retry-After as a per-request signal ([#3510](https://github.com/XaviCodeDev1000/webfang/pull/3510)) ([#3670](https://github.com/XaviCodeDev1000/webfang/pull/3670))
## [13.0.0] - 2026-12-15


### ⚠️ Breaking Changes

- Derive the config surface from OptionSpec ([#3130](https://github.com/XaviCodeDev1000/webfang/pull/3130)) ([#3493](https://github.com/XaviCodeDev1000/webfang/pull/3493))

### 🏗️ Architecture Improvements

- Share the bounded-read tail between the four compression decoders ([#3485](https://github.com/XaviCodeDev1000/webfang/pull/3485))
- Read CPU cores straight from the detector seam ([#3512](https://github.com/XaviCodeDev1000/webfang/pull/3512))
- Derive resume identity from the store and delete dead or duplicated surface ([#3499](https://github.com/XaviCodeDev1000/webfang/pull/3499))
- Drop dead Config::validate and its retry-cap duplicate ([#3585](https://github.com/XaviCodeDev1000/webfang/pull/3585))
- Derive stage_defaults from OptionSpec and fail loud on drift ([#3594](https://github.com/XaviCodeDev1000/webfang/pull/3594))
- Consolidate the user-agent fallback pools into one canonical list ([#3596](https://github.com/XaviCodeDev1000/webfang/pull/3596))

### 📦 Dependencies

- Upgrade age to 0.12, drop proc-macro-error2 ([#3604](https://github.com/XaviCodeDev1000/webfang/pull/3604))

### 🔧 Fixed

- Persist backup refusals on disk and preserve rejected checkpoint bytes ([#3495](https://github.com/XaviCodeDev1000/webfang/pull/3495))
- Cancelled retry backoff no longer teaches the gate or spends transient attempts ([#3496](https://github.com/XaviCodeDev1000/webfang/pull/3496))
- Bound shared-state waits and close the cookie-jar trim window ([#3494](https://github.com/XaviCodeDev1000/webfang/pull/3494))
- Make user-facing text state the real contract, in English ([#3500](https://github.com/XaviCodeDev1000/webfang/pull/3500))
- Resolve Rust module paths correctly in the tree-measuring tooling ([#3498](https://github.com/XaviCodeDev1000/webfang/pull/3498))
- Translate MCP and core runtime messages to English ([#3590](https://github.com/XaviCodeDev1000/webfang/pull/3590))
- Translate remaining core runtime messages to English ([#3599](https://github.com/XaviCodeDev1000/webfang/pull/3599))
- Cite budget symbols instead of file:line and fix stale test claims ([#3616](https://github.com/XaviCodeDev1000/webfang/pull/3616))
- Make CLI setup messages and SSRF docs English-only ([#3595](https://github.com/XaviCodeDev1000/webfang/pull/3595))
- Wire --sitemap-depth into sitemap discovery ([#3613](https://github.com/XaviCodeDev1000/webfang/pull/3613))

### 🔧 Other

- Remove dead parse_gzip_sitemap and correct the deflate reachability doc ([#3492](https://github.com/XaviCodeDev1000/webfang/pull/3492))
- Warn when bounded decompression hits the size limit ([#3602](https://github.com/XaviCodeDev1000/webfang/pull/3602))

### 🧪 Testing

- Make the tail-window memory probe self-calibrating ([#3501](https://github.com/XaviCodeDev1000/webfang/pull/3501))
- Verify SSRF hatches in release by execution, de-flake the fsync watermark test ([#3504](https://github.com/XaviCodeDev1000/webfang/pull/3504))
## [12.2.0] - 2026-12-11


### 🎉 Added

- Record the Retry-After case on 503 without using it ([#3472](https://github.com/XaviCodeDev1000/webfang/pull/3472))

### 🏗️ Architecture Improvements

- Extract validated_obsidian_uri helper in obsidian handlers ([#3473](https://github.com/XaviCodeDev1000/webfang/pull/3473))
## [12.1.0] - 2026-12-11


### 🎉 Added

- Complete fetch_inner attempt outcomes without behaviour change ([#3468](https://github.com/XaviCodeDev1000/webfang/pull/3468))

### 🔧 Fixed

- Per-abandonment backup slots; a foreign .bak no longer disarms ([#3333](https://github.com/XaviCodeDev1000/webfang/pull/3333)) ([#3387](https://github.com/XaviCodeDev1000/webfang/pull/3387))
- Cap transient re-drives across resumes ([#3314](https://github.com/XaviCodeDev1000/webfang/pull/3314)) ([#3384](https://github.com/XaviCodeDev1000/webfang/pull/3384))
- Gate wreq-client retry tests behind btls FFI ignore ([#3459](https://github.com/XaviCodeDev1000/webfang/pull/3459))

### 🔧 Other

- Dedupe honest_error wrappers onto provenance::neutralized_error ([#3461](https://github.com/XaviCodeDev1000/webfang/pull/3461))
- Drop stale resume divider, pin backup-slot claim and refusal contracts ([#3458](https://github.com/XaviCodeDev1000/webfang/pull/3458))

### 🧪 Testing

- Add empty-checkpoint resume binary test ([#3392](https://github.com/XaviCodeDev1000/webfang/pull/3392)) ([#3399](https://github.com/XaviCodeDev1000/webfang/pull/3399))
- Add binary e2e for keep query policy ([#3391](https://github.com/XaviCodeDev1000/webfang/pull/3391)) ([#3396](https://github.com/XaviCodeDev1000/webfang/pull/3396))
## [12.0.1] - 2026-12-11


### 📖 Documentation

- Move drop cost enumeration to ADR-0024 ([#3393](https://github.com/XaviCodeDev1000/webfang/pull/3393)) ([#3400](https://github.com/XaviCodeDev1000/webfang/pull/3400))

### 🔧 CI/CD

- Declare gated test targets and wire the empty-target guard ([#3335](https://github.com/XaviCodeDev1000/webfang/pull/3335)) ([#3388](https://github.com/XaviCodeDev1000/webfang/pull/3388))

### 🔧 Fixed

- Count every redirect dial in the trace ([#3315](https://github.com/XaviCodeDev1000/webfang/pull/3315)) ([#3381](https://github.com/XaviCodeDev1000/webfang/pull/3381))
- Refuse overwrites after a failed pre-migration backup ([#3334](https://github.com/XaviCodeDev1000/webfang/pull/3334)) ([#3386](https://github.com/XaviCodeDev1000/webfang/pull/3386))

### 🧪 Testing

- Add Drop→Keep identity row ([#3390](https://github.com/XaviCodeDev1000/webfang/pull/3390)) ([#3395](https://github.com/XaviCodeDev1000/webfang/pull/3395))
## [12.0.0] - 2026-12-10


### ⚠️ Breaking Changes

- Report the effective provider wire shape in show and doctor ([#3201](https://github.com/XaviCodeDev1000/webfang/pull/3201))

### 🎉 Added

- Report the query collapse and make the dedup policy real (T5, slice 1) ([#3250](https://github.com/XaviCodeDev1000/webfang/pull/3250))
- Pace crawls with a bounded per-origin floor and opt-in Crawl-delay ([#3138](https://github.com/XaviCodeDev1000/webfang/pull/3138)) ([#3214](https://github.com/XaviCodeDev1000/webfang/pull/3214))
- Instrument retry outcomes on the page path (#3313 phase 1) ([#3382](https://github.com/XaviCodeDev1000/webfang/pull/3382))
- Teach the shared floor from 429/503 outcomes ([#3312](https://github.com/XaviCodeDev1000/webfang/pull/3312)) ([#3383](https://github.com/XaviCodeDev1000/webfang/pull/3383))

### 🏗️ Architecture Improvements

- Extract the termination cluster from engine.rs ([#3320](https://github.com/XaviCodeDev1000/webfang/pull/3320)) ([#3374](https://github.com/XaviCodeDev1000/webfang/pull/3374))
- Pin the safe retention saturation and gate its helpers ([#3377](https://github.com/XaviCodeDev1000/webfang/pull/3377))

### 📖 Documentation

- Correct stale facts and extract runbooks from the router ([#3328](https://github.com/XaviCodeDev1000/webfang/pull/3328))
- Record why the dedup default stays drop and what it costs ([#3367](https://github.com/XaviCodeDev1000/webfang/pull/3367))
- Correct stale Rust comments ([#3427](https://github.com/XaviCodeDev1000/webfang/pull/3427))

### 📦 Dependencies

- Bump rmcp to 3.12.1 and migrate chrono to jiff ([#3340](https://github.com/XaviCodeDev1000/webfang/pull/3340))

### 🔧 Fixed

- Answer a feature-gated tool with a structured code ([#3332](https://github.com/XaviCodeDev1000/webfang/pull/3332))
- Gate cfg-only helpers to stop phantom dead_code ([#3426](https://github.com/XaviCodeDev1000/webfang/pull/3426))
- Refuse to overwrite a store whose abandoned bytes were never backed up ([#3316](https://github.com/XaviCodeDev1000/webfang/pull/3316))
- Bound the scraping Retry-After and bill the request the bound never charged ([#3318](https://github.com/XaviCodeDev1000/webfang/pull/3318))
- Fail loudly on lost pages, poisoned locks and failed checkpoints ([#3163](https://github.com/XaviCodeDev1000/webfang/pull/3163)) ([#3188](https://github.com/XaviCodeDev1000/webfang/pull/3188))
- Name the path the caller spelled in the abandoned-bytes refusal ([#3358](https://github.com/XaviCodeDev1000/webfang/pull/3358))
- Derive the one-fetch budget from the ladder worst case ([#3309](https://github.com/XaviCodeDev1000/webfang/pull/3309)) ([#3378](https://github.com/XaviCodeDev1000/webfang/pull/3378))
- Share one Retry-After parser; date, overflow and zero honoured by decision ([#3311](https://github.com/XaviCodeDev1000/webfang/pull/3311)) ([#3380](https://github.com/XaviCodeDev1000/webfang/pull/3380))
- Apply the ranked cookie jar scope the flag always promised ([#3319](https://github.com/XaviCodeDev1000/webfang/pull/3319))

### 🔧 Other

- Remove redundant package.homepage ([#3414](https://github.com/XaviCodeDev1000/webfang/pull/3414))

### 🧪 Testing

- Trigger the clean-ai drain row on a content GET ([#3369](https://github.com/XaviCodeDev1000/webfang/pull/3369))
- Cover every EmbeddingPort implementor as_any downcast ([#3331](https://github.com/XaviCodeDev1000/webfang/pull/3331))
## [11.0.1] - 2026-12-04


### 🔧 Fixed

- Cover the retry ladder in the no-progress bound ([#3266](https://github.com/XaviCodeDev1000/webfang/pull/3266)) ([#3271](https://github.com/XaviCodeDev1000/webfang/pull/3271))
## [11.0.0] - 2026-12-03


### ⚠️ Breaking Changes

- Report configuration the system did not apply ([#3168](https://github.com/XaviCodeDev1000/webfang/pull/3168))

### 🎉 Added

- Read the auth token from a file and pin the four auth behaviours ([#3195](https://github.com/XaviCodeDev1000/webfang/pull/3195)) ([#3202](https://github.com/XaviCodeDev1000/webfang/pull/3202))
- Give a tool call a deadline it can honour ([#3203](https://github.com/XaviCodeDev1000/webfang/pull/3203)) ([#3253](https://github.com/XaviCodeDev1000/webfang/pull/3253))
- Honour call cancellation in the tool dispatch ([#3196](https://github.com/XaviCodeDev1000/webfang/pull/3196)) ([#3197](https://github.com/XaviCodeDev1000/webfang/pull/3197))
- Refuse private browser targets by range and announce the relaxation ([#3179](https://github.com/XaviCodeDev1000/webfang/pull/3179)) ([#3189](https://github.com/XaviCodeDev1000/webfang/pull/3189))

### 📖 Documentation

- Repoint the infrastructure citations at sources that still exist ([#3164](https://github.com/XaviCodeDev1000/webfang/pull/3164))
- Repoint the application citations at sources that still exist ([#3167](https://github.com/XaviCodeDev1000/webfang/pull/3167))
- Repoint the domain citations at sources that still exist ([#3166](https://github.com/XaviCodeDev1000/webfang/pull/3166))
- Close the citation sweep in cli and webfang_mcp ([#3165](https://github.com/XaviCodeDev1000/webfang/pull/3165))
- Close the citation sweep and correct the index sentence ([#3175](https://github.com/XaviCodeDev1000/webfang/pull/3175))

### 🔧 Fixed

- Decode the charset label the way servers actually write it ([#3194](https://github.com/XaviCodeDev1000/webfang/pull/3194))
- Drop the retired ADR reference from the operator notices ([#3160](https://github.com/XaviCodeDev1000/webfang/pull/3160))
## [10.0.0] - 2026-12-01


### ⚠️ Breaking Changes

- Bump workspace to Rust 1.100.0 and finish F1 ([#3072](https://github.com/XaviCodeDev1000/webfang/pull/3072))
- Move wreq to supported release line ([#3073](https://github.com/XaviCodeDev1000/webfang/pull/3073))
- Truthful resume notice and exit 64 on an --output mismatch ([#3106](https://github.com/XaviCodeDev1000/webfang/pull/3106))
- Exit 130 on SIGINT and 143 on SIGTERM when an operator signal stops the run ([#3176](https://github.com/XaviCodeDev1000/webfang/pull/3176))
- Unreachable robots.txt fails closed with a typed Unreachable verdict ([#3156](https://github.com/XaviCodeDev1000/webfang/pull/3156))
- Default the cookie jar scope to session (T2b) ([#3146](https://github.com/XaviCodeDev1000/webfang/pull/3146))
- Deny the reserved ranges is_forbidden_ip was missing ([#3186](https://github.com/XaviCodeDev1000/webfang/pull/3186))
- Compile the crash-injection harness only behind its feature ([#3180](https://github.com/XaviCodeDev1000/webfang/pull/3180))

### ⚡ Performance

- One state read per update instead of two ([#3113](https://github.com/XaviCodeDev1000/webfang/pull/3113))

### 🎉 Added

- Harden subprocess sandboxing, AI boundaries and persistence ([#3051](https://github.com/XaviCodeDev1000/webfang/pull/3051))
- Scoped tenant paths and bounded download resources ([#3058](https://github.com/XaviCodeDev1000/webfang/pull/3058))
- Measured RSS from VmRSS with declared cost fallback ([#3066](https://github.com/XaviCodeDev1000/webfang/pull/3066))
- Announce the SSRF entry hatch scope once per run ([#3088](https://github.com/XaviCodeDev1000/webfang/pull/3088))
- Extra_body and query_extra_body for OpenAI-compatible providers ([#3093](https://github.com/XaviCodeDev1000/webfang/pull/3093))
- Add --cookie-jar-scope with shared and operation ([#3102](https://github.com/XaviCodeDev1000/webfang/pull/3102))
- Typed response_format_mode and max_tokens_parameter ([#3116](https://github.com/XaviCodeDev1000/webfang/pull/3116))
- Make semantic-cleaning degradation visible end to end ([#3122](https://github.com/XaviCodeDev1000/webfang/pull/3122))
- Isolate cookie jars per MCP session ([#3127](https://github.com/XaviCodeDev1000/webfang/pull/3127))

### 🏗️ Architecture Improvements

- Recover Miri coverage from crawler gates ([#3060](https://github.com/XaviCodeDev1000/webfang/pull/3060))
- Recover Miri coverage from remaining converter gates ([#3062](https://github.com/XaviCodeDev1000/webfang/pull/3062))
- Recover Miri coverage from sitemap gates ([#3065](https://github.com/XaviCodeDev1000/webfang/pull/3065))
- Recover Miri coverage from MCP and integration gates ([#3068](https://github.com/XaviCodeDev1000/webfang/pull/3068))

### 📖 Documentation

- The 21-file ADR corpus contradicts itself and the code — retire it into a routing index ([#3144](https://github.com/XaviCodeDev1000/webfang/pull/3144))

### 🔧 CI/CD

- Prove sandbox paths on macOS and Windows ([#3078](https://github.com/XaviCodeDev1000/webfang/pull/3078))
- Restore green main for release-plz, the LLM docs artifact and cross-platform tests ([#3112](https://github.com/XaviCodeDev1000/webfang/pull/3112))

### 🔧 Fixed

- Gate interpreter-limited downloader tests ([#3071](https://github.com/XaviCodeDev1000/webfang/pull/3071))
- Resume must not treat dispatched pages as durably processed ([#3086](https://github.com/XaviCodeDev1000/webfang/pull/3086))
- Cut the retry backoff when the run shuts down; force the exit on the second signal ([#3145](https://github.com/XaviCodeDev1000/webfang/pull/3145))
- Make the session jar bound a guarantee, not a claim ([#3132](https://github.com/XaviCodeDev1000/webfang/pull/3132)) ([#3174](https://github.com/XaviCodeDev1000/webfang/pull/3174))

### 🧪 Testing

- Pin the 36-tool MCP contract by name ([#3100](https://github.com/XaviCodeDev1000/webfang/pull/3100))
- Remove flaky server-side floor assertion from jitter pacing ([#3047](https://github.com/XaviCodeDev1000/webfang/pull/3047))
- Pin wreq 0.16.0 resolver, cookie and retry invariants ([#3089](https://github.com/XaviCodeDev1000/webfang/pull/3089))
- Name the recorded directory with the platform separator ([#3120](https://github.com/XaviCodeDev1000/webfang/pull/3120)) ([#3124](https://github.com/XaviCodeDev1000/webfang/pull/3124))
## [9.2.4] - 2026-11-25


### 🏗️ Architecture Improvements

- Recover Miri coverage with per-test gates in preflight ([#3031](https://github.com/XaviCodeDev1000/webfang/pull/3031))
- Harden AI layer boundaries and gate readiness ([#3029](https://github.com/XaviCodeDev1000/webfang/pull/3029))

### 🔧 Fixed

- Make connection-error snapshots platform-neutral ([#3033](https://github.com/XaviCodeDev1000/webfang/pull/3033))

### 🔧 Other

- Centralize resolver-payload redaction and repair nextest overrides ([#3036](https://github.com/XaviCodeDev1000/webfang/pull/3036))

### 🧪 Testing

- Gate two pre-existing Miri UB surfaces ([#3032](https://github.com/XaviCodeDev1000/webfang/pull/3032))
- Make the dropped-SYN probe deterministic ([#3034](https://github.com/XaviCodeDev1000/webfang/pull/3034))
- Gate both wreq client-builder tests under Miri ([#3040](https://github.com/XaviCodeDev1000/webfang/pull/3040))
## [9.2.3] - 2026-11-23


### 🏗️ Architecture Improvements

- Split schema_bridge, validation and state by seams (Ola 3 B1) ([#2975](https://github.com/XaviCodeDev1000/webfang/pull/2975))
- Split test_utils harness and cli/error tests by seams (Ola 3 B2) ([#2976](https://github.com/XaviCodeDev1000/webfang/pull/2976))
- Split scrape_flow and crawler args by seams (Ola 3 B3) ([#2977](https://github.com/XaviCodeDev1000/webfang/pull/2977))
- Split options_spec and vault_search by seams (Ola 3 B9) ([#2981](https://github.com/XaviCodeDev1000/webfang/pull/2981))
- Split batch_flow and the content entity by seams (Ola 3 B4) ([#2982](https://github.com/XaviCodeDev1000/webfang/pull/2982))
- Split discovery and sitemap_discovery by seams (Ola 3 B5) ([#2984](https://github.com/XaviCodeDev1000/webfang/pull/2984))
- Split ssrf and sqlite storage by seams (Ola 3 B7) ([#2990](https://github.com/XaviCodeDev1000/webfang/pull/2990))
- Split session and bounded_sink by seams (Ola 3 B6) ([#2991](https://github.com/XaviCodeDev1000/webfang/pull/2991))
- Split client inline tests into themed sibling files (Ola 3 B8) ([#2994](https://github.com/XaviCodeDev1000/webfang/pull/2994))
- Split session_pool and file_trace_layer by seams (Ola 3 B10b) ([#2983](https://github.com/XaviCodeDev1000/webfang/pull/2983))
- Split record_store and vector_exporter by seams (Ola 3 B10a) ([#2998](https://github.com/XaviCodeDev1000/webfang/pull/2998))
- Complete Ola 3 B8 splits for client, crawl repository and stream ([#2999](https://github.com/XaviCodeDev1000/webfang/pull/2999))

### 📖 Documentation

- Fix stale CrawlCheckpoint and EmbeddingPort claims ([#2997](https://github.com/XaviCodeDev1000/webfang/pull/2997))
- Remove stale reqwest and ONNX references from error docs ([#3001](https://github.com/XaviCodeDev1000/webfang/pull/3001))
- Add shared claim-manifest guard for doc truth ([#3004](https://github.com/XaviCodeDev1000/webfang/pull/3004))

### 📦 Dependencies

- Update Cargo.lock dependencies

### 🔧 Fixed

- Harden credential redaction and audit findings ([#3015](https://github.com/XaviCodeDev1000/webfang/pull/3015))

### 🔧 Other

- Disposition five R4 resilience findings from #3000 ([#3016](https://github.com/XaviCodeDev1000/webfang/pull/3016))
## [9.2.2] - 2026-11-22


### 🏗️ Architecture Improvements

- Split remote_embedding.rs by seams into a hub and nine modules ([#2950](https://github.com/XaviCodeDev1000/webfang/pull/2950))
- Split connect.rs by seams ([#2960](https://github.com/XaviCodeDev1000/webfang/pull/2960))

### 🔧 Fixed

- Classify body-stream failures through the single seam ([#2953](https://github.com/XaviCodeDev1000/webfang/pull/2953))
## [9.2.1] - 2026-11-21


### 🏗️ Architecture Improvements

- Extract exit_codes inline tests to a sibling file ([#2931](https://github.com/XaviCodeDev1000/webfang/pull/2931))
- Split five giant-function files by seam (part of #2584) ([#2934](https://github.com/XaviCodeDev1000/webfang/pull/2934))

### 🔧 Fixed

- Close ADR-0021 egress gaps with no_proxy and CONNECT proof ([#2920](https://github.com/XaviCodeDev1000/webfang/pull/2920))

### 🔧 Other

- Make English the only language across code, docs and CI ([#2922](https://github.com/XaviCodeDev1000/webfang/pull/2922))

### 🧪 Testing

- Prove explicit AI egress proxy behavior end to end ([#2913](https://github.com/XaviCodeDev1000/webfang/pull/2913))
## [9.2.0] - 2026-11-17


### 🎉 Added

- ADR-0021 Slice 3 — effective proxy posture, tracing and docs ([#2904](https://github.com/XaviCodeDev1000/webfang/pull/2904))
- ADR-0021 Slice 2 — proxy-aware LLM client wiring and 407 ([#2897](https://github.com/XaviCodeDev1000/webfang/pull/2897))

### 🏗️ Architecture Improvements

- Split metrics.rs and export.rs under the ~500-line rule (part of #2584) ([#2893](https://github.com/XaviCodeDev1000/webfang/pull/2893))
- Split sitemap_parser.rs under the ~500-line rule (part of #2584) ([#2896](https://github.com/XaviCodeDev1000/webfang/pull/2896))
- Split container tests and close Ola 2 policy decisions (part of #2584) ([#2900](https://github.com/XaviCodeDev1000/webfang/pull/2900))
- Extract wreq downloader tests into child modules (part of #2584) ([#2901](https://github.com/XaviCodeDev1000/webfang/pull/2901))

### 🔧 Fixed

- Reconcile batch input accounting ([#2886](https://github.com/XaviCodeDev1000/webfang/pull/2886))
## [9.1.0] - 2026-11-17


### 🎉 Added

- Make the Obscura L2 contract honest ([#2880](https://github.com/XaviCodeDev1000/webfang/pull/2880))
- Warn on no-render obscura builds in the hybrid preflight ([#2881](https://github.com/XaviCodeDev1000/webfang/pull/2881))
- ADR-0021 Slice 1 — proxy domain types with type-separated SSRF policies ([#2884](https://github.com/XaviCodeDev1000/webfang/pull/2884))

### 🏗️ Architecture Improvements

- Unify the LLM HTTP client builder behind one constructor ([#2878](https://github.com/XaviCodeDev1000/webfang/pull/2878))

### 🔧 Fixed

- Gate windows-only test import in js_strategy ([#2888](https://github.com/XaviCodeDev1000/webfang/pull/2888))
## [9.0.0] - 2026-11-16


### ⚠️ Breaking Changes

- Keep the classified transport cause on the scraper route ([#2860](https://github.com/XaviCodeDev1000/webfang/pull/2860))

### 🏗️ Architecture Improvements

- Split processor.rs and crawl_task.rs below their ratchet baselines ([#2827](https://github.com/XaviCodeDev1000/webfang/pull/2827)) ([#2856](https://github.com/XaviCodeDev1000/webfang/pull/2856))

### 📖 Documentation

- Remove retired SDD references from living docs and code comments ([#2855](https://github.com/XaviCodeDev1000/webfang/pull/2855))

### 🧪 Testing

- Pin the jitter ceiling, its mean rate, and the floor above concurrency one ([#2862](https://github.com/XaviCodeDev1000/webfang/pull/2862))
- Measure the jitter's pacing shape against five model limiters (lab T6) ([#2871](https://github.com/XaviCodeDev1000/webfang/pull/2871))
## [8.0.2] - 2026-11-16


### 🔧 Fixed

- Keep shutdown listener test clear of Miri sigaction ([#2845](https://github.com/XaviCodeDev1000/webfang/pull/2845)) ([#2852](https://github.com/XaviCodeDev1000/webfang/pull/2852))
## [8.0.1] - 2026-11-16


### 🏗️ Architecture Improvements

- Split mcp_server/server.rs under the ~500-line rule; entry out of the baseline ([#2830](https://github.com/XaviCodeDev1000/webfang/pull/2830))
- Unify the cause vocabulary with CrawlErrorCategory ([#2826](https://github.com/XaviCodeDev1000/webfang/pull/2826))
- Split waf_engine.rs into 7 modules by seam ([#2831](https://github.com/XaviCodeDev1000/webfang/pull/2831))

### 🔧 Fixed

- Stop a broken resolver from stalling a run like a WAF ([#2823](https://github.com/XaviCodeDev1000/webfang/pull/2823)) ([#2835](https://github.com/XaviCodeDev1000/webfang/pull/2835))
- Make connection-error snapshots platform-neutral ([#2843](https://github.com/XaviCodeDev1000/webfang/pull/2843))
## [8.0.0] - 2026-11-15


### ⚠️ Breaking Changes

- Carry the connection cause across the HttpError/CrawlError boundary ([#2784](https://github.com/XaviCodeDev1000/webfang/pull/2784)) ([#2803](https://github.com/XaviCodeDev1000/webfang/pull/2803))

### 🏗️ Architecture Improvements

- Extract the scraping handler test suite into sibling modules ([#2816](https://github.com/XaviCodeDev1000/webfang/pull/2816))
- Extract scraping production helpers into sibling modules ([#2818](https://github.com/XaviCodeDev1000/webfang/pull/2818))
- Split preflight.rs tests and extract field_book (part of #2584) ([#2800](https://github.com/XaviCodeDev1000/webfang/pull/2800))
- Split export_factory.rs under the ~500-line rule; entry out of the baseline ([#2810](https://github.com/XaviCodeDev1000/webfang/pull/2810))

### 🔧 Fixed

- Bound the chrome launch explicitly at 60s with launch observability ([#2793](https://github.com/XaviCodeDev1000/webfang/pull/2793)) ([#2802](https://github.com/XaviCodeDev1000/webfang/pull/2802))
- Reclaim a stranded jitter slot when a cancelled reservation is not the latest ([#2750](https://github.com/XaviCodeDev1000/webfang/pull/2750)) ([#2809](https://github.com/XaviCodeDev1000/webfang/pull/2809))

### 🔧 Other

- Retire the date_extractor parity test against legible ([#2801](https://github.com/XaviCodeDev1000/webfang/pull/2801))

### 🧪 Testing

- Gate the resume tests that reach copy_file_range, and declare the surface ([#2782](https://github.com/XaviCodeDev1000/webfang/pull/2782))
- Gate the peak-rss probe whose measurement Miri invalidates ([#2786](https://github.com/XaviCodeDev1000/webfang/pull/2786))
## [7.7.1] - 2026-11-13


### 🏗️ Architecture Improvements

- Move ForbiddenLiteral and its impls to ssrf_guard/forbidden_literal.rs ([#2774](https://github.com/XaviCodeDev1000/webfang/pull/2774))

### 🔧 CI/CD

- Install nasm for the cfg(windows) cross-lint — BoringSSL needs ASM_NASM ([#2773](https://github.com/XaviCodeDev1000/webfang/pull/2773))
## [7.7.0] - 2026-11-12


### 🎉 Added

- --jitter-ms — jitter ascendente del delay para romper la cadencia metronómica ([#2752](https://github.com/XaviCodeDev1000/webfang/pull/2752))

### 🏗️ Architecture Improvements

- Move the ssrf_guard IP classification block to classification.rs and ip_helpers.rs ([#2758](https://github.com/XaviCodeDev1000/webfang/pull/2758))

### 🔧 Fixed

- Keep the pacing when the jitter RNG cannot be seeded ([#2760](https://github.com/XaviCodeDev1000/webfang/pull/2760))

### 🧪 Testing

- Extract the >100KB WAF entropy rows so their Miri gate fits ([#2757](https://github.com/XaviCodeDev1000/webfang/pull/2757))
- Scope the shared spawn budget to the host platform, not per test ([#2761](https://github.com/XaviCodeDev1000/webfang/pull/2761))
## [7.6.6] - 2026-11-12


### 🏗️ Architecture Improvements

- Split the ssrf_guard.rs test module into six topic files ([#2745](https://github.com/XaviCodeDev1000/webfang/pull/2745))

### 🧪 Testing

- Bound ssrf_rfc1918_e2e spawns with the shared spawn latency budget ([#2732](https://github.com/XaviCodeDev1000/webfang/pull/2732))
- Bound the first backlog batch's spawns with the shared spawn latency budget ([#2734](https://github.com/XaviCodeDev1000/webfang/pull/2734))
- Bound budget_override spawns with the shared spawn latency budget ([#2731](https://github.com/XaviCodeDev1000/webfang/pull/2731))
- Bound the second backlog batch's spawns with the shared spawn latency budget ([#2736](https://github.com/XaviCodeDev1000/webfang/pull/2736))
- Bound the third backlog batch's spawns with the shared spawn latency budget ([#2735](https://github.com/XaviCodeDev1000/webfang/pull/2735))
- Bound batch_checkpoint spawns with the shared spawn latency budget ([#2733](https://github.com/XaviCodeDev1000/webfang/pull/2733))
- Give the SSRF row spawns a per-site latency budget, and gate batch_checkpoint's unix-only helpers ([#2748](https://github.com/XaviCodeDev1000/webfang/pull/2748))
## [7.6.5] - 2026-11-12


### 🏗️ Architecture Improvements

- Split ScraperError layer conversions into error/conversions.rs ([#2727](https://github.com/XaviCodeDev1000/webfang/pull/2727))

### 🧪 Testing

- Bound dry_run_fail_fast spawns with the shared spawn latency budget ([#2728](https://github.com/XaviCodeDev1000/webfang/pull/2728))
## [7.6.4] - 2026-11-12


### 🔧 Fixed

- Declare the seventh UB surface, the preflight process spawn ([#2725](https://github.com/XaviCodeDev1000/webfang/pull/2725))
## [7.6.3] - 2026-11-12


### 🏗️ Architecture Improvements

- Split ScraperError classification into error/classification.rs ([#2713](https://github.com/XaviCodeDev1000/webfang/pull/2713))

### 🧪 Testing

- Crawl_js timeout test distinguishes a mock transport failure from the timeout contract ([#2698](https://github.com/XaviCodeDev1000/webfang/pull/2698)) ([#2716](https://github.com/XaviCodeDev1000/webfang/pull/2716))
- Bound batch_test spawns with the shared spawn latency budget ([#2712](https://github.com/XaviCodeDev1000/webfang/pull/2712))
- Bound exit_code_integration spawns with the shared spawn latency budget ([#2714](https://github.com/XaviCodeDev1000/webfang/pull/2714))
## [7.6.2] - 2026-11-11


### 🏗️ Architecture Improvements

- Split the error.rs test module into five topic files ([#2702](https://github.com/XaviCodeDev1000/webfang/pull/2702))

### 📦 Dependencies

- Update Cargo.lock dependencies

### 🔧 Fixed

- Los spawns de los tests de CLI pasan por el presupuesto de latencia ([#2694](https://github.com/XaviCodeDev1000/webfang/pull/2694))
- El trace publica la correlación como traceparent W3C y el join con el export cierra ([#2699](https://github.com/XaviCodeDev1000/webfang/pull/2699))
- Gate the third lol_html entry point, and close the surface ([#2697](https://github.com/XaviCodeDev1000/webfang/pull/2697))
## [7.6.1] - 2026-11-11


### 🏗️ Architecture Improvements

- Extract engine termination tests into engine/tests_termination.rs and the shared base into engine/tests_common.rs ([#2688](https://github.com/XaviCodeDev1000/webfang/pull/2688))

### 🔧 Fixed

- Gate the two Miri (core) UB entry points found by the manual run ([#2692](https://github.com/XaviCodeDev1000/webfang/pull/2692))
## [7.6.0] - 2026-11-11


### 🎉 Added

- Update the resource row in place when its content changes ([#2675](https://github.com/XaviCodeDev1000/webfang/pull/2675))

### 🏗️ Architecture Improvements

- Extract engine budget tests into engine/tests_budget.rs ([#2661](https://github.com/XaviCodeDev1000/webfang/pull/2661))
- Extract engine autoscale and span tests into engine/tests_autoscale.rs and engine/tests_span.rs ([#2668](https://github.com/XaviCodeDev1000/webfang/pull/2668))

### 🔧 Fixed

- Make save_resource idempotent for the same URL and hash ([#2660](https://github.com/XaviCodeDev1000/webfang/pull/2660))
- Attribute the Miri lane's UB per test instead of aborting the lane ([#2674](https://github.com/XaviCodeDev1000/webfang/pull/2674))
- Production Bug Discovery deja de decir 'sin hallazgos' en corridas rojas ([#2670](https://github.com/XaviCodeDev1000/webfang/pull/2670))
## [7.5.1] - 2026-11-10


### 🏗️ Architecture Improvements

- Extract engine stall tests into engine/tests_stalled.rs ([#2653](https://github.com/XaviCodeDev1000/webfang/pull/2653))
- Extract engine pause tests into engine/tests_pause.rs ([#2657](https://github.com/XaviCodeDev1000/webfang/pull/2657))

### 📦 Dependencies

- Migrate rusqlite to 0.41.1 and replace deadpool-sqlite ([#2652](https://github.com/XaviCodeDev1000/webfang/pull/2652))
- Update Cargo.lock dependencies
## [7.5.0] - 2026-11-09


### 🎉 Added

- Batch checkpoint flush + resume under unified spool acquisition ([#2611](https://github.com/XaviCodeDev1000/webfang/pull/2611)) ([#2643](https://github.com/XaviCodeDev1000/webfang/pull/2643))

### 🏗️ Architecture Improvements

- Extract engine checkpoint tests into engine/tests/checkpoint.rs ([#2637](https://github.com/XaviCodeDev1000/webfang/pull/2637))
- Extract engine session-pool tests into engine/tests_pool.rs ([#2648](https://github.com/XaviCodeDev1000/webfang/pull/2648))

### 📦 Dependencies

- Upgrade rmcp 1.8.0 to 3.9.0 (RUSTSEC-2026-0462) ([#2642](https://github.com/XaviCodeDev1000/webfang/pull/2642))

### 🔧 Fixed

- Header synthesis covers caption, thead, ragged and uppercase tables (#2602, #2603) ([#2635](https://github.com/XaviCodeDev1000/webfang/pull/2635))
- Arm the real SSRF guard in registry keep-first tests ([#2626](https://github.com/XaviCodeDev1000/webfang/pull/2626)) ([#2634](https://github.com/XaviCodeDev1000/webfang/pull/2634))
## [7.4.0] - 2026-11-09


### 🎉 Added

- Webfang recover — stranded batch spool to markdown ([#2611](https://github.com/XaviCodeDev1000/webfang/pull/2611)) ([#2631](https://github.com/XaviCodeDev1000/webfang/pull/2631))

### 🏗️ Architecture Improvements

- Extract Engine builders into engine/build.rs ([#2628](https://github.com/XaviCodeDev1000/webfang/pull/2628))
## [7.3.4] - 2026-11-08


### 🏗️ Architecture Improvements

- Split the four Ola 0 batch 1 files under the ~500-line rule ([#2601](https://github.com/XaviCodeDev1000/webfang/pull/2601))
- Ola 0 batch 2 — four files under the ~500-line rule ([#2612](https://github.com/XaviCodeDev1000/webfang/pull/2612))
- Ola 0 batch 3 — four files under the ~500-line rule ([#2618](https://github.com/XaviCodeDev1000/webfang/pull/2618))
- Split engine.rs into six child modules under the ~500-line rule ([#2622](https://github.com/XaviCodeDev1000/webfang/pull/2622))
- Extract crawl-loop budget tests into engine/crawl_loop/tests.rs ([#2625](https://github.com/XaviCodeDev1000/webfang/pull/2625))

### 🔧 Fixed

- Preserve input wikilinks instead of rewriting them to broken links ([#2586](https://github.com/XaviCodeDev1000/webfang/pull/2586))
- Absolutize srcset URLs in the selector fragment ([#2592](https://github.com/XaviCodeDev1000/webfang/pull/2592))
- Title-less pages now read "Document: [host]" on every route ([#2595](https://github.com/XaviCodeDev1000/webfang/pull/2595))
- Synthesize a header row for headerless tables under --selector ([#2598](https://github.com/XaviCodeDev1000/webfang/pull/2598))

### 🧪 Testing

- Cover the selector-path branches that skip Readability ([#2589](https://github.com/XaviCodeDev1000/webfang/pull/2589))
## [7.3.3] - 2026-11-02


### 📦 Dependencies

- Update Cargo.lock dependencies

### 🔧 Fixed

- Update pulldown-cmark to 0.13.6 (RUSTSEC-2026-0433) ([#2578](https://github.com/XaviCodeDev1000/webfang/pull/2578))
## [7.3.2] - 2026-11-02


### 🔧 Fixed

- Absorb the transient class — hermetic ssrf redirect test + gate API retry ([#2562](https://github.com/XaviCodeDev1000/webfang/pull/2562))
- Date is the publication date, never the scrape date ([#2567](https://github.com/XaviCodeDev1000/webfang/pull/2567)): when a page declares no date the frontmatter now omits the `date:` line instead of writing the scrape day, so consumers must treat the field as optional
## [7.3.1] - 2026-11-01


### 📦 Dependencies

- legible 0.4.3 → 0.5.1: the JSON-LD article gate is now an exact type list instead of an unanchored regex, so a block typed `ArticleComment` (or anything merely *containing* one of the 19 names) no longer supplies the page's `date`, title or byline; a string `author` now yields `author:` ([#2543](https://github.com/XaviCodeDev1000/webfang/pull/2543))
## [7.3.0] - 2026-11-01


### 🎉 Added

- --selector converts matched elements directly, without Readability ([#2541](https://github.com/XaviCodeDev1000/webfang/pull/2541)): the content is the matched elements, `title` and `date` come from the whole document, and `excerpt` is empty

### 🏗️ Architecture Improvements

- Collapse HTML→Markdown onto a single MarkdownConverter port backed by htmd ([#2503](https://github.com/XaviCodeDev1000/webfang/pull/2503))

### 📦 Dependencies

- Update Cargo.lock dependencies

### 🔧 Fixed

- The sitemap parser's fetch client honors --timeout-secs ([#2507](https://github.com/XaviCodeDev1000/webfang/pull/2507))
- Pin direct egress — ignore the proxy environment ([#2547](https://github.com/XaviCodeDev1000/webfang/pull/2547))
- --selector keeps the page date ([#2548](https://github.com/XaviCodeDev1000/webfang/pull/2548))

### 🧪 Testing

- Single-source the budget epilogue and pin the crawl timeout keyword ([#2516](https://github.com/XaviCodeDev1000/webfang/pull/2516))
- Differentiate the twin batch timeout tests — partial-failure contract ([#2517](https://github.com/XaviCodeDev1000/webfang/pull/2517)) ([#2525](https://github.com/XaviCodeDev1000/webfang/pull/2525))
- Class sweep — convert residual wall-clock asserts to observable outcomes ([#2537](https://github.com/XaviCodeDev1000/webfang/pull/2537))
## [7.2.0] - 2026-10-29


### 🎉 Added

- Emit chunk byte range in VectorRecord ([#2460](https://github.com/XaviCodeDev1000/webfang/pull/2460))
- Vault search results expose the persisted chunk locators ([#2470](https://github.com/XaviCodeDev1000/webfang/pull/2470))
- Convert_html_to_markdown returns a block-level source map ([#2471](https://github.com/XaviCodeDev1000/webfang/pull/2471))

### 🏗️ Architecture Improvements

- Prune StateStorePort::load, the port surface is get_state_path alone ([#2492](https://github.com/XaviCodeDev1000/webfang/pull/2492))

### 🧪 Testing

- Resolve the chromium binary through the shared harness ([#2264](https://github.com/XaviCodeDev1000/webfang/pull/2264)) ([#2463](https://github.com/XaviCodeDev1000/webfang/pull/2463))
- The three remaining crash-matrix rows — writer death, network partition, permit panic safety ([#2462](https://github.com/XaviCodeDev1000/webfang/pull/2462))
- Assert observable contracts instead of wall clocks in the CLI timeout tests ([#2498](https://github.com/XaviCodeDev1000/webfang/pull/2498))
## [7.1.0] - 2026-10-28


### 🎉 Added

- Byte-span locators in TextChunker and vault index ([#2451](https://github.com/XaviCodeDev1000/webfang/pull/2451))

### 🔧 Fixed

- VectorRecord carries embedding provenance and chunk position ([#2443](https://github.com/XaviCodeDev1000/webfang/pull/2443))
## [7.0.0] - 2026-10-28


### ⚠️ Breaking Changes

- Skipped_non_utf8 travels in the export outcome ([#2391](https://github.com/XaviCodeDev1000/webfang/pull/2391))

### 🏗️ Architecture Improvements

- One lock-poisoning policy ([#2353](https://github.com/XaviCodeDev1000/webfang/pull/2353)) ([#2363](https://github.com/XaviCodeDev1000/webfang/pull/2363))
- Delete four dead abstraction seams ([#2351](https://github.com/XaviCodeDev1000/webfang/pull/2351)) ([#2362](https://github.com/XaviCodeDev1000/webfang/pull/2362))

### 📦 Dependencies

- Rust 1.91.1 + cargo-nextest 0.9.131, flaky-result=fail y perfiles con inherits ([#2306](https://github.com/XaviCodeDev1000/webfang/pull/2306)) ([#2310](https://github.com/XaviCodeDev1000/webfang/pull/2310))

### 🔧 Fixed

- --clean-ai observes cancellation during cleaning (#2270, #2269) ([#2325](https://github.com/XaviCodeDev1000/webfang/pull/2325))
- Stop building the webfang binary inside every test process ([#2336](https://github.com/XaviCodeDev1000/webfang/pull/2336))
- Bound the crawl loop and split the pause watchdog ([#2313](https://github.com/XaviCodeDev1000/webfang/pull/2313)) ([#2339](https://github.com/XaviCodeDev1000/webfang/pull/2339))
- Type batch concurrency as NonZeroUsize ([#2366](https://github.com/XaviCodeDev1000/webfang/pull/2366))
- Warn on stderr when a malformed platform config degrades ([#2378](https://github.com/XaviCodeDev1000/webfang/pull/2378))
- Serialize the clap env poison window against sibling parses ([#2350](https://github.com/XaviCodeDev1000/webfang/pull/2350))

### 🔧 Other

- Document redact_path contract (global prefix + bounded run) ([#2375](https://github.com/XaviCodeDev1000/webfang/pull/2375))
- Deduplicate jsonl_exporter/checkpoint self-clones (issue #1757) ([#2382](https://github.com/XaviCodeDev1000/webfang/pull/2382))
- Cerrar los follow-ups de #2313 (resultados parciales, test e2e, bound único, watchdog configurable) ([#2383](https://github.com/XaviCodeDev1000/webfang/pull/2383))
- Drop the discarded checksum index from JsonlSession::open ([#2411](https://github.com/XaviCodeDev1000/webfang/pull/2411))
- Restore crate-root deny order defeated by clippy::style group mention ([#2403](https://github.com/XaviCodeDev1000/webfang/pull/2403))
- Enforce deliberate tokio::spawn via clippy disallowed-methods ([#2385](https://github.com/XaviCodeDev1000/webfang/pull/2385))
- Centralize panic lints in workspace lints and cover MCP bins ([#2369](https://github.com/XaviCodeDev1000/webfang/pull/2369))
- Remove dead preflight-note replay machinery ([#2381](https://github.com/XaviCodeDev1000/webfang/pull/2381))

### 🧪 Testing

- Give pacing lower bounds 10% slack ([#2394](https://github.com/XaviCodeDev1000/webfang/pull/2394)) ([#2400](https://github.com/XaviCodeDev1000/webfang/pull/2400))
- Assert the observation, not the clock, in the zero-cost burst permit test ([#2401](https://github.com/XaviCodeDev1000/webfang/pull/2401))
- Batch_test flake family — per-attempt junit on every lane + kill-on-budget spawn ([#2408](https://github.com/XaviCodeDev1000/webfang/pull/2408))
- Pin AlreadyCommitted as a library-level resume guarantee ([#2420](https://github.com/XaviCodeDev1000/webfang/pull/2420))
## [6.0.0] - 2026-10-24

### ⚠ BREAKING CHANGES

- El seam del StateStorePort se poda a los métodos con caller: se removieron `StateStorePort::load_or_default` (requerido) y `StateStorePort::load_for_export` (provisto) del trait público. Los implementadores externos del trait deben quitar `load_or_default`; los callers del método provisto deben usar `load()` y mapear el error. ([#2243](https://github.com/XaviCodeDev1000/webfang/pull/2262))

### 🏗️ Architecture Improvements

- El grafo deja de llevar lo que no se usa (#1799, #1797, #1796) ([#2256](https://github.com/XaviCodeDev1000/webfang/pull/2256))

### 📖 Documentation

- El runbook de recuperación de WAL/SQLite y la nota de obscura (#1826, #1609) ([#2254](https://github.com/XaviCodeDev1000/webfang/pull/2254))

### 🔧 Fixed

- Redact_path normaliza el separador del host en los snapshots de export ([#2276](https://github.com/XaviCodeDev1000/webfang/pull/2276)) ([#2303](https://github.com/XaviCodeDev1000/webfang/pull/2303))
- Download_assets deja de pasar el path del host como regex de insta ([#2302](https://github.com/XaviCodeDev1000/webfang/pull/2302)) ([#2304](https://github.com/XaviCodeDev1000/webfang/pull/2304))
- La familia 0.0.0.0/8 y los prefijos NAT64 no canonicos quedan denegados ([#1965](https://github.com/XaviCodeDev1000/webfang/pull/1965)) ([#2226](https://github.com/XaviCodeDev1000/webfang/pull/2226))
- ISATAP y la forma IPv4-compatible alinean las tres rutas del guard ([#2236](https://github.com/XaviCodeDev1000/webfang/pull/2236))
- Un JSONL no-UTF8 degrada y saltea en vez de abortar el export ([#1812](https://github.com/XaviCodeDev1000/webfang/pull/1812)) ([#2230](https://github.com/XaviCodeDev1000/webfang/pull/2230))
- El export cancelado observa su token y no persiste estado parcial ([#2244](https://github.com/XaviCodeDev1000/webfang/pull/2244)) ([#2268](https://github.com/XaviCodeDev1000/webfang/pull/2268))
- El veredicto Unknown de obscura nombra el mínimo esperado ([#1710](https://github.com/XaviCodeDev1000/webfang/pull/1710)) ([#2253](https://github.com/XaviCodeDev1000/webfang/pull/2253))
- La lane de UB deja de saltarse árboles de test y tiene un guard de invariantes ([#2235](https://github.com/XaviCodeDev1000/webfang/pull/2235)) ([#2255](https://github.com/XaviCodeDev1000/webfang/pull/2255))
- La cola del export se lee entera sin perder el final ([#2237](https://github.com/XaviCodeDev1000/webfang/pull/2237)) ([#2261](https://github.com/XaviCodeDev1000/webfang/pull/2261))
- Los falsos verdes de test mueren con diagnóstico en vez de colgar en verde (#2066, #1816, #1834) ([#2252](https://github.com/XaviCodeDev1000/webfang/pull/2252))
- La superficie del servidor MCP dice lo que hace (#1815, #1837, #2193) ([#2257](https://github.com/XaviCodeDev1000/webfang/pull/2257))

### 🔧 Other

- Los helpers de arrange se comparten y el ratchet baja a la medicion ([#1757](https://github.com/XaviCodeDev1000/webfang/pull/1757)) ([#2260](https://github.com/XaviCodeDev1000/webfang/pull/2260))
- El export MCP expone el conteo de lineas saltadas ([#2238](https://github.com/XaviCodeDev1000/webfang/pull/2238)) ([#2259](https://github.com/XaviCodeDev1000/webfang/pull/2259))
## [5.0.0] - 2026-10-21


### ⚠️ Breaking Changes

- Retira --enable-ai de los dos binarios MCP ([#2145](https://github.com/XaviCode1000/webfang/pull/2145))
- Retira los shims de migración de ONNX

### 🏗️ Architecture Improvements

- La rama inalcanzable de la ladder de termination source ([#1836](https://github.com/XaviCode1000/webfang/pull/1836)) ([#2195](https://github.com/XaviCode1000/webfang/pull/2195))
- Colapsar Tier2EmbeddingPort a un newtype y borrar LocalEmbeddingPort ([#2154](https://github.com/XaviCode1000/webfang/pull/2154))

### 🔧 Fixed

- Show and doctor report the effective embeddings provider, not a retired local model ([#2161](https://github.com/XaviCode1000/webfang/pull/2161))
- La constante del hatch SSRF vive en domain, no se reexporta desde application (Ola 3, S3) ([#2164](https://github.com/XaviCode1000/webfang/pull/2164))
- La semántica de --offline dice lo que el guard hace ([#2178](https://github.com/XaviCode1000/webfang/pull/2178))
- La exención de loopback no viaja por un prefijo de traducción ([#1965](https://github.com/XaviCode1000/webfang/pull/1965)) ([#2185](https://github.com/XaviCode1000/webfang/pull/2185))
- Un registro de termination source rechazado no detiene la corrida ([#1835](https://github.com/XaviCode1000/webfang/pull/1835)) ([#2194](https://github.com/XaviCode1000/webfang/pull/2194))
- Gatea la trampa Tree Borrows de servo_arc en el test de outcome ([#2187](https://github.com/XaviCode1000/webfang/pull/2187)) ([#2211](https://github.com/XaviCode1000/webfang/pull/2211))
- Aserta el evento de pacing en vez del reloj de pared ([#1962](https://github.com/XaviCode1000/webfang/pull/1962)) ([#2213](https://github.com/XaviCode1000/webfang/pull/2213))
- Gatea la trampa FFI TLS_method en los cuatro tests de connect ([#2212](https://github.com/XaviCode1000/webfang/pull/2212)) ([#2216](https://github.com/XaviCode1000/webfang/pull/2216))

### 🔧 Other

- Subir el pin mínimo de obscura a 0.2.5 ([#1710](https://github.com/XaviCode1000/webfang/pull/1710)) ([#2186](https://github.com/XaviCode1000/webfang/pull/2186))
## [4.0.1] - 2026-10-20


### 📖 Documentation

- Retira las afirmaciones en presente sobre la feature `ai` ([#2122](https://github.com/XaviCode1000/webfang/pull/2122)) ([#2124](https://github.com/XaviCode1000/webfang/pull/2124))
## [4.0.0] - 2026-10-20


### ⚠️ Breaking Changes

- Eliminar ProviderKind::LocalOnnx

### 🔧 Fixed

- Los mensajes de SemanticError dejan de nombrar ONNX ([#2108](https://github.com/XaviCode1000/webfang/pull/2108))
## [3.0.1] - 2026-10-20


### 🔧 Other

- Cerrar las referencias muertas al stack ONNX en codecov y mcp ([#2096](https://github.com/XaviCode1000/webfang/pull/2096))
## [3.0.0] - 2026-10-19

### ⚠️ Breaking Changes

- Retirar la feature Cargo `ai` y el crate `webfang_ai` (ADR-0004 paso 6) ([#2072](https://github.com/XaviCode1000/webfang/pull/2072))
- El aviso de ONNX describe la retirada ya ejecutada ([#2078](https://github.com/XaviCode1000/webfang/pull/2078))

### 🔧 Fixed

- Assert the measured spawn waits and wait for the pending SIGKILL ([#2065](https://github.com/XaviCode1000/webfang/pull/2065))

## [2.13.0] - 2026-10-18


### 🎉 Added

- Tramo D del ADR-0004 — cleaner sobre EmbeddingPort ([#2041](https://github.com/XaviCode1000/webfang/pull/2041))

## [2.12.0] - 2026-10-17


### 🎉 Added

- Aviso de deprecacion de ONNX local, aviso de umbral huerfano y guia de migracion (ADR-0004 paso 5) ([#2001](https://github.com/XaviCode1000/webfang/pull/2001))

### 📖 Documentation

- Cerrar los 39 links privados rotos ([#2010](https://github.com/XaviCode1000/webfang/pull/2010))
- Pines de versión y atestaciones veraces, capítulos huérfanos reclasificados ([#2012](https://github.com/XaviCode1000/webfang/pull/2012))

### 🔧 Other

- Declare rustdoc allow-by-default lints and deny missing_docs in benchmark ([#2014](https://github.com/XaviCode1000/webfang/pull/2014))
## [2.11.0] - 2026-10-15


### 🎉 Added

- Connect/doctor/show, flujo de configuracion facil (ADR-0004 paso 4) ([#1990](https://github.com/XaviCode1000/webfang/pull/1990))

### 📦 Dependencies

- Update Cargo.lock dependencies
## [2.10.1] - 2026-10-13


### 🏗️ Architecture Improvements

- Tier 2 semántico sobre EmbeddingPort (ADR-0004 slice 1) ([#1978](https://github.com/XaviCode1000/webfang/pull/1978))
- Tier 2 semántico sobre EmbeddingPort + consentimiento explícito (ADR-0004 slices 2/3) ([#1983](https://github.com/XaviCode1000/webfang/pull/1983))

### 📦 Dependencies

- Update Cargo.lock dependencies

### 🧪 Testing

- Cubrir la costura lookup→scan de B2 con resolver determinista (ADR-0004) ([#1988](https://github.com/XaviCode1000/webfang/pull/1988))
## [2.10.0] - 2026-10-11


### 🎉 Added

- Thread the provider NetworkPolicy to the embedding client (B2, slice 2) ([#1966](https://github.com/XaviCode1000/webfang/pull/1966))
## [2.9.0] - 2026-10-10


### 🎉 Added

- Per-provider network allowlist policy (B2, slice 1) ([#1957](https://github.com/XaviCode1000/webfang/pull/1957))

### 🔧 Fixed

- Honor Retry-After in both RFC 9110 forms on the embedding adapter ([#1948](https://github.com/XaviCode1000/webfang/pull/1948))
- Route elastic ingestion exits through the canonical classify machinery ([#1955](https://github.com/XaviCode1000/webfang/pull/1955))
- Bound a server-requested Retry-After so one header cannot hang the adapter ([#1960](https://github.com/XaviCode1000/webfang/pull/1960))
## [2.8.0] - 2026-10-09


### 🎉 Added

- Ungate the semantic cleaner and its CLI flags (ADR-0004 slice C)
- Allow an explicitly anonymous provider endpoint (B1)

### 🏗️ Architecture Improvements

- One shared harness for capturing tracing events ([#1945](https://github.com/XaviCode1000/webfang/pull/1945))

### 🔧 Fixed

- A panicked ingestion task no longer drains as success ([#1943](https://github.com/XaviCode1000/webfang/pull/1943))

### 🧪 Testing

- Assert the full anonymous-completion message, drop tautologies
- Deduplicate the wiremock embeddings mount to clear the ratchet
## [2.7.3] - 2026-10-08


### 🏗️ Architecture Improvements

- Embed the semantic cleaner through EmbeddingPort ([#1927](https://github.com/XaviCode1000/webfang/pull/1927))
## [2.7.2] - 2026-10-08


### 🏗️ Architecture Improvements

- Split the `ai` feature gate down to submodule level ([#1922](https://github.com/XaviCode1000/webfang/pull/1922))
## [2.7.1] - 2026-10-06


### 🏗️ Architecture Improvements

- Extract shared JSONL-metadata helper in scraping handler ([#1892](https://github.com/XaviCode1000/webfang/pull/1892))
- Share handler test setup across handler modules ([#1905](https://github.com/XaviCode1000/webfang/pull/1905))
- Share JSON-RPC test client in tests/common ([#1906](https://github.com/XaviCode1000/webfang/pull/1906))
- Remove dead duplicate infrastructure/llm/validation.rs ([#1876](https://github.com/XaviCode1000/webfang/pull/1876))
- Extract test-arrange helpers ([#1895](https://github.com/XaviCode1000/webfang/pull/1895))
- Extract record-write helper in FileTraceLayer ([#1897](https://github.com/XaviCode1000/webfang/pull/1897))
- Share export_batch outcome helper between JSONL and vector exporters ([#1898](https://github.com/XaviCode1000/webfang/pull/1898))
- Extract session-builder helper in engine ([#1900](https://github.com/XaviCode1000/webfang/pull/1900))
- Share WafVerdict fixtures via domain test builders ([#1901](https://github.com/XaviCode1000/webfang/pull/1901))
- Add test-fixture builder for constructor ([#1902](https://github.com/XaviCode1000/webfang/pull/1902))
- Add args spec-convention assertions and options fixtures ([#1904](https://github.com/XaviCode1000/webfang/pull/1904))
- Table-driven error-channel tests ([#1907](https://github.com/XaviCode1000/webfang/pull/1907))
- Add arrange helpers for behavioral CLI tests ([#1908](https://github.com/XaviCode1000/webfang/pull/1908))
- Add sitemap test-arrange helpers ([#1909](https://github.com/XaviCode1000/webfang/pull/1909))
- Add arrange helpers in scraper_service tests ([#1910](https://github.com/XaviCode1000/webfang/pull/1910))

### 🔧 Fixed

- Argument validation fails open on four flags ([#1865](https://github.com/XaviCode1000/webfang/pull/1865))
## [2.7.0] - 2026-10-06


### 🎉 Added

- Add --retention-days to prune exports and the vault DB ([#1860](https://github.com/XaviCode1000/webfang/pull/1860))

### 🔧 Fixed

- Dispatch credential resolution and export work off the tokio runtime (slice B of #1814) ([#1857](https://github.com/XaviCode1000/webfang/pull/1857))
- Gate residual Miri copy_file_range trap and race-proof json-logging init test ([#1864](https://github.com/XaviCode1000/webfang/pull/1864))
- Bound recursive sitemap aggregate memory and drop double buffering ([#1848](https://github.com/XaviCode1000/webfang/pull/1848))
## [2.6.5] - 2026-10-04


### 🔧 Fixed

- Remove dormant user-agent fetch egress, document dataflow ([#1845](https://github.com/XaviCode1000/webfang/pull/1845))
- Propagate subscriber and trace-file init failures (issue #1814 slice A) ([#1846](https://github.com/XaviCode1000/webfang/pull/1846))
## [2.6.4] - 2026-10-04


### 🔧 Fixed

- DNS and TLS transport failures classify as network (exit 69), not internal fatal ([#1838](https://github.com/XaviCode1000/webfang/pull/1838))
- Three quality gates cannot see what they claim to check ([#1840](https://github.com/XaviCode1000/webfang/pull/1840))
- Drain on Windows console close/logoff/shutdown and set the console to UTF-8 ([#1810](https://github.com/XaviCode1000/webfang/pull/1810))
## [2.6.3] - 2026-10-04


### 🔧 Fixed

- Propagate export exit code from batch export phase ([#1830](https://github.com/XaviCode1000/webfang/pull/1830))
## [2.6.2] - 2026-10-04


### 🔧 Fixed

- Assert the granite-97m RSS budget per engine spec ([#1576](https://github.com/XaviCode1000/webfang/pull/1576)) ([#1806](https://github.com/XaviCode1000/webfang/pull/1806))

### 🧪 Testing

- Quarantine the mock fan-out timing benchmark ([#1561](https://github.com/XaviCode1000/webfang/pull/1561)) ([#1803](https://github.com/XaviCode1000/webfang/pull/1803))
## [2.6.1] - 2026-10-03


### 🔧 Fixed

- Make the MCP auth leak capture deterministic ([#1778](https://github.com/XaviCode1000/webfang/pull/1778)) ([#1793](https://github.com/XaviCode1000/webfang/pull/1793))
- Make unit-test path assumptions Windows-safe ([#1775](https://github.com/XaviCode1000/webfang/pull/1775))
- Normalize the path separator after a redaction token ([#1780](https://github.com/XaviCode1000/webfang/pull/1780))
- Bound the batch spawn latency instead of burning nextest's terminate-after ([#1697](https://github.com/XaviCode1000/webfang/pull/1697)) ([#1783](https://github.com/XaviCode1000/webfang/pull/1783))
- Dar a los observadores del guard SSRF el lock que ya toman los mutadores ([#1788](https://github.com/XaviCode1000/webfang/pull/1788)) ([#1791](https://github.com/XaviCode1000/webfang/pull/1791))
- Gate the copy_file_range(326) Miri trap in the backup tests ([#1794](https://github.com/XaviCode1000/webfang/pull/1794))
- Budget the spawn budget for batch_empty_stdin_exits_64 ([#1697](https://github.com/XaviCode1000/webfang/pull/1697)) ([#1800](https://github.com/XaviCode1000/webfang/pull/1800))
## [2.6.0] - 2026-10-02


### 🎉 Added

- Make the metrics snapshot answer the SLO questions
- Make the inference pool's dispatch and occupancy observable

### 🏗️ Architecture Improvements

- Consolidate the MCP test harness scaffolding in common
- Mark the three enums that grow as non_exhaustive
- Collapse the repeated #1615 guard blocks behind one-line helpers
- Collapse the last long-form #1615 entry-guard comment blocks

### 📖 Documentation

- Say out loud that a routable bind carries the bearer token in cleartext

### 🔧 Fixed

- Bound the results one session retains, and refuse an over-budget run
- Mount the rate limiter inside auth, keyed per credential
- Refuse token-less traffic by default instead of passing it
- Stop dropping the advertised-default overrides the router serves
- Stop the tool descriptions advertising controls the tools lack
- Say so, in the schema, that max_pages and single_page do nothing
- Declare the export wire names instead of letting three spellings drift
- Stop every handler span from recording the whole tool params
- Carry the prompt-injection boundary onto the exported file, and gate the policy's reachability
- Resolve the constant_time_eq rustdoc link across the crate boundary
- Keep the bearer token out of Debug output and off a short-circuiting compare
- Compile the LLM SSRF kill-switch out of production builds
- Put the SSRF layer-2 literal guard at the fetch port, not the call sites
- Stop the WAF entropy rules blocking on every non-200, and stop publishing their thresholds
- Reclaim and disclose the batch capture spool a crashed run left behind

### 🧪 Testing

- Pin the seven bridged input schemas and resolve what rmcp normalizes
- Pin the compatibility boundary of every bridged tool
- Name the error channel the inert max_pages bound travels on
- Make the public-surface policy machine-checked
- Report how many surface rows moved, not a net delta
- Record the provenance sidecar in the four export snapshots
- Name the #1615 regression rows after the issue
## [2.5.0] - 2026-10-01


### 🎉 Added

- Echo the caller's JSON-RPC id in a contained panic

### 🏗️ Architecture Improvements

- Dedupe test scaffolding under the shared harness ([#1613](https://github.com/XaviCode1000/webfang/pull/1613))

### 🔧 Fixed

- Separate SSRF policy, DNS, and caller-input failures
- Report serialization and URI-dispatch failures as tool errors
- Give every rejection a stable machine-readable reason
- Complete the reason taxonomy and republish the contract table
- Gate the axtree test_support import like its users

### 🧪 Testing

- Pin the rmcp error-channel mapping on a real transport
## [2.4.3] - 2026-10-01


### 🔧 Fixed

- Deny await_holding_lock in the three lock-holding modules that lacked it
- Neutralize NTFS hazards in derived download filenames
- Cap the synthesized fallback name at the component limit
- An unreadable config must not degrade silently, and an explicit override must exist

### 🧪 Testing

- Add real-model AI phase profile bench

### 🔧 Fixed

- Resolve the webfang binary through CARGO_TARGET_DIR in the compatibility harness ([#1746](https://github.com/XaviCode1000/webfang/pull/1746))
- Dispatch the tag of a squash-merged Release PR ([#1749](https://github.com/XaviCode1000/webfang/pull/1749))
- Fail the support-line drift gate closed and make the render check read-only ([#1752](https://github.com/XaviCode1000/webfang/pull/1752))
- Degrade ConfigDefaults::load silently on any IO error ([#1739](https://github.com/XaviCode1000/webfang/pull/1739))
- Path and filename validation written for POSIX, wrong on NTFS/APFS ([#1741](https://github.com/XaviCode1000/webfang/pull/1741))
- CI health Observer opens tracking issues for pull_request runs ([#1742](https://github.com/XaviCode1000/webfang/pull/1742))
- Enforce the compat migration contract with version markers and backup-first rewrites ([#1745](https://github.com/XaviCode1000/webfang/pull/1745))
- Sign and attest release artifacts with keyless cosign ([#1747](https://github.com/XaviCode1000/webfang/pull/1747))

### 🏗️ Architecture Improvements

- Extract batch, discovery and exit-code phases from the orchestrator ([#1750](https://github.com/XaviCode1000/webfang/pull/1750))

### ⚡ Performance

- Profile AI phases with a real model — the mock overestimated inference ~6x ([#1744](https://github.com/XaviCode1000/webfang/pull/1744))

### 🧪 Testing

- Deduplicate the AI test fixture — the ratchet regains teeth ([#1740](https://github.com/XaviCode1000/webfang/pull/1740))

### 📖 Documentation

- Document the real install and uninstall path ([#1743](https://github.com/XaviCode1000/webfang/pull/1743))
- State the branch-topology check is enforcing, not warn-only ([#1751](https://github.com/XaviCode1000/webfang/pull/1751))

## [2.4.2] - 2026-09-30


### 📖 Documentation

- Publish the error channel decision table (EC-01) ([#1716](https://github.com/XaviCode1000/webfang/pull/1716))
## [2.4.1] - 2026-09-29


### 📦 Dependencies

- Sync wreq/wreq-util RCs + rename boring2→btls en docs ([#1706](https://github.com/XaviCode1000/webfang/pull/1706))

### 🔧 Fixed

- Shed surplus initialize sessions with a bounded admission cap ([#1664](https://github.com/XaviCode1000/webfang/pull/1664))
- Charge the session cap for unusable session ids, bound the knobs ([#1672](https://github.com/XaviCode1000/webfang/pull/1672))

### 🔧 Other

- Record why the test harness header stays bare and unwrapped
- Unify redact_nondeterministic and add the <TRACE_ID> rule
## [2.4.0] - 2026-09-28


### 🎉 Added

- P0-001 N=4 rollout — default AI engine to Pool ([#1568](https://github.com/XaviCode1000/webfang/pull/1568))
- Erase AI engine seam — vault/Tier-2 in Pool + MCP engine flip ([#1569](https://github.com/XaviCode1000/webfang/pull/1569)) ([#1571](https://github.com/XaviCode1000/webfang/pull/1571))
- Honor WEBFANG_CONFIG, and delete the duplicate config resolver

### 🏗️ Architecture Improvements

- Unify operational error events through log_scrape_error (OBS P0) ([#1606](https://github.com/XaviCode1000/webfang/pull/1606))

### 🔧 Fixed

- Canonical export-root path gate for output_dir and checkpoint_dir ([#1593](https://github.com/XaviCode1000/webfang/pull/1593))
- Route every MCP output through provenance wrapper (UntrustedContent) ([#1602](https://github.com/XaviCode1000/webfang/pull/1602))
- Platform-aware absolute classification in the path gate ([#1608](https://github.com/XaviCode1000/webfang/pull/1608)) ([#1629](https://github.com/XaviCode1000/webfang/pull/1629))
- Contain a panicking tool handler instead of killing the session worker ([#1632](https://github.com/XaviCode1000/webfang/pull/1632))
- Bound the panic payload, document its scope, and record contained panics on stdio ([#1645](https://github.com/XaviCode1000/webfang/pull/1645))
- Cap scrape_batch urls and stdio input frame (#1611 F7)
- Report a refused stdin frame regardless of which select arm wins
- Refuse an oversize stdin frame BEFORE dispatch, not after
- Gate 200k-iteration probe test under cfg(miri) ([#1552](https://github.com/XaviCode1000/webfang/pull/1552)) ([#1553](https://github.com/XaviCode1000/webfang/pull/1553))
- Gate ports.rs fallback-fetch tests under cfg(miri) ([#1555](https://github.com/XaviCode1000/webfang/pull/1555)) ([#1556](https://github.com/XaviCode1000/webfang/pull/1556))
- Gate soak_unique_domains_stays_bounded under cfg(miri) ([#1557](https://github.com/XaviCode1000/webfang/pull/1557)) ([#1558](https://github.com/XaviCode1000/webfang/pull/1558))
- Gate four llm_wire remote-embedding tests under cfg(miri) ([#1560](https://github.com/XaviCode1000/webfang/pull/1560)) ([#1562](https://github.com/XaviCode1000/webfang/pull/1562))
- Gate Miri-unsupported wreq-client tests (llm_wire + sitemap_discovery) ([#1564](https://github.com/XaviCode1000/webfang/pull/1564))
- Bound sitemap future recursion depth ([#1570](https://github.com/XaviCode1000/webfang/pull/1570))
- Resolve newer-clippy and rustdoc gate failures ([#1572](https://github.com/XaviCode1000/webfang/pull/1572)) ([#1574](https://github.com/XaviCode1000/webfang/pull/1574))
- Require exact "1" for the SSRF entry disable hatch ([#1578](https://github.com/XaviCode1000/webfang/pull/1578))
- Reject forbidden literal-IP targets in the asset download chain ([#1590](https://github.com/XaviCode1000/webfang/pull/1590))
- Surface stale-state signals and preserve pre-migration backups ([#1592](https://github.com/XaviCode1000/webfang/pull/1592))
- Content boundary hardening - export_file sanitization, discovery filter symmetry, WAF pattern off-channel ([#1603](https://github.com/XaviCode1000/webfang/pull/1603))
- Enforce max-pages budget on sitemap dispatch path ([#1620](https://github.com/XaviCode1000/webfang/pull/1620))
- Cross-platform-safe filename, path and URL validation ([#1608](https://github.com/XaviCode1000/webfang/pull/1608)) ([#1627](https://github.com/XaviCode1000/webfang/pull/1627))
- Windows/macOS runtime fixes from first real CI execution ([#1608](https://github.com/XaviCode1000/webfang/pull/1608)) ([#1628](https://github.com/XaviCode1000/webfang/pull/1628))
- Wire the last two cache-path call sites to the platform helper; fix Windows-only test fixtures ([#1608](https://github.com/XaviCode1000/webfang/pull/1608)) ([#1630](https://github.com/XaviCode1000/webfang/pull/1630))
- Serialize extra_metadata via BTreeMap for byte-stable JSONL ([#1625](https://github.com/XaviCode1000/webfang/pull/1625))
- Collapse the I/O error layer with the network failure, not after it

### 🔧 Other

- Merge PR #1654 — MCP admission caps for urls and stdin
- Replace weak asserts, deflake timing bounds, and fix docs drift ([#1596](https://github.com/XaviCode1000/webfang/pull/1596))
- Drop the now-unused dirs dep, and document WEBFANG_CONFIG

### 🧪 Testing

- Migrate remaining test files to tests/common harness ([#1598](https://github.com/XaviCode1000/webfang/pull/1598))
- Unblock the advisory crossplatform lane — signal-lifecycle gating + trybuild timeout ([#1636](https://github.com/XaviCode1000/webfang/pull/1636))
- Make the integration suite and its harness OS-independent
## [2.3.1] - 2026-09-23


### 🔧 Other

- Hygiene trio — preflight comment, worktree docs, chore issue form ([#1542](https://github.com/XaviCode1000/webfang/pull/1542))
## [2.3.0] - 2026-09-22


### 🎉 Added

- Slot resolution plus serde contract plus per-client SSRF loopback permit ([#1517](https://github.com/XaviCode1000/webfang/pull/1517))
- RemoteEmbeddingAdapter plus preflight plus embedding-provider flag ([#1518](https://github.com/XaviCode1000/webfang/pull/1518))
- Remote slot wiring in CLI plus MCP plus vault fail-closed plus gate ([#1519](https://github.com/XaviCode1000/webfang/pull/1519))
## [2.2.0] - 2026-09-22


### 🎉 Added

- P0-001 session-pool remediation with mock-measured evidence ([#1457](https://github.com/XaviCode1000/webfang/pull/1457))
- Wire-up --extract-with-llm + startup validation (§8b) ([#1493](https://github.com/XaviCode1000/webfang/pull/1493))

### 🔧 Fixed

- Gatear keyring/quanta tras cfg(miri) para eliminar el rojo advisory ([#1520](https://github.com/XaviCode1000/webfang/pull/1520))
## [2.1.1] - 2026-09-18


### 🏗️ Architecture Improvements

- Route MCP crawl_site through session-owned with_options ([#1353](https://github.com/XaviCode1000/webfang/pull/1353))
- RobotsPort returns a typed RobotsDecision ([#1359](https://github.com/XaviCode1000/webfang/pull/1359))
- Deprecate crawl_site in favor of crawl_site_with_options ([#1374](https://github.com/XaviCode1000/webfang/pull/1374))
- Split the entry guard's verdict from its WARN log

### 🔧 Fixed

- Inject the downloader factory for every JS strategy in crawl_site ([#1360](https://github.com/XaviCode1000/webfang/pull/1360))
- Stop HtmlChunker dropping sub-100-char paragraphs ([#1384](https://github.com/XaviCode1000/webfang/pull/1384))
- Document test env reader-guard rule, serialize parity setup ([#1350](https://github.com/XaviCode1000/webfang/pull/1350))
- Carry real navigation status on Chromium path ([#1352](https://github.com/XaviCode1000/webfang/pull/1352))
- Serialize test-env access under ENV_LOCK and enforce it ([#1358](https://github.com/XaviCode1000/webfang/pull/1358))
- Halve model RSS via commit_from_file and emit structured pull events ([#1363](https://github.com/XaviCode1000/webfang/pull/1363))
- --dry-run names the SSRF refusal instead of a clean zero
- Single run-root trace_id across sitemap discovery and scrape spans ([#1412](https://github.com/XaviCode1000/webfang/pull/1412))
- Construct the fallback downloader only when urls are non-empty ([#1427](https://github.com/XaviCode1000/webfang/pull/1427))
- Pace the batch path, stop the 403 double rotation, and pin both in CI ([#1434](https://github.com/XaviCode1000/webfang/pull/1434))
- Propagate the caller run-root through the engine seam ([#1439](https://github.com/XaviCode1000/webfang/pull/1439)) ([#1440](https://github.com/XaviCode1000/webfang/pull/1440))
- Crawl_with_sitemap produces a session-owned run ([#1441](https://github.com/XaviCode1000/webfang/pull/1441))
- Dry-run contra semilla muerta sale con error de red (69) ([#1453](https://github.com/XaviCode1000/webfang/pull/1453))
- --dry-run on dead seed fails fast (single attempt, zero backoff) ([#1459](https://github.com/XaviCode1000/webfang/pull/1459))
- Skip dimension-mismatched vectors instead of silent 0.0 ([#1461](https://github.com/XaviCode1000/webfang/pull/1461))
- Surface preflight diagnostics, finish exit-code table, pin state-lock sentinel ([#1442](https://github.com/XaviCode1000/webfang/pull/1442))

### 📦 Other

- Single canonical literal per SSRF hatch family ([#1372](https://github.com/XaviCode1000/webfang/pull/1372))
- Canonical entry_guard_off helper + narrow #1308 rule text ([#1413](https://github.com/XaviCode1000/webfang/pull/1413))
- Release-plz advisory + durable Miri flags (#1425, PRs #1416 + #1417)
- Gate quanta-CPUID victims behind cfg_attr(miri, ignore) ([#1454](https://github.com/XaviCode1000/webfang/pull/1454))

### 🧪 Testing

- Serve HTML fixtures as text/html — the #1354 'idle settle' was never a drain bug ([#1364](https://github.com/XaviCode1000/webfang/pull/1364))
- One text/html page mount for every MCP fixture — dedupe #1354's copies ([#1371](https://github.com/XaviCode1000/webfang/pull/1371)) ([#1373](https://github.com/XaviCode1000/webfang/pull/1373))
- Adopt entry-hatch posture in sitemap suites over loopback mocks ([#1382](https://github.com/XaviCode1000/webfang/pull/1382))
- Wrap explicit-half parses hermetically under poisoned env ([#1405](https://github.com/XaviCode1000/webfang/pull/1405))
## [2.1.0] - 2026-09-11


### 🎉 Added

- Scrape tools emit shared CLI record shape (RC-1 slice 1) ([#1274](https://github.com/XaviCode1000/webfang/pull/1274))
- RC-1 slices 2/4/5 — batch shape, pacing, retry parity ([#1283](https://github.com/XaviCode1000/webfang/pull/1283))
- Post-load settlement wait for chromium render path (F-52-b) ([#1286](https://github.com/XaviCode1000/webfang/pull/1286))

### 🏗️ Architecture Improvements

- Extract load_checkpoint_state to satisfy clippy complexity gate
- Unify dry-run/DOM discovery, engine capture sink, deterministic frontier ([#1229](https://github.com/XaviCode1000/webfang/pull/1229)) ([#1248](https://github.com/XaviCode1000/webfang/pull/1248))
- CrawlSession seam consumed by Engine (P6-2 slice 1)
- Thread chrome_binary through TransportPolicy (rebase over F-52-c)
- Single page-to-content helper shared by CLI and MCP export paths
- Wire export tools to session-owned crawl results
- CrawlSession::finish performs the checkpoint IO (P6-2 slice 2)
- Entry build-failure fails the run — no legacy fallback (P6-2 slice 2)
- Retire build_task_ctx_legacy — session build is the only path
- Retire dead build_scrape_response helper ([#1297](https://github.com/XaviCode1000/webfang/pull/1297)) ([#1303](https://github.com/XaviCode1000/webfang/pull/1303))

### 📖 Documentation

- Batch help strings describe scrape semantics ([#1215](https://github.com/XaviCode1000/webfang/pull/1215))
- Regenerate cli-reference.md for batch help strings ([#1215](https://github.com/XaviCode1000/webfang/pull/1215))
- Document the fetch guard-chain convention ([#1257](https://github.com/XaviCode1000/webfang/pull/1257))
- Sync AGENTS.md with path-aware CI tooling ([#1264](https://github.com/XaviCode1000/webfang/pull/1264))
- Mode D re-verification evidence (CLI+AI, MCP+AI PASS) ([#1275](https://github.com/XaviCode1000/webfang/pull/1275))
- Resolve ScrapedContent intra-doc link ([#1290](https://github.com/XaviCode1000/webfang/pull/1290))
- Replace stale --url-list with --batch-file in after_help ([#1296](https://github.com/XaviCode1000/webfang/pull/1296))
- Mode-D verification run — AI columns + F-52 JS rendering evidence ([#1295](https://github.com/XaviCode1000/webfang/pull/1295))
- Close Phase-7 rows 7.1 and 7.5 with real downloads ([#1295](https://github.com/XaviCode1000/webfang/pull/1295))
- De-link private CrawlSession from public EngineOptions docs ([#1291](https://github.com/XaviCode1000/webfang/pull/1291))
- Exploration brief for #1294 contract-boundary remnants
- State what WEBFANG_MCP_DISABLE_SSRF actually lifts (P6-3)
- Record the real state of the exit taxonomy (P6-5, F-10)
- Name the CLI twin of the MCP entry scope (P6-3 parity)
- Correct the repro count in the brief after verification
- Remove nonexistent AppError from error stratification ([#1284](https://github.com/XaviCode1000/webfang/pull/1284))
- Fix broken debugging/troubleshooting links ([#1284](https://github.com/XaviCode1000/webfang/pull/1284))
- Fix malformed intra-doc link in enforce_robots_policy ([#1301](https://github.com/XaviCode1000/webfang/pull/1301))

### 🔧 CI/CD

- Promote Tests (AI integration) to required after soak ([#1213](https://github.com/XaviCode1000/webfang/pull/1213))
- Retire Gate 0 freeze permanently ([#1241](https://github.com/XaviCode1000/webfang/pull/1241)) ([#1242](https://github.com/XaviCode1000/webfang/pull/1242))
- Path-aware CI with fast PR gate and tiered verification ([#1262](https://github.com/XaviCode1000/webfang/pull/1262))
- SsrfGuard port-adoption gate + isolated target-dir rule ([#1272](https://github.com/XaviCode1000/webfang/pull/1272))
- Untrack generated fast-gate.log telemetry ([#1325](https://github.com/XaviCode1000/webfang/pull/1325))
- Scheduled purge of closed-PR merge-ref caches ([#1171](https://github.com/XaviCode1000/webfang/pull/1171))

### 🔧 Fixed

- Apply include/exclude patterns to seed URL in plan_urls ([#1216](https://github.com/XaviCode1000/webfang/pull/1216))
- Keep standalone image URL with --obsidian-wiki-links ([#1223](https://github.com/XaviCode1000/webfang/pull/1223))
- Shared SSRF literal-IP entry guard for CLI and MCP ([#1217](https://github.com/XaviCode1000/webfang/pull/1217))
- CI follow-ups for SSRF entry guard ([#1217](https://github.com/XaviCode1000/webfang/pull/1217))
- --batch scrapes each URL instead of BFS-crawling, JSONL idempotent ([#1215](https://github.com/XaviCode1000/webfang/pull/1215))
- Drop panic=abort so catch_unwind guards work (unwind contract, #1219)
- Default repeat crawls to Disabled (F-01 truth-table invert, #1214)
- Scope checkpoint per seed and delete on completion ([#1214](https://github.com/XaviCode1000/webfang/pull/1214))
- Close both unhardened ValidUrl construction doors ([#1233](https://github.com/XaviCode1000/webfang/pull/1233)) ([#1240](https://github.com/XaviCode1000/webfang/pull/1240))
- Strip raw seed URL credentials from the root run span ([#1239](https://github.com/XaviCode1000/webfang/pull/1239)) ([#1244](https://github.com/XaviCode1000/webfang/pull/1244))
- Transactional state updates, single-writer lock, bounded checkpoint frontier ([#1230](https://github.com/XaviCode1000/webfang/pull/1230)) ([#1247](https://github.com/XaviCode1000/webfang/pull/1247))
- Derive the mutation gate from examine_globs and pin cardinality + parser properties ([#1235](https://github.com/XaviCode1000/webfang/pull/1235)) ([#1246](https://github.com/XaviCode1000/webfang/pull/1246))
- Single root trace_id with stable span linkage for trace reconstruction ([#1238](https://github.com/XaviCode1000/webfang/pull/1238)) ([#1245](https://github.com/XaviCode1000/webfang/pull/1245))
- Fetch guard chain — retriable timeouts, bounded decompressed reads, scrape-path rate limiting ([#1231](https://github.com/XaviCode1000/webfang/pull/1231)) ([#1249](https://github.com/XaviCode1000/webfang/pull/1249))
- Strict zero-arg tool params + scrape_batch single_page with CLI parity (P5-3, P6-4) ([#1254](https://github.com/XaviCode1000/webfang/pull/1254))
- Evaluate the universal wildcard before parsing the URL ([#1258](https://github.com/XaviCode1000/webfang/pull/1258))
- WAF inspection on the non-2xx fetch path (F-11) ([#1266](https://github.com/XaviCode1000/webfang/pull/1266))
- Close RC-3 guard-chain gaps on batch entry, Stack B body caps (F-R3-1/3/5/6) ([#1269](https://github.com/XaviCode1000/webfang/pull/1269))
- Propagate --js-strategy into crawl EngineOptions (F-52-a) ([#1279](https://github.com/XaviCode1000/webfang/pull/1279))
- Pin chromium launcher to gate-certified binary (F-52-c) ([#1285](https://github.com/XaviCode1000/webfang/pull/1285))
- Session close uses distinct trace message (P6-2 slice 1)
- Keep the session export read on the blocking pool ([#1290](https://github.com/XaviCode1000/webfang/pull/1290))
- Isolate session export buffer per MCP session ([#1290](https://github.com/XaviCode1000/webfang/pull/1290))
- Stdio server shares the bounded downloader via one composition root ([#1300](https://github.com/XaviCode1000/webfang/pull/1300))
- Enforce Zero Silent Loss for --concurrency and --download-timeout ([#1296](https://github.com/XaviCode1000/webfang/pull/1296))
- Honor log_level from config file when no -v flags ([#1296](https://github.com/XaviCode1000/webfang/pull/1296))
- Pin sitemap all-children-fail stderr contract without WARN order
- Route the crawl session pool through CrawlPorts
- Pin interruption/resume lifecycle evidence (F-07/F-39/P8-4/P8-5/P8-6/F-R3-7) ([#1304](https://github.com/XaviCode1000/webfang/pull/1304))
- Advertise the concurrency contract the runtime actually applies
- Give both transports a DOM inspector (NS-01)
- Stop dropping --export-roots in the stdio composition root
- Lift both SSRF knobs in MCP scope-parity test
- Report SSRF-policy refusal with its real cause, not WAF robots.txt ([#1301](https://github.com/XaviCode1000/webfang/pull/1301))
- Unique user-data-dir per Chrome launch
- Repair scheduled Miri runs and add failure notification ([#1323](https://github.com/XaviCode1000/webfang/pull/1323))
- Make intra-workspace dev-dep path-only so cargo package succeeds ([#1338](https://github.com/XaviCode1000/webfang/pull/1338))

### 🔧 Other

- Install cargo-mutants 27.1.0 ([#1220](https://github.com/XaviCode1000/webfang/pull/1220))
- Pin rust-analyzer via project mise.toml + align pi-lens LSP feature view ([#1281](https://github.com/XaviCode1000/webfang/pull/1281))
- Record local fast-gate run for chore/mode-d-verify

### 🧪 Testing

- Add F-35 seed-pattern regression tests (RED, #1216)
- Zero-outbound SSRF literal tests + wiremock allowances ([#1217](https://github.com/XaviCode1000/webfang/pull/1217))
- Entry-guard allowance for scraping_coverage wiremock tests ([#1217](https://github.com/XaviCode1000/webfang/pull/1217))
- Entry-guard allowance for loopback corpus crawl ([#1217](https://github.com/XaviCode1000/webfang/pull/1217))
- Prime SSRF-disable ONCE before EnvGuard to fix test deadlock ([#1217](https://github.com/XaviCode1000/webfang/pull/1217))
- Batch scrape-once regression tests, RED-first ([#1215](https://github.com/XaviCode1000/webfang/pull/1215))
- Dev-profile panic containment regression tests ([#1219](https://github.com/XaviCode1000/webfang/pull/1219))
- Pin SSRF RFC1918/NAT64/CGNAT entry-guard E2E matrix (P9-2 confirmation) ([#1251](https://github.com/XaviCode1000/webfang/pull/1251))
- E2E userinfo never persists plus uniform scheme rejection ([#1260](https://github.com/XaviCode1000/webfang/pull/1260))
- Pin F-14 dry-run parity + verify F-13 determinism ([#1273](https://github.com/XaviCode1000/webfang/pull/1273))
- CLI-vs-MCP JSONL export record parity closes P6-2/F-16
- Align parity fixture with the proven crawl-test environment
- Pin corrupt-checkpoint contract — fresh start and re-scrape (P8-3, #1289)
- Import TypedValueParser trait in concurrency parser test ([#1296](https://github.com/XaviCode1000/webfang/pull/1296))
- Accept help snapshots and regenerate cli-reference ([#1296](https://github.com/XaviCode1000/webfang/pull/1296))
- Pin the transport contract rmcp owns (P5-1, P5-2)
- Pin the SSRF layer/knob matrix (P6-3)
- Pin advertised defaults against runtime (NS-04, NS-02)
- Read the bridged properties object, not the schema root
- Stop accepting any HTTP error as a method-not-found answer
- Read the JSON-RPC object, not rmcp's SSE priming event
- Lift both SSRF hatches in the robots-gate tests ([#1301](https://github.com/XaviCode1000/webfang/pull/1301))
- Force SSRF entry guard armed in the policy-denial test
- Keep profile guards alive in uniqueness test
## [2.0.0] - 2026-08-30

### ⚠️ Breaking Changes

#### Config precedence fix — TOML no longer beats explicit default-equal CLI/env values (Sprint 6, #302, Gate 3)
- **What changed:** configuration values now carry per-value provenance (`ConfigValue<T>` / `ConfigSource`: Default → ConfigFile → Environment → Cli → Tui) and merge through a single rank-guarded pipeline. An explicit `--flag` or `WEBFANG_*` env var **always** outranks the TOML config file — even when its value equals the built-in default (e.g. `--max-pages 10` with `max_pages = 25` in the TOML file now keeps **10**; previously the sentinel-based merger silently let the TOML value win).
- **TUI behavior:** the unified TUI (`--tui`) only emits fields you actually edited. Untouched form defaults no longer clobber CLI/env values on entry.
- **Who is affected:** scripts or users relying on the old quirk where a TOML value overrode an explicit CLI/env value that happened to equal the default.
- **Migration:** remove the conflicting key from your config file or rely on the new documented precedence (`Tui-explicit > Cli > Environment > ConfigFile > Default`). Team ruling for regressions is **revert-over-compat-shim**: if this change breaks a critical workflow, revert the sprint rather than layering a compatibility shim.

#### OpenTelemetry removal (observability roadmap Fase 5, #356)
- **Removed the `otel` and `otel-metrics` features** along with the `opentelemetry`, `opentelemetry_sdk`, `opentelemetry-otlp`, and `tracing-opentelemetry` dependencies.
- OTel targets distributed systems; WebFang is a single-binary CLI. The always-available **FileTraceLayer** (`--trace-file`) plus native **correlation IDs** cover tracing/correlation without external infrastructure.
- Builds using `--features otel` / `--features otel-metrics` must drop those flags. Use `--trace-file debug.jsonl` for offline JSONL traces and correlate operations by `trace_id`.

#### Exit Code Fix for Empty Discovery (C1+C4)
- **Exit code 2** now returned when sitemap discovery finds zero URLs (was exit 0). Scripts checking `$? == 0` must update to handle `$? == 2`.
- **Exit code 69** now returned when sitemap fetch fails with timeout/network error (was silently swallowed as exit 0).
- Named constants (`EXIT_SUCCESS`, `EXIT_EMPTY_DISCOVERY`, etc.) replace magic numbers in `CliExit` enum.

#### UX Improvements (Batch 4)
- **--verbose flag**: `-v` (INFO), `-vv` (DEBUG), `-vvv` (TRACE) — default is WARN
- **--export-format alias**: `--export` as shorthand for `--export-format`
- **Exit codes documented** in `--help` output
- **Error messages in Spanish**: User-facing errors now display in Spanish
- **Product renamed**: `webfang` → `webfang` (short, professional, no language reference)
- **Binary renamed**: `webfang` → `webfang` (kebab-case convention)
- **Version bump**: v1.1.1 → v2.0.0 (breaking changes: exit codes, binary name)

### 🏗️ Architecture Improvements

#### Checkpoint Documentation (H5)
- **Clarified checkpoint scope:** `--checkpoint-interval` and `--no-checkpoint` flags are for programmatic use (Engine API) only
- **CLI --resume uses StateStore:** The `--resume` flag works correctly via StateStore (JSON persistence), not via Engine checkpoints
- **No behavior change:** This is a documentation fix; existing functionality is preserved

#### Typestate Pattern Implementation
- **Zero-Cost Type Safety:** Implemented typestate pattern for `DocumentChunk` with `Draft`/`Validated`/`Exported` states
- **Compile-Time Guarantees:** Invalid states (exporting unvalidated chunks) now physically impossible
- **Domain Error Handling:** Replaced primitive `&str` errors with `ValidationError` enum using `thiserror`
- **Comprehensive Validation:** Content, title, URL parsing, and metadata validation with neutral error messages
- **Pure Move Semantics:** State transitions consume `self` with zero cloning overhead
- **Separation of Concerns:** Domain defines WHAT failed, presentation layer handles HOW to display errors
- **Updated Tests:** All integration tests updated to handle new error types (10/10 passing)
- **Documentation:** Architecture docs updated with typestate examples and LOC corrections

#### Code Quality
- **Error Type Evolution:** `ValidationError` provides strongly typed, programmatic error handling
- **Zero Runtime Cost:** `PhantomData<S>` ensures state markers don't affect memory layout
- **Extensible Design:** Easy to add new validation rules and error variants
- **Memory Safety:** Pure move semantics prevent accidental clones in hot paths

#### Intra-crate allowlist drained to its two permanent entries (ADR-0012-B 10→2, #1083, #1095)
- Closed the whole 10→2 path: the allowlist went from 18 entries / 48 allowlisted sites to
  **2 entries / 30 sites**, both permanent ADR-0011 exemptions (`application/container.rs` DI root,
  `infrastructure::observability` transversal tracing). Strict gate exit 0.
- Export drain (#1083): repointed record-DTO imports at `domain::exporter`, made application consume
  record storage through `RecordStorePort`, hoisted `JsonlExporter` / `VectorExporter` construction into
  the DI root, deleted the dead `application/export_utils` module (zero callers workspace-wide), and
  removed all eight `infrastructure::export::*` entries.
- Crawler drain: dropped the zero-absorption `crawler::SitemapConfig` entry and its shim, dismantled the
  `parse_sitemap` application shim, moved the filename-derivation vocabulary into
  `domain::crawler_port::filename` keeping `binary_utils` as the wreq adapter, and put five real ports in
  the domain — `BinaryWriterPort` routing, `ResourceDownloadPort`, `LinkExtractor`, `StaticFetchPort`,
  `UrlQueuePort` — each with the concrete staying in infrastructure per §2.1. All eight
  `infrastructure::crawler::*` entries removed.
- Ratcheted the gate's hard cap from 22 to its terminal **5** (warn at 3) and replaced the stale
  "temporary cap" message text (#1095).
- Known deferred debt: the last `state_store::StateStore` entry was retired by relocating
  `create_state_store` to the `cli/` composition edge, which the gate does not rank — a scope relocation,
  not a domain port. The deferred state-store port is tracked in #1097.

#### Narrowed the broad allowlist entries to per-symbol lines (ADR-0012-B, #1082, #1084, #1085, #1086)
- Replaced the broad `infrastructure::crawler` entry with per-symbol entries (#1084, closing #1082;
  #1085 repointed three application imports to domain) and the broad `infrastructure::export` entry with
  eight per-symbol entries (#1086), each citing its removal condition by symbol. Narrow entries fail
  closed where broad entries silently shadowed new violations.

#### Ported record DTOs, sitemap and robots surfaces into the domain (ADR-0012-B 3.H, #1087, #1088, #1089)
- Moved `DomainRecords`, `RawRecord`, `LastError` and the `RecordStorePort` trait into
  `domain::exporter` (#1087, part of #1083).
- Hosted `SitemapError`, `SitemapUrl` and `SitemapParserPort` in `domain::crawler_port::sitemap` while
  keeping `quick_xml` machinery out of the domain (#1088).
- Put the robots vocabulary behind `domain::crawler_port` with the concrete staying in
  infrastructure (#1089).

#### Made the intra-crate scanner measurable and its plan honest (ADR-0012-B, #1068, #1069, #1074)
- Counted distinct code locations instead of regex hits, expanded brace imports per symbol, and matched
  allowlist module paths at segment boundaries only — which is what made "the count drops by N"
  acceptance tests satisfiable (#1069).
- Rewrote every allowlist removal condition to cite a symbol, never a line number (#1074, #1032).

#### Ported the CPU-executor, session and vault seams out of application (ADR-0012-B 3.E–3.I, #1073, #1076, #1077, #1079, #1080, #1081)
- Grew `domain::cpu_executor::CpuExecutorPort` with `dispatch_resource` and `ProcessedChunk`, then
  rewired `ElasticIngestion` to hold `Arc<dyn CpuExecutorPort>` from the container (#1076, #1080).
- Built the crawl session pool through a `domain::session_port::SessionPort` seam (#1077), and repointed
  vault reads at `domain::note_repository::VaultNoteReader` (#1073).
- Deleted two zero-absorption dead-weight entries and ported the two cheap-win sites
  (`asset_download`, engine probe default) to their domain seams (#1079, #1081).

#### Pruned the zombie shims, orphans, the dead_code wall and the JsRenderer port (Systemic backlog Batch 3, #1164, closing #1110, #1111, #1112, #1113, #1114, #1115)
- Delete the `crawler_service` shim and the zero-caller `som_capture` orphan module (#1111, #1113).
- Tear down the Phase 0 `dead_code` wall — let unreachable code die by the compiler, not by attribute (#1114).
- Resolve the download-path drift, prune dead `Container` setters and unify asset-downloader cleanup (#1115, #1110).
- Delete the `JsRenderer` domain port outright (#1112).
- Net effect: −1,143 lines of dead or duplicated machinery (115 insertions / 1,258 deletions across 34 files).

#### Unified the persistence ports in `domain::persistence` (#1140, part of #994 slice 3)
- Consolidate `RecordStorePort`, `StateStorePort` and the record DTOs under one `domain::persistence`
  home instead of duplicating them per the superseded issue spec, and drop the dead state-store methods
  (ADR-0014).

#### Typed the URL and hex boundaries with existing newtypes (Systemic backlog Batch 6 slice B, #1158, closing #1116, #1117, #1118)
- Add `Sha256Hex` (rejects non-hex, wrong-length and uppercase keys) and `ValidUrl::try_from_url` in
  `domain/value_objects.rs`, reusing `ValidUrl`/`NonZero` rather than minting parallel types.
- Parse MCP request URLs exactly once at the deserialize boundary into `McpUrl` — deletes 10 redundant
  `Url::parse` calls and the ad-hoc `starts_with("data:")` filters (#1116).
- Require `&ValidUrl` at the downloader seam and asset download so hostile URLs can no longer reach the
  socket (#1117).
- Route dedup keys and sink paths through `Sha256Hex` / validated `ValidUrl` across the stream,
  note-repository, vault-reader and sqlite layers, killing the hand-rolled hex loops (#1118).
- Pin each boundary with `*_is_unrepresentable` regression tests plus hostile-URL and malformed-key
  coverage.

### 📖 Documentation

#### CHANGELOG policy — single-write at consolidation (#965)
- Codify that `CHANGELOG.md` is written once in the consolidation PR — work PRs and delegated agents must not touch it, preserving the batch-merge disjoint-files optimization.

#### Recorded the ADR-0012-B closing campaign as executable operational state (#1093, #1096)
- Retired rows 3.G, 3.J, 3.K and 4 out of the actionable planning table into a clearly-marked
  non-actionable historical section, and restated §5.1 as an explicit ruling: none of them ever targeted
  a real allowlist entry, so none can claim a gate delta.
- Re-measured `docs/adr/0012-B-RUNBOOK.md` for the completed path (2 entries / 30 sites / strict exit 0)
  and recorded the campaign's method lessons, including that a commit message is not evidence: one commit
  claimed to drop an allowlist line absent from its own diff while every numeric check passed.

#### Recorded ADR-0015 — WAF detection stays infrastructure-side (#1155, supersedes #994 slice 4)
- Log the ruling that WAF detection remains an infrastructure concern: #994 slice 4 (porting it to the
  domain) is superseded, closing that leg of the deferred-port backlog with a decision instead of code.

#### Documented the codedb CLI root-first rule in AGENTS.md (#1137)
- Record that `codedb <abs-root> <cmd>` is positional-first (only `mcp` accepts the reversed order) and
  drop the stale diagnostics/remote rows from the intelligence-stack table.

### 🔧 Fixed

#### From<CrawlError> error-class inversions for budget siblings (#957)
- Realign `From<CrawlError>` error classes for budget siblings — `CrawlLimit` now `DomainRecoverable` (rows 9/11), `ResourceExhausted` typed pass-through preserving `DomainRecoverable`/`TransientBackoff` split (rows 11/12) — `Display` byte-identical, no snapshot churn.

#### Sitemap double decompression (#757)
- **Root cause:** `wreq` (built with `.gzip(true)`) auto-decompresses the transport `Content-Encoding` and strips that header, while `CompressionHandler::detect_compression` trusted the `.gz` URL extension and decompressed again — `decompression failed: Invalid gzip header` on every `.xml.gz` sitemap served with `content-encoding: gzip` (e.g. MDN: 10/10 child sitemaps failed).
- **Fix:** magic bytes are now the sovereign truth for snifable formats (gzip `0x1f8b`, zstd frame/skippable magics). The URL extension is only a fallback hint for non-snifable formats (brotli `.br`, still fail-closed). A `.gz`/`.gzip`/`.zst` URL whose payload lacks magic bytes passes through untouched (transport already decoded, or lying extension) with a `tracing::debug!` audit trail.
- **Coverage:** body-gzip + `content-encoding: gzip` (was broken), gzip body without header (still works), plain body behind `.gz` URL (now passes through), end-to-end wiremock regressions added to `sitemap_parser.rs` plus extended unit tests.

#### Hardened security and process lifecycle (Systemic backlog Batch 1, #1139, closing #1124, #1125, #1126, #1129 and part of #1127)
- Make `kill_self` target the process's own `getpid()` with an `abort()` fallback — never broadcast
  `kill(-1, SIGKILL)`, never ignore the `kill` return value (#1124).
- Confine export/cache filename and domain joins through the shared `sanitize_filename_component` —
  neutralize `../escape`, `sub/out` and `..\escape` traversal vectors inside the output/cache dir (#1125).
- Make `ENV_LOCK` the only constructible path for process-scope env mutations in `webfang_test_utils`
  (`EnvGuard::set/remove` under the held lock, reverse-order `Drop` restore) (#1126).
- Return `FeatureGated` (PermanentFatal), not `Internal`, from the no-chromium downloader/axtree stub
  (#1127 downloader half — the `som_capture` stub half was deliberately left to #1113's deletion).
- Add the RAII `HandlerGuard` so the CDP pump aborts on timeout/error/cancel — no leaked Chrome process
  or handler task (#1129).
- Every closure pinned by a named regression test (e.g. `confine_neutralizes_traversal_vectors`,
  `handler_guard_aborts_pump_on_early_exit`).

#### Hardened the async runtime: inference backpressure, sink locks, writer drain, startup I/O (Systemic backlog Batch 2, #1163, closing #1103, #1104, #1106, #1107, #1119, #1121, #1122, #1133)
- Make `InferencePool` backpressure awaitable by switching the semaphore to a tokio mpsc gate — callers
  suspend instead of busy-blocking the executor (#1133).
- Move std `Mutex`/blocking sink I/O (cookie jar, repositories) off the Tokio executor with
  `spawn_blocking` seams (#1119; #1105 closed as its duplicate).
- Resync the crawl-result writer offset on partial-frame failure and drain it before serve-error
  propagation, joining it on shutdown (#1121).
- Move every startup/vault/cache/export I/O site off the Tokio executor hot path (#1103, #1104, #1106,
  #1107, #1122).

#### Bounded the session/download pools and made pool state invariants unrepresentable (Systemic backlog Batches 5–6, #1168, #1153, closing #1120, #1130, #1131, #1134 and part of #1132)
- Bound `DomainSessionPool`'s domain map with the shared cache cap plus real eviction wiring (#1130), and
  wire the MCP server's domain-session and shared asset-downloader caches to the CLI bounded policy (#1120).
- Remove `InferencePool::Clone` so a cloned handle can no longer keep `Drop` from hanging (#1131).
- Freeze the session cooldown and balance slot picks under stress (#1134).
- Make invalid state unrepresentable in `ExportState`, `CrawlerConfig` and `CategoryLimits` via typed
  constructors instead of raw field mutation (#1132).

#### Removed the reachable panics in startup, stdio and data paths (#1152, closing #1123, #1108, #1109)
- Replace `unwrap`/`expect` on fallible startup config, MCP stdio transport, and data-path parsing with
  typed error propagation — no production panic path survives the sweep.

### 🧪 Testing

#### Added the loom model and D3 crash-sequence coverage for record transitions (Systemic backlog Batch 6–7, #1173, closing #1094, part of #994)
- Extract the record state-transition machine from `record_store`, move the pure machine into the domain
  (fixing the ADR-0010 direction violation) and share one commit-point transition between production and
  the model (#994 slice 3).
- Prove the crash-sequence safety of record transitions with a loom model over the shared state machine
  (#1150).
- Delete the inert per-file `rust-analyzer.toml` features config — upstream never reads it and no
  `cargo.features` takes effect from it (#1094, #1160).

#### Made the 20k memory probe independent of writer-channel capacity (#1172, closing #1170)
- Size the probe against the memory metric it measures instead of the bounded writer channel, so it can
  no longer pass or flake on channel state (#1170).

### 🚧 CI/CD

#### Enforced the Actions cache budget with main-only, gate-scoped saves (Systemic backlog CI wave, #1166, #1174, #1175, closing #1165, part of #1171)
- Enforce the 10 GB Actions cache budget and parallelize the repo guard scripts so PR CI stops degrading
  to cold caches under eviction (#1165).
- Restrict cache saves to `main` and trim non-gate jobs out of the cache pool (#1174).
- Extend the save gating to the fuzz, docs and bug-discovery jobs (#1175).

#### Hardened the delivery gate scripts (#1154, #1161, closing #1072, #1091)
- Emit a machine-readable `RESULT` marker from `merge-when-green.sh` and chain a `main-push-gate` on
  `pre-push` that blocks any local push advancing `refs/heads/main` with commits that did not arrive
  through a PR merge (#1091).
- Emit the `cleanup:failed` line in machine-readable form without changing the script's exit code (#1072).

## [1.1.1] - 2026-07-11

### 🔧 Fixed / Observability Hardening (Blindaje de Fidelidad D1–D5)

#### D4 — Error Source Integrity
- `ScraperError::Download` / `Network` now carry `#[source] Box<dyn Error + Send + Sync>`.
- `CrawlError::Download` and `DownloadError::Network` preserve `#[source]`.
- `From<DownloadError> for CrawlError` keeps the full cause (`wreq::Error` → Connect/timeout) instead of `.to_string()`.
- `scrape_flow` no longer flattens with `.to_string()`: `failures` retains the `ScraperError` and the orchestrator prints the `source()` chain (`← cause`).
- `is_transient_error` inspects the boxed error `Display` (broadened keywords) → 5xx/connect/timeout retries preserved.

#### D5 — Observable Connection Pooling
- `client_id` (stable `{:p}` pointer of the shared `Arc<Client>`) recorded as a span field in `wreq_downloader::fetch` and `adapters::downloader::Downloader::download_once`, and as an event field on the download log.
- Verified live: 15 asset downloads shared the same `client_id` → pool reuse confirmed (TLS handshake savings, socket-exhaustion protection).

#### D1–D3 — Stability
- D1: `--download-concurrency 0` rejected at CLI (`parse_download_concurrency`) and clamped to 1 in `with_download_concurrency` → no `buffer_unordered(0)` deadlock.
- D2/D3: `FileTraceLayer` emits `parent_id` and a logical `trace_id` (W3C OTel / root-span / seed) → reconstructable trace tree.

#### Maintenance
- `fix(clippy)`: `parse_set_cookie` uses `?` instead of `match` (resolves `clippy::question_mark` on clippy 1.97 / CI).

#### Verification
- `cargo clippy --all-targets --all-features -- -D warnings` ✅ · unit+integration+behavioral tests ✅ · all-features tests ✅ · MCP handshake ✅ · CI `conclusion: success`.

## [1.1.0] - 2026-04-04

### 🎉 Added

#### Obsidian Integration
- **Obsidian Markdown Export:** Wiki-links conversion (`[text](url)` → `[[slug|text]]`), relative asset paths, tags in YAML frontmatter
- **Vault Auto-Detect:** 4-tier resolution: CLI `--vault` > env `OBSIDIAN_VAULT` > config file > auto-scan upward for `.obsidian/app.json`
- **Quick-Save Mode:** `--obsidian --quick-save` bypasses TUI, saves directly to `{vault}/_inbox/YYYY-MM-DD-slug.md`
- **Rich Metadata:** Extended frontmatter with `readingTime`, `language`, `wordCount`, `contentType`, `status` for Dataview queries
- **Obsidian URI:** Opens saved notes in Obsidian via `obsidian://open?vault=...&file=...` (Linux, fire-and-forget)
- **New modules:** `src/infrastructure/converter/obsidian.rs`, `src/infrastructure/obsidian/` (vault_detector, metadata, uri)
- **New dependencies:** `pathdiff 0.2`, `whatlang 0.18`, `urlencoding 2.1`, `slug 0.1`
- **361 tests passing** (36 new for Obsidian features)
- **PR:** [#24](https://github.com/XaviCode1000/webfang/pull/24)

#### CLI UX Improvement
- **`CliExit` return type** — `main()` now returns `CliExit` with proper `Termination` trait implementation
- **Sysexits exit codes** — 0 (success), 64 (usage), 69 (network/partial), 74 (IO), 76 (protocol), 78 (config)
- **Shell completions** — `completions` subcommand for bash, fish, zsh, elvish, powershell
- **Config file loading** — `~/.config/webfang/config.toml` with TOML defaults and CLI merge
- **Pre-flight HEAD check** — Fail fast on DNS/connection errors before starting discovery
- **Progress bars** — `indicatif` spinner for URL discovery, bounded bar for per-URL scraping
- **Dry-run mode** — `--dry-run` prints discovered URLs to stdout and exits without scraping
- **Quiet mode** — `--quiet` suppresses progress bars, emojis, and summary output
- **ScrapeSummary** — Structured summary with emoji/ASCII display based on `NO_COLOR`
- **Conditional emojis** — All log messages respect `NO_COLOR` env var (emoji → ASCII fallback)
- **stderr-only tracing** — All `tracing` output goes to stderr, clean stdout for piping
- **NO_COLOR support** — `NO_COLOR=1` disables emojis and color output automatically
- **`built` integration** — Build-time metadata (version, profile, target) embedded in binary
- **`dirs` integration** — XDG-compliant config and cache directory resolution

#### Vector Exporter
- **`ExportFormat::Vector`** variant — JSON format with metadata header and embeddings
- **`VectorExporter`** implementation — full `Exporter` trait impl with streaming writes
- **Cosine similarity** — pure Rust `cosine_similarity(a, b)` module function
- **Append mode support** — preserves existing documents when appending
- **Dimension validation** — rejects documents with mismatched embedding dimensions
- **File locking** — `fs2` exclusive locks prevent concurrent write corruption
- **Directory auto-creation** — creates output directories if missing
- **CLI integration** — `--export-format vector` now available
- **Auto-detection** — `auto` mode detects existing `.json` vector export files

#### AI Semantic Cleaning (Issue #9)
- **Module 1+2**: Core inference with `tract-onnx` and `tokenizers`
- **Module 3+4**: Semantic chunking with relevance scoring
- **Module 5**: Full RAG pipeline integration
- **Module 7**: Embedding preservation (49,536 dimensions)
- AI-powered content filtering (100% local, privacy-focused)
- `--clean-ai` flag for semantic cleaning mode

#### RAG Export Pipeline (Issue #1, PR #10)
- JSONL export format for RAG ingestion
- Resume system with `--resume` flag
- State persistence in `~/.cache/webfang/state/`
- Domain extraction and URL filtering

#### Performance & Hardware Awareness
- `--concurrency` flag with smart CPU auto-detection
- Hardware-aware rate limiting for HDD optimization
- Memory-mapped file loading for zero-copy model loading

### 🔧 Fixed

- **Vector Exporter Append Mode**: Fixed JSON corruption — truncation now happens before BufWriter creation
- **NaN Validation**: Embeddings with NaN/Infinity now rejected before serialization (was silently producing `null`)
- **Clippy 1.93/1.94**: Resolved all 28 warnings across 13 files
  - `io::Error::new(Other, ...)` → `io::Error::other(...)` in AI modules
  - `map_or(false, ...)` → `is_some_and(...)`
  - `or_else(\|\| ...)` → `or(...)` for Option
  - `vec!` → array literal in tests
  - Derivable `Default` impl for `ConfigDefaults`
  - `from_str` → `parse_str` to avoid `FromStr` conflict
  - `tracing_subscriber::init()` → `try_init()` for test compatibility
- **Embedding Preservation**: Fixed bug losing 49,536 embedding dimensions during semantic filtering
- **Test Isolation**: Fixed AI test isolation issues
- **Wildcard Pattern Matching**: Subdomains only (not root domain)
- **Doctests**: Added async main wrapper and proper return types
- **Crawler Integration Tests**: Updated patterns to match HOSTS not paths
- **Deprecated Fields**: Updated integration tests with new field names
- **CI Build**: Replaced deprecated crawler functions in tests

### 📖 Documentation

- Complete Issue #9 documentation (AI Semantic Cleaning)
- Complete Issue #1 documentation (RAG Export Pipeline)
- Fish function documentation with all CLI options
- Updated README with AI features

### 🧪 Testing

- **~271 tests passing** (nextest)
- **0 failures** — all vector_exporter tests fixed
- 64 AI integration tests
- Test isolation for AI modules
- Embedding preservation tests
- Vector exporter append mode + NaN validation tests
- Vector exporter append mode + NaN validation tests

### 🚧 CI/CD

- Fixed release workflow conditional syntax
- Added check-token job for secret verification
- Corrected artifact paths for release upload
- Added target to rust-toolchain for cross-platform builds
- Renamed artifacts to avoid name collisions

## [1.0.7] - 2026-03-31

**Release Commit:** `v1.0.7` — Indestructible & Lean Edition

### 🎉 Added
- **WAF/CAPTCHA Detection:** 19 WAF signatures detected in HTTP 200 responses (Cloudflare, reCAPTCHA, hCaptcha, DataDome, PerimeterX, Akamai). UA rotation retry before returning `ScraperError::WafBlocked`.
- **File Locking:** `fs2` exclusive/shared locks in `state_store.rs` prevent data corruption with parallel scraper instances.
- **OOM Protection:** Streaming size limits in `sitemap_parser.rs` — HTTP response capped at 50MB, GZIP decompression at 100MB.
- **TUI Panic Safety:** Robust panic hook with independent restoration steps (raw mode, alternate screen, cursor).
- **Network Hardening:** `connect_timeout(10s)` and `pool_max_idle_per_host` in HttpClient for resilient scraping.

### 🔧 Fixed
- **P0 Bug — `debug_assert_eq!` → `assert_eq!`:** In `ModelInput::new()` (`inference_engine.rs`). `debug_assert_eq!` compiles to nothing in `--release`, allowing mismatched tensor lengths to silently create invalid inputs. Now panics correctly in production.
- **Dead Code Removal:** Removed `bumpalo` (arena created but never used) and `zvec-sys` (100% stub with CMake build failures).

### 🧪 Testing
- 265 tests passing (15 new WAF detection tests added)
- 0 clippy warnings
- 0 `.unwrap()` in production code

### 📦 Dependencies
- **Removed:** `bumpalo`, `zvec-sys` (dead code / vaporware)
- **Added:** `fs2 = "0.4"` (file locking)

---

## [1.0.4] - 2026-03-10

**Release Commit:** `0d651e1` — fix(release): add check-token job to verify secret existence

**Commits in Release:** 20 commits since v1.0.0

### 🎉 Added

#### RAG Export Pipeline (Issue #1, PR #10)
- JSONL export format for RAG ingestion
- Resume system with `--resume` flag
- State persistence for interrupted processes
- Domain extraction and URL filtering

#### AI Semantic Cleaning Foundation (Issue #9)
- Phase 1: Foundation (Modules 5+7)
- Phase 2: Core Inference (Modules 1+2)
- Phase 3: Semantic Chunking + Relevance Scoring (Modules 3+4)
- Module 5: Full RAG Pipeline Integration

#### CLI Enhancements
- `--concurrency` flag with smart CPU auto-detection
- Hardware-aware execution for low-resource systems

### 🔧 Fixed

- **Clippy 1.93/1.94**: All 29 warnings resolved
- **Wildcard Pattern Matching**: Fixed to match subdomains only (not root domain)
- **Release Workflow**: Multiple fixes for conditional syntax and artifact uploads
- **Doctests**: Added async main wrapper and proper return types
- **Integration Tests**: Updated deprecated field names and crawler functions

### 📖 Documentation

- Complete Issue #1 documentation (RAG Export Pipeline)
- Fish function documentation with all CLI options
- Updated README with new features

### 🧪 Testing

- 217 tests passing
- Clean Architecture compliance tests
- State-based TUI tests

### 🚧 CI/CD

- Fixed conditional syntax for publish job
- Added check-token job for secret verification
- Corrected artifact paths for release upload
- Added target to rust-toolchain for cross-platform builds

[GitHub Release v1.0.4](https://github.com/XaviCode1000/webfang/releases/tag/v1.0.4)

---

## [1.0.0] - 2026-03-08

**Release Commit:** `dca3f14` — Release v1.0.0 - Production Ready

**Commits in Release:** 79 total commits

### 🎉 Production Ready Features

#### Core Functionality
- **Web Scraping**: Multi-threaded async web scraper with Tokio
- **Sitemap Support**: Zero-allocation streaming parser (`quick-xml` 0.37)
  - Gzip decompression (`async-compression` 0.4)
  - Sitemap index recursion (max depth 3)
  - Auto-discovery from robots.txt
- **TUI Interactivo**: Ratatui 0.29 + crossterm 0.28 URL selector
  - Interactive checkbox selection
  - Confirmation mode before download
  - Terminal restore on panic/exit

#### Clean Architecture
- **4-Layer Architecture**: Domain → Application → Infrastructure → Adapters
- **Dependency Injection**: HTTP client, user agents, concurrency config
- **Error Handling**: `thiserror` for libraries, `anyhow` for applications
- **Newtypes**: `ValidUrl`, domain-specific types for type safety

#### Performance Optimizations
- **True Streaming**: Constant ~8KB RAM, no OOM
- **LazyLock**: Syntax highlighting cache (2-10ms → ~0.01ms)
- **Zero-Allocation Parsing**: `quick-xml` for sitemaps
- **Concurrent Downloads**: Bounded concurrency (configurable)
- **Hardware-Aware**: Rate limiting with `governor` 0.6 for HDD optimization

#### Security & Production Features
- **SSRF Prevention**: URL host comparison (not string contains)
- **Windows Safe**: Reserved names blocked (CON, PRN, AUX → CON_safe, etc.)
- **WAF Bypass Prevention**: Chrome 131+ UAs with TTL caching
- **Input Validation**: `url::Url::parse()` (RFC 3986 compliant)
- **Asset Download**: Image and document downloading support
- **User-Agent Rotation**: Pool of Chrome 131+ user agents

### 📦 Key Dependencies

- `reqwest` 0.12 (HTTP client with rustls-tls)
- `tokio` (async runtime)
- `scraper` 0.22 (HTML parsing)
- `quick-xml` 0.37 (XML streaming)
- `ratatui` 0.29 (TUI)
- `crossterm` 0.28 (terminal events)
- `thiserror` 2 (error handling)
- `clap` 4 (CLI)
- `legible` 0.4 (Readability algorithm)
- `governor` 0.6 (rate limiting)

### 🧪 Testing

- 198 unit + integration tests
- State-based TUI tests (no rendering)
- Clean Architecture compliance tests
- Asset download integration tests

### 📖 Documentation

- README.md with features and usage
- USAGE.md with examples
- API docs with `# Examples` sections
- Professional documentation in `docs/` folder

### 🔧 CI/CD

- GitHub Actions: build, test, clippy, fmt
- Auto-release on tag
- Rust 2021 edition

[GitHub Release v1.0.0](https://github.com/XaviCode1000/webfang/releases/tag/v1.0.0)

---

## [0.4.0] - 2026-03-07

**Release Commit:** `d8f276f` — refactor: migrate to Clean Architecture (v0.3.0 breaking change)

### Added

- **TUI Interactive Selector**: Ratatui + crossterm URL selector
- **Confirmation Mode**: User confirmation before download
- **Clean Architecture Orchestration**: Application layer integration

### Changed

- Migrated to Clean Architecture (breaking change)
- Refactored scraper service with dependency injection

### 🧪 Testing

- Added comprehensive test suite
- Integration tests for TUI selector

---

## [0.3.0] - 2026-03-07

**Release Commit:** `dff73bd` — feat(error-handling): migrate from anyhow to thiserror (ScraperError)

### Added

- **Sitemap Support**: 
  - Gzip decompression with `async-compression`
  - Sitemap index recursion (max depth 3)
  - Auto-discovery from robots.txt
  - Zero-allocation parsing with `quick-xml` 0.37

- **Error Handling**: 
  - Migrated from `anyhow` to `thiserror`
  - Custom `ScraperError` type
  - Proper error propagation with `?` operator

- **Retry Middleware**: 
  - Exponential backoff with `reqwest-middleware` 0.4
  - `reqwest-retry` 0.7 for automatic retries

### Changed

- Clean Architecture migration (Domain/Application/Infrastructure)
- Error handling improvements

### 🧪 Testing

- Added real asset download integration tests
- Updated tests for new error types

---

## [0.2.0] - 2026-03-06

**Release Commit:** `47f6693` — docs: update README and CHANGES for v0.2.0

### Added

- **Asset Download Support**:
  - Image downloading with MIME type detection
  - Document downloading (PDF, DOCX, etc.)
  - Asset detection and download modules
  - Integration into main scraper flow

- **Advanced Markdown Output**:
  - Domain-based folder organization
  - URL-based file naming
  - Professional documentation in `docs/` folder

- **User-Agent Rotation**:
  - Pool of Chrome user agents
  - Random selection for each request
  - WAF bypass prevention

- **Bounded Concurrency**:
  - `buffer_unordered()` for controlled parallelism
  - Prevents OOM on large crawls

### Changed

- Modern scraper stack with Readability algorithm (`legible` 0.4)
- Improved code style based on review
- Configured reqwest to use system TLS certificates

### 🔧 Fixed

- Resolved test failures after adding assets field
- Cleaned up dead code
- Fixed syntax highlighting bug

### 🧪 Testing

- Comprehensive test suite added
- Real asset download integration tests

[PR #3](https://github.com/XaviCode1000/webfang/pull/3) — Asset download support

---

## [0.1.2] - 2026-03-05

**Release Commit:** `7a7265e` — docs: actualizar CHANGES.md y README.md con cambios de v0.1.2

### Added

- **Rust 2024 Edition**: Updated edition with modern features
- **Environment Variables**: Safe handling with `unsafe` block for `env::set_var`
- **GitHub Actions CI**: 
  - Format checks (`cargo fmt`)
  - Linting (`cargo clippy`)
  - Build verification

### Changed

- Updated `.gitignore` for AI agents and 2026 editors
- Corrected CI workflow action names

### 🧪 Testing

- Added comprehensive test suite

---

## [0.1.0] - 2026-03-05

**Release Commit:** `a70b17c` — chore: initialize webfang project structure

### Added

- **Initial Release**
- Basic web scraping functionality
- CLI with `clap` derive
- HTML parsing with `scraper`
- Async runtime with `tokio`
- Error handling with `anyhow`
- Logging with `tracing`

### 📦 Initial Dependencies

- `clap` 4 (CLI parsing)
- `reqwest` 0.12 (HTTP client)
- `tokio` (async runtime)
- `scraper` 0.22 (HTML parsing)
- `anyhow` (error handling)
- `tracing` (logging)

---

## Version Summary

| Version | Date | Commits | Key Feature |
|---------|------|---------|-------------|
| [1.1.0] | 2026-04-04 | 19 | Obsidian Integration + Vault Auto-Detect + Quick-Save |
| [1.0.7] | 2026-03-31 | — | WAF Detection, File Locking, OOM Protection |
| [1.0.4] | 2026-03-10 | 20 | RAG Export Pipeline + AI Foundation |
| [1.0.0] | 2026-03-08 | 79 | Production Ready Release |
| [0.4.0] | 2026-03-07 | - | TUI Interactive Mode |
| [0.3.0] | 2026-03-07 | - | Clean Architecture + Sitemap |
| [0.2.0] | 2026-03-06 | - | Asset Download |
| [0.1.2] | 2026-03-05 | - | Rust 2024 + CI |
| [0.1.0] | 2026-03-05 | - | Initial Release |

---

## Verification Commands

To verify this changelog against Git history:

```bash
# List all tags
git tag -l --sort=-version:refname

# Get tag dates
git log -1 --format="%ai" v1.0.4
git log -1 --format="%ai" v1.0.0

# Count commits between versions
git rev-list --count v1.0.0..v1.0.4
git rev-list --count v1.0.0..HEAD

# View commits in range
git log --oneline v1.0.0..v1.0.4
git log --oneline v1.0.4..HEAD
```

---

## Links

- [GitHub Repository](https://github.com/XaviCode1000/webfang)
- [Releases](https://github.com/XaviCode1000/webfang/releases)
- [Issues](https://github.com/XaviCode1000/webfang/issues)
- [Keep a Changelog Format](https://keepachangelog.com/en/1.0.0/)
- [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
