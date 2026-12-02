mod common;

use std::error::Error as _;

use base64::Engine;
use lararand::sources::{AnuPublicSource, AnuQuantumSource, RandomOrgSource, SystemSource};
use lararand::{Buffer, Fallback, RandomSource};
use laravel::http::client::{self, Error as HttpError};
use laravel::testing::prelude::*;
use serde_json::json;

use common::{BrokenSource, SequenceSource, plain};

#[laravel::test(app = plain)]
async fn the_system_source_returns_the_bytes_asked_for(_app: Application) {
    assert_eq!(SystemSource.bytes(32).await.unwrap().len(), 32);
    assert!(SystemSource.bytes(0).await.unwrap().is_empty());
}

#[laravel::test(app = plain)]
async fn the_system_source_does_not_repeat_itself(_app: Application) {
    let first = SystemSource.bytes(32).await.unwrap();
    let second = SystemSource.bytes(32).await.unwrap();

    assert_ne!(first, second);
}

/// The point of the buffer: a deal is many small asks, and each one must not be a request.
/// Unbuffered, shuffling 78 cards is 77 HTTP calls.
#[tokio::test]
async fn the_buffer_turns_many_small_asks_into_one_fetch() {
    let upstream = SequenceSource::new(0..=255);
    let buffered = Buffer::from_arc(upstream.clone(), 256);

    for _ in 0..200 {
        assert_eq!(buffered.bytes(1).await.unwrap().len(), 1);
    }

    assert_eq!(upstream.calls(), 1);
}

#[tokio::test]
async fn the_buffer_keeps_what_it_did_not_hand_out() {
    let upstream = SequenceSource::new(0..=15);
    let buffered = Buffer::from_arc(upstream.clone(), 8);

    assert_eq!(buffered.bytes(3).await.unwrap(), vec![0, 1, 2]);
    assert_eq!(buffered.bytes(2).await.unwrap(), vec![3, 4]);
    assert_eq!(upstream.calls(), 1);
}

#[tokio::test]
async fn an_ask_larger_than_the_block_goes_straight_through() {
    let upstream = SequenceSource::new(0..=255);
    let buffered = Buffer::from_arc(upstream.clone(), 8);

    assert_eq!(buffered.bytes(64).await.unwrap().len(), 64);
    assert_eq!(upstream.calls(), 1);
}

#[tokio::test]
async fn the_buffer_tops_up_instead_of_dropping_what_is_left() {
    let upstream = SequenceSource::new(0..=15);
    let buffered = Buffer::from_arc(upstream.clone(), 4);

    assert_eq!(buffered.bytes(3).await.unwrap(), vec![0, 1, 2]);
    // One byte is left (3); asking for two fetches a block and keeps the leftover in front.
    assert_eq!(buffered.bytes(2).await.unwrap(), vec![3, 4]);
    assert_eq!(upstream.calls(), 2);
}

#[laravel::test(app = plain)]
async fn the_fallback_covers_a_source_that_is_down(_app: Application) {
    let broken = std::sync::Arc::new(BrokenSource::default());
    let source = Fallback::from_arcs(broken.clone(), std::sync::Arc::new(SystemSource));

    assert_eq!(source.bytes(16).await.unwrap().len(), 16);
    assert_eq!(broken.calls(), 1);
}

#[tokio::test]
async fn the_fallback_fails_when_the_backup_fails_too() {
    let source = Fallback::new(BrokenSource::default(), BrokenSource::default());

    assert!(source.bytes(4).await.is_err());
}

#[laravel::test(app = plain)]
async fn the_anu_source_reads_the_documented_response(_app: Application) {
    let http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        json!({ "success": true, "type": "uint8", "length": 4, "data": [0, 127, 255, 42] }),
    );

    let bytes = AnuQuantumSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap();

    assert_eq!(bytes, vec![0x00, 0x7F, 0xFF, 0x2A]);

    http.assert_sent(|request| {
        request.has_header("x-api-key", "a-key")
            && request.url().contains("length=4")
            && request.url().contains("type=uint8")
    });
}

/// An exhausted quota answers 200 with `success: false`. Trusting the status code alone would take
/// `data` as null and deal from nothing.
#[laravel::test(app = plain)]
async fn the_anu_source_rejects_a_two_hundred_that_is_not_a_success(_app: Application) {
    let _http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        json!({ "success": false, "message": "Quota exceeded" }),
    );

    let error = AnuQuantumSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("Quota exceeded"), "{error}");
}

