//! The per-attempt attribution of a resolution failure (#2825).
//!
//! The marker used to answer a question the system could not answer: "did
//! THIS request's name come back?". Two requests to the same host made the
//! answer undecidable, and the old tie-breaker — the last successful
//! resolution — could silence a resolution that was still in flight. The
//! tracker now keys the evidence by ATTEMPT: a failure is attributed to the
//! resolution only when the mark belongs to the attempt that failed, and
//! anything else degrades to the honest `unknown`.
//!
//! This suite proves that contract from the OUTSIDE: through the real client,
//! the real resolver seam and the real mapping. No network, no daemon, no
//! clock beyond the deadlines the tests own.

#[cfg(test)]
mod attribution {
    use super::super::name_source::LookupFuture;
    use super::super::resolution_pair::pair::{
        cause_of, resolver_over_with, send_until_the_connect_deadline,
    };
    use super::super::*;
    use crate::domain::error::cause::NetworkCause;
    use crate::domain::error::resolution::attempt_token::{AttemptToken, CURRENT_ATTEMPT};
    use std::sync::Arc;

    /// The host the tests resolve.
    const HOST: &str = "webfang-attempt-correlation.test";

    /// A loopback address whose port nothing listens on.
    ///
    /// The name comes back and the handshake never completes: the second side
    /// of the pair (#2784), reproducible in process.
    fn closed_loopback() -> std::net::SocketAddr {
        // Reserve an ephemeral port and release it: the port was ours moments
        // ago, so nothing of ours is listening on it. A WELL-KNOWN port (the
        // discard service on 9, for instance) may legitimately be open on the
        // host, and a connection that is accepted instead of refused changes
        // the failure path these cases depend on.
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .expect("an ephemeral loopback port can be reserved");
        let port = listener
            .local_addr()
            .expect("the reserved port has an address")
            .port();
        drop(listener);
        std::net::SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), port)
    }

    /// A name source that never answers for `target` and answers every other
    /// name with a closed loopback address.
    #[derive(Debug)]
    struct HangForTarget {
        target: String,
    }

    impl NameSource for HangForTarget {
        fn lookup(&self, host: String) -> LookupFuture {
            if host == self.target {
                return Box::pin(std::future::pending());
            }
            Box::pin(async move { Ok(vec![closed_loopback()]) })
        }
    }

    /// A name source that hangs on its FIRST lookup and answers after it.
    ///
    /// Two requests to the SAME host, one resolution never coming back and the
    /// other one answering at once: only the attempt identity can tell them
    /// apart.
    #[derive(Debug)]
    struct FirstLookupHangs {
        calls: std::sync::atomic::AtomicUsize,
        first_started: Arc<tokio::sync::Notify>,
    }

    impl NameSource for FirstLookupHangs {
        fn lookup(&self, _host: String) -> LookupFuture {
            use std::sync::atomic::Ordering;
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                let first_started = Arc::clone(&self.first_started);
                return Box::pin(async move {
                    first_started.notify_one();
                    std::future::pending::<()>().await;
                    Ok(vec![])
                });
            }
            Box::pin(async move { Ok(vec![closed_loopback()]) })
        }
    }

    /// Send with an attempt scope that covers BOTH the send and the mapping.
    ///
    /// The scope is what production installs around the attempt; a failure
    /// mapped outside it finds no attempt, and the cause degrades to
    /// `unknown` — the honest answer, never a wrong one.
    async fn cause_of_scoped_send(client: &wreq::Client, url: &url::Url) -> NetworkCause {
        let token = AttemptToken::new();
        let request_started = std::time::Instant::now();
        CURRENT_ATTEMPT
            .scope(token, async {
                client
                    .get(url.as_str())
                    .send()
                    .await
                    .map_err(|e| cause_of(e, url, request_started))
            })
            .await
            .expect_err("the request must fail")
    }

    /// A client whose resolver hangs for `target` and answers everything else.
    fn client_hanging_for(target: &str) -> wreq::Client {
        wreq::Client::builder()
            // wreq does not follow redirects unless the policy says so.
            .redirect(wreq::redirect::Policy::limited(10))
            .connect_timeout(std::time::Duration::from_millis(300))
            .dns_resolver(resolver_over_with(
                Arc::new(HangForTarget {
                    target: target.to_owned(),
                }),
                true,
            ))
            .build()
            .expect("the test client must build")
    }

    /// THE PRODUCTION WIRING: the downloader installs the attempt scope, so a
    /// name that never comes back is attributed to the RESOLUTION.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn the_downloader_attributes_a_hung_resolution_to_its_own_attempt() {
        use crate::domain::downloader_port::Downloader;
        use crate::domain::error::mapping::is_resolution_failure;
        use crate::infrastructure::downloader::wreq_downloader::WreqDownloader;

        let client = client_hanging_for(HOST);
        let downloader = WreqDownloader::from_client_with_retry(client, 5, 0, 1, 1);
        let url = url::Url::parse(&format!("http://{HOST}/")).expect("the test URL parses");

        let err = downloader
            .fetch(&url)
            .await
            .expect_err("a name that never comes back must fail the fetch");

        assert!(
            is_resolution_failure(&err),
            "the failure must be attributed to the resolution: {err}"
        );
    }

    /// Without an attempt scope the failure cannot be attributed: the mark
    /// belongs to no attempt this classifier can see, so the cause stays
    /// undecided. This is the conservative half of the contract — a wrong
    /// attribution is worse than an honest `unknown`.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn without_an_attempt_scope_a_hung_resolution_is_not_attributed() {
        let url = url::Url::parse(&format!("http://{HOST}/")).expect("the test URL parses");
        let client = client_hanging_for(HOST);

        let request_started = std::time::Instant::now();
        let err = send_until_the_connect_deadline(&client, &url).await;

        let cause = cause_of(err, &url, request_started);
        assert_eq!(
            cause,
            NetworkCause::Unknown,
            "without an attempt scope the failure cannot be attributed: {cause:?}"
        );
    }

    /// WITH the scope, the same failure is attributed to the resolution.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn the_attempt_scope_attributes_a_hung_resolution() {
        let url = url::Url::parse(&format!("http://{HOST}/")).expect("the test URL parses");
        let client = client_hanging_for(HOST);

        let cause = cause_of_scoped_send(&client, &url).await;
        assert_eq!(
            cause,
            NetworkCause::DnsResolution,
            "a name that never came back is a DNS failure"
        );
    }

    /// A name that CAME BACK keeps its own cause: the resolution is not to be
    /// blamed for a handshake that never completed.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn a_resolved_name_keeps_its_connect_failure() {
        let url = url::Url::parse(&format!("http://{HOST}/")).expect("the test URL parses");
        // The resolver answers for every name: the name comes back, and the
        // connect is refused.
        let client = client_hanging_for("never-asked.test");

        let cause = cause_of_scoped_send(&client, &url).await;
        assert_eq!(
            cause,
            NetworkCause::ConnectRefused,
            "a resolved name must never be blamed on DNS: {cause:?}"
        );
    }

    /// TWO requests to the SAME host: the one whose name never comes back is a
    /// DNS failure, and the one whose name came back is not.
    ///
    /// This is the case the old tie-breaker got wrong: the successful
    /// resolution of one request used to silence the hung resolution of
    /// another.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn a_concurrent_attempt_keeps_its_own_cause() {
        let first_started = Arc::new(tokio::sync::Notify::new());
        let client = wreq::Client::builder()
            .connect_timeout(std::time::Duration::from_millis(300))
            .dns_resolver(resolver_over_with(
                Arc::new(FirstLookupHangs {
                    calls: std::sync::atomic::AtomicUsize::new(0),
                    first_started: Arc::clone(&first_started),
                }),
                true,
            ))
            .build()
            .expect("the test client must build");
        let url = url::Url::parse(&format!("http://{HOST}/")).expect("the test URL parses");

        let hung = tokio::spawn({
            let client = client.clone();
            let url = url.clone();
            async move { cause_of_scoped_send(&client, &url).await }
        });
        tokio::time::timeout(std::time::Duration::from_secs(5), first_started.notified())
            .await
            .expect("the first resolution must start");
        let other = cause_of_scoped_send(&client, &url).await;

        assert_eq!(
            other,
            NetworkCause::ConnectRefused,
            "the request whose name came back must not be blamed on DNS: {other:?}"
        );
        let hung = hung.await.expect("the hung request must not panic");
        assert_eq!(
            hung,
            NetworkCause::DnsResolution,
            "the request whose name never came back is a DNS failure"
        );
    }

    /// The REDIRECT HOP owns the failure: the hop's name never came back, so
    /// the failure belongs to the resolution — even though the transport error
    /// only carries the ORIGINAL request's URI (#2825).
    ///
    /// The evidence is the attempt's own mark: it was made while the hop was
    /// being resolved, and it carries the hop's host.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn the_redirect_hop_owns_the_failure() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        const HOP: &str = "webfang-redirect-hop.test";

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(302).insert_header("location", &format!("http://{HOP}/")),
            )
            .mount(&server)
            .await;

        let client = client_hanging_for(HOP);
        // The first hop is an IP literal: wreq parses it directly and never
        // asks the resolver for it.
        let url = url::Url::parse(&server.uri()).expect("the mock URL parses");

        let cause = cause_of_scoped_send(&client, &url).await;
        assert_eq!(
            cause,
            NetworkCause::DnsResolution,
            "the hop whose name never came back is the DNS failure"
        );
    }
}
