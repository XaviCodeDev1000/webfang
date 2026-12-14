#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! An EMPTY but VALID checkpoint file must not turn a resume into a
//! resume-of-nothing: the seed is fetched, output is produced, no error.

#[path = "common/mod.rs"]
mod common;

use common::cli_harness::BehavioralTest;
use url::Url;
use webfang_core::application::crawler::checkpoint::{
    BincodeCheckpoint, CheckpointPath, CheckpointStore, CrawlCheckpoint,
};

fn page_body(label: &str) -> String {
    format!(
        "<html><body><article><h1>{label}</h1><p>The body of {label} carries enough          substantive text to pass the minimum-content guard comfortably.</p></article></body></html>"
    )
}

fn run(mut cmd: assert_cmd::Command, what: &str) {
    let output = cmd.output().expect("spawn the webfang binary");
    assert!(
        output.status.success(),
        "{what} must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn seed_requests(server: &wiremock::MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path() == "/")
        .count()
}

#[tokio::test]
async fn empty_valid_checkpoint_resume_fetches_seed_and_writes_output_without_error() {
    let t = BehavioralTest::new().await;
    let seed = t.server.uri();

    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_string(page_body("Seed")))
        .mount(&t.server)
        .await;

    let state_dir = tempfile::TempDir::new().expect("state dir");
    let checkpoint_paths = CheckpointPath::new(state_dir.path());
    checkpoint_paths.ensure_dir().expect("checkpoint directory");
    let checkpoint_seed = Url::parse(&seed)
        .expect("wiremock seed URL parses")
        .to_string();
    let checkpoint_file = checkpoint_paths.file_for_seed(&checkpoint_seed);

    // Present file, valid shape, NO records / visited / queued / settled.
    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &checkpoint_file)
        .expect("seed empty checkpoint");
    assert!(checkpoint_file.is_file(), "checkpoint file must exist");
    assert_eq!(
        BincodeCheckpoint::new().load(&checkpoint_file),
        Some(CrawlCheckpoint::new()),
        "precondition: checkpoint is present and empty, not missing or corrupt"
    );

    let mut cmd = t.state_dir_cmd(state_dir.path());
    cmd.arg("--delay-ms").arg("0").arg("--quiet");
    // Use t.state_dir_cmd's own --url; keep the checkpoint seed aligned.
    // It passes t.server.uri(), which Url::parse normalizes to checkpoint_seed.
    // (No checkpoint-off flag, no --use-sitemap: plain scrape + Full resume.)
    run(cmd, "empty checkpoint resume run");

    assert!(
        seed_requests(&t.server).await > 0,
        "seed must be fetched, not skipped as already processed"
    );
    assert!(
        !t.find_files("md").is_empty(),
        "a fresh crawl must write output for the seed"
    );
}
