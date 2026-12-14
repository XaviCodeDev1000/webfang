//! The failure paths of #3163, grouped by subject so each file stays focused.
//!
//! `worker_loss` drives LIVE workers that panic; `checkpoint_robustness` drives
//! the persistence verdicts and the lock-poisoning recovery on their own.

#[path = "tests_worker_loss.rs"]
mod worker_loss;

#[path = "tests_checkpoint_robustness.rs"]
mod checkpoint_robustness;
