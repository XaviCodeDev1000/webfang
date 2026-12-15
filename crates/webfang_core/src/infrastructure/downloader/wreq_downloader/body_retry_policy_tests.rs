//! Pin for the fixed no-retry policy on mid-body errors (epic #3576 Fase 1 /
//! #2948, rama NO): a 2xx whose body stream fails mid-way is returned as an
//! error WITHOUT re-entering the retry loop — exactly one outbound request.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::test_support::{ensure_waf_inspector, test_downloader_with_backoff};
use super::*;

/// 2xx with `Content-Length: 100` whose socket closes after 3 body bytes: the
/// bounded body read fails mid-stream. With `max_retries = 3`, a retry loop
/// around the body read would produce 4 requests; the fixed policy produces
/// exactly 1 and still surfaces the error classified `TransientRetriable`
/// (the class describes the error, it is not a retry promise).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn mid_body_failure_is_not_retried_and_surfaces_transient_class() {
    ensure_waf_inspector();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the fixture binds");
    let addr = listener.local_addr().expect("the fixture has an address");
    let requests = Arc::new(AtomicUsize::new(0));
    let requests_in_fixture = Arc::clone(&requests);
    let origin = tokio::spawn(async move {
        loop {
            let accepted =
                tokio::time::timeout(std::time::Duration::from_millis(500), listener.accept())
                    .await;
            let Ok(Ok((mut socket, _))) = accepted else {
                break; // no further connection within the window: the fetch ended
            };
            requests_in_fixture.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0_u8; 1024];
            let _ = socket.read(&mut buf).await;
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 100\r\nConnection: close\r\n\r\nabc",
                )
                .await
                .expect("the fixture answers");
            socket.shutdown().await.expect("the fixture closes");
        }
    });

    let dl = test_downloader_with_backoff(3, 10, 50);
    let url: Url = format!("http://{addr}/").parse().unwrap();
    let err = dl
        .fetch(&url)
        .await
        .expect_err("the truncated mid-body read fails the fetch");
    origin.await.expect("the fixture task completes");

    assert_eq!(
        requests.load(Ordering::SeqCst),
        1,
        "body-phase errors never re-enter the retry loop: exactly one request, got {err:?}"
    );
    assert_eq!(
        err.classify(),
        crate::domain::error::ErrorClass::TransientRetriable,
        "classification still labels the error TransientRetriable: {err:?}"
    );
}