#[laravel::test(app = plain)]
async fn the_anu_source_reports_a_rejected_key(_app: Application) {
    let _http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        client::response().status(403).json(json!({ "message": "Forbidden" })),
    );

    let error = AnuQuantumSource::new(Some("wrong".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("403"), "{error}");
    assert!(error.to_string().contains("Forbidden"), "{error}");
}

#[laravel::test(app = plain)]
async fn the_anu_source_reports_an_unreadable_body(_app: Application) {
    let _http = client::fake().with("api.quantumnumbers.anu.edu.au*", "<html>nope</html>");

    let error = AnuQuantumSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("unreadable body"), "{error}");
}

#[laravel::test(app = plain)]
async fn the_anu_source_rejects_a_short_answer(_app: Application) {
    let _http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        json!({ "success": true, "data": [1, 2] }),
    );

    assert!(
        AnuQuantumSource::new(Some("a-key".to_owned()), 4)
            .bytes(4)
            .await
            .is_err()
    );
}

#[laravel::test(app = plain)]
async fn the_anu_source_rejects_a_value_that_is_not_a_byte(_app: Application) {
    for data in [
        json!([1, 2, 3, 256]),
        json!([1, 2, 3, -1]),
        json!([1, 2, 3, 1.5]),
        json!([1, 2, 3, "4"]),
    ] {
        let _http = client::fake().with(
            "api.quantumnumbers.anu.edu.au*",
            json!({ "success": true, "data": data }),
        );

        let error = AnuQuantumSource::new(Some("a-key".to_owned()), 4)
            .bytes(4)
            .await
            .unwrap_err();

        assert!(error.to_string().contains("not a byte"), "{error}");
    }
}

#[laravel::test(app = plain)]
async fn the_anu_source_splits_an_ask_beyond_the_per_request_cap(_app: Application) {
    let http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        client::sequence()
            .push(json!({ "success": true, "data": vec![7; 1024] }))
            .push(json!({ "success": true, "data": vec![9; 10] })),
    );

    let bytes = AnuQuantumSource::new(Some("a-key".to_owned()), 4)
        .bytes(1034)
        .await
        .unwrap();

    assert_eq!(bytes.len(), 1034);
    assert_eq!(&bytes[..2], &[7, 7]);
    assert_eq!(&bytes[1024..], &[9; 10]);
    http.assert_sent_count(2);
}

#[laravel::test(app = plain)]
async fn a_source_without_a_key_says_so_instead_of_calling(_app: Application) {
    let http = client::fake();

    for key in [None, Some(String::new()), Some("   ".to_owned())] {
        let error = AnuQuantumSource::new(key, 4).bytes(4).await.unwrap_err();

        assert!(error.to_string().contains("API key"), "{error}");
    }

    let error = RandomOrgSource::new(None, 4).bytes(4).await.unwrap_err();

    assert!(error.to_string().contains("API key"), "{error}");

    http.assert_nothing_sent();
}

#[laravel::test(app = plain)]
async fn the_random_org_source_decodes_a_blob(_app: Application) {
    let blob = base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3, 4]);
    let http = client::fake().with(
        "api.random.org/*",
        json!({ "result": { "random": { "data": [blob] } } }),
    );

    assert_eq!(
        RandomOrgSource::new(Some("a-key".to_owned()), 4)
            .bytes(4)
            .await
            .unwrap(),
        vec![1, 2, 3, 4]
    );

    http.assert_sent(|request| {
        let body = request.data();

        request.url() == "https://api.random.org/json-rpc/4/invoke"
            && body["jsonrpc"] == "2.0"
            && body["method"] == "generateBlobs"
            && body["params"]["apiKey"] == "a-key"
            && body["params"]["n"] == 1
            // generateBlobs counts BITS, not bytes.
            && body["params"]["size"] == 32
            && body["params"]["format"] == "base64"
            && body["id"] == 1
    });
}

/// JSON-RPC answers 200 even when it failed; the error is in the body.
#[laravel::test(app = plain)]
async fn the_random_org_source_reads_the_error_inside_a_two_hundred(_app: Application) {
    let _http = client::fake().with(
        "api.random.org/*",
        json!({ "error": { "message": "Bit quota exceeded" } }),
    );

    let error = RandomOrgSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("Bit quota exceeded"), "{error}");
}

