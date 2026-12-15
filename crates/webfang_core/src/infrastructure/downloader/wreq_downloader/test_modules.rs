//! Aggregator for the `wreq_downloader` test modules (#3313 PR-1b, M2b).
//!
//! The test module declarations used to sit at the end of the parent file,
//! one `#[cfg(test)] mod` pair each. Declaring them here instead keeps the
//! grandfathered parent file from growing with every new test module while
//! leaving each test file exactly where it is (`#[path]` below). The glob
//! re-export forwards the parent namespace so the children's existing
//! `use super::*` and `super::<module>` paths keep resolving unchanged;
//! visibility stays at `pub(super)` — nothing becomes more visible.
//! `test_support` and `wiremock_fetch_tests` are NOT declared here: their
//! `pub(super)` items are consumed across the whole `wreq_downloader`
//! subtree (e.g. `RawHeaderEquals`, the inline tests in `wreq_body`), and
//! moving them one level down would shrink that visibility set.

#[allow(unused_imports)]
pub(super) use super::*;

#[cfg(test)]
#[path = "body_retry_policy_tests.rs"]
pub(super) mod body_retry_policy_tests;
#[cfg(test)]
#[path = "dial_count_tests.rs"]
pub(super) mod dial_count_tests;
#[cfg(test)]
#[path = "retry_after_503_tests.rs"]
pub(super) mod retry_after_503_tests;
#[cfg(test)]
#[path = "retry_after_loop_tests.rs"]
pub(super) mod retry_after_loop_tests;
#[cfg(test)]
#[path = "retry_after_per_host_pin_tests.rs"]
pub(super) mod retry_after_per_host_pin_tests;
#[cfg(test)]
#[path = "retry_after_tests.rs"]
pub(super) mod retry_after_tests;
#[cfg(test)]
#[path = "retry_outcome_matrix_tail_tests.rs"]
pub(super) mod retry_outcome_matrix_tail_tests;
#[cfg(test)]
#[path = "retry_outcome_matrix_tests.rs"]
pub(super) mod retry_outcome_matrix_tests;
#[cfg(test)]
#[path = "retry_outcome_tests.rs"]
pub(super) mod retry_outcome_tests;
#[cfg(test)]
#[path = "retry_tests.rs"]
pub(super) mod retry_tests;
#[cfg(test)]
#[path = "tests.rs"]
pub(super) mod tests;
#[cfg(test)]
#[path = "wiremock_retry_tests.rs"]
pub(super) mod wiremock_retry_tests;