#[laravel::test(app = plain)]
async fn the_random_org_source_reports_a_bad_status_and_a_short_blob(_app: Application) {
    let _http = client::fake().with("api.random.org/*", 503);

    let error = RandomOrgSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("HTTP 503"), "{error}");

    let blob = base64::engine::general_purpose::STANDARD.encode([1u8, 2]);
    let _http = client::fake().with(
        "api.random.org/*",
        json!({ "result": { "random": { "data": [blob] } } }),
    );

    let error = RandomOrgSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("did not return the 4 bytes"), "{error}");

    let _http = client::fake().with(
        "api.random.org/*",
        json!({ "result": { "random": { "data": ["not base64 !!"] } } }),
    );

    assert!(
        RandomOrgSource::new(Some("a-key".to_owned()), 4)
            .bytes(4)
            .await
            .is_err()
    );
}

#[laravel::test(app = plain)]
async fn a_connection_that_fails_is_unavailable_not_a_panic(_app: Application) {
    let _http = client::fake().with("api.random.org/*", client::failed_connection());

    let error = RandomOrgSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("Could not reach random.org"), "{error}");
}

#[laravel::test(app = plain)]
async fn the_public_anu_source_needs_no_key_and_reads_the_response(_app: Application) {
    let http = client::fake().with(
        "qrng.anu.edu.au*",
        json!({ "type": "uint8", "length": 4, "data": [0, 127, 255, 42], "success": true }),
    );

    assert_eq!(
        AnuPublicSource::default().bytes(4).await.unwrap(),
        vec![0x00, 0x7F, 0xFF, 0x2A]
    );

    http.assert_sent(|request| {
        request.header("x-api-key").is_none()
            && request.url().starts_with("https://qrng.anu.edu.au/API/jsonI.php")
            && request.url().contains("length=4")
            && request.url().contains("type=uint8")
    });
}

/// The rate limit is an HTTP 500 carrying a SENTENCE, not JSON.
///
/// Verified against the live endpoint in the PHP package. Parsing the body as JSON first, which the
/// metered sibling can afford to do, turns a clear "one request per minute" into an opaque decoding
/// failure, and whoever reads that log goes looking for the wrong thing.
#[laravel::test(app = plain)]
async fn the_public_anu_source_reports_the_rate_limit_verbatim(_app: Application) {
    let _http = client::fake().with(
        "qrng.anu.edu.au*",
        client::response().status(500).body(
            "The QRNG API is limited to 1 requests per minute. For more requests, please visit \
             https://quantumnumbers.anu.edu.au or contact qrng@anu.edu.au.",
        ),
    );

    let error = AnuPublicSource::default().bytes(4).await.unwrap_err();

    assert!(
        error.to_string().contains("limited to 1 requests per minute"),
        "{error}"
    );
    assert!(error.to_string().contains("500"), "{error}");
}

#[laravel::test(app = plain)]
async fn the_public_anu_source_rejects_a_short_answer(_app: Application) {
    let _http = client::fake().with("qrng.anu.edu.au*", json!({ "success": true, "data": [1, 2] }));

    assert!(AnuPublicSource::default().bytes(4).await.is_err());
}

#[laravel::test(app = plain)]
async fn the_public_anu_source_rejects_a_two_hundred_that_is_not_json(_app: Application) {
    let _http = client::fake().with("qrng.anu.edu.au*", "maintenance");

    let error = AnuPublicSource::default().bytes(4).await.unwrap_err();

    assert!(error.to_string().contains("not a success: maintenance"), "{error}");
}

#[laravel::test(app = plain)]
async fn the_public_anu_source_splits_an_ask_beyond_the_per_request_cap(_app: Application) {
    let http = client::fake().with(
        "qrng.anu.edu.au*",
        client::sequence()
            .push(json!({ "success": true, "data": vec![7; 1024] }))
            .push(json!({ "success": true, "data": vec![9; 10] })),
    );

    assert_eq!(AnuPublicSource::default().bytes(1034).await.unwrap().len(), 1034);
    http.assert_sent_count(2);
}

/// The guard itself, tested.
///
/// Laravel Rust's fake answers an unmatched request with an empty 200 unless stray requests are
/// prevented, which is how the PHP suite's `TestCase` runs. A source reports a transport failure as
/// its own kind of failure, and what matters is what is underneath it.
#[laravel::test(app = plain)]
async fn a_source_cannot_reach_the_network_from_a_test(_app: Application) {
    let _http = client::fake().prevent_stray_requests();

    let error = AnuQuantumSource::new(Some("a-key".to_owned()), 4)
        .bytes(4)
        .await
        .unwrap_err();
    let cause = error
        .source()
        .and_then(|source| source.downcast_ref::<HttpError>())
        .expect("the HTTP error underneath");

    assert!(
        matches!(cause, HttpError::Invalid(invalid) if invalid.is_stray()),
        "{cause:?}"
    );
}
