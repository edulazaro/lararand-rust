mod common;

use std::sync::Arc;

use lararand::sources::AnuPublicSource;
use lararand::{Cooldown, RandomSource};
use laravel::cache;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

use common::{BrokenSource, plain, public_then_system};

async fn forget(name: &str) {
    cache::manager()
        .default_store()
        .expect("the default store")
        .forget(&format!("lararand:cooldown:{name}"))
        .await
        .expect("the cache");
}

/// The point of the whole class: a source that just refused is not asked again.
///
/// The ANU public endpoint allows one request per minute. Without this, every buffer refill spends
/// a round trip rediscovering that, and on a metered provider it spends quota rediscovering that
/// the quota is gone.
#[laravel::test(app = plain)]
async fn it_stops_asking_a_source_that_just_refused(_app: Application) {
    let dead = Arc::new(BrokenSource::default());
    let source = Cooldown::from_arc(dead.clone(), "stops", 120);

    for _ in 0..20 {
        assert!(source.bytes(8).await.is_err());
    }

    assert_eq!(
        dead.calls(),
        1,
        "the wrapped source must be tried once, not twenty times"
    );
}

#[laravel::test(app = plain)]
async fn it_says_why_it_is_resting(_app: Application) {
    let source = Cooldown::new(BrokenSource::default(), "says_why", 120);

    // The first call is the real failure.
    assert!(source.bytes(8).await.is_err());

    let error = source.bytes(8).await.unwrap_err();

    assert!(
        error
            .to_string()
            .contains("[says_why] is resting for up to 120 more seconds after: Down."),
        "{error}"
    );
}

#[laravel::test(app = plain)]
async fn it_asks_again_once_the_rest_has_expired(_app: Application) {
    let dead = Arc::new(BrokenSource::default());
    let source = Cooldown::from_arc(dead.clone(), "expires", 120);

    assert!(source.bytes(8).await.is_err());

    // What expiry looks like from this class's side.
    forget("expires").await;

    assert!(source.bytes(8).await.is_err());
    assert_eq!(dead.calls(), 2);
}

#[laravel::test(app = plain)]
async fn a_cooldown_of_zero_never_rests(_app: Application) {
    let dead = Arc::new(BrokenSource::default());
    let source = Cooldown::from_arc(dead.clone(), "zero", 0);

    for _ in 0..3 {
        assert!(source.bytes(8).await.is_err());
    }

    assert_eq!(dead.calls(), 3);
}

#[laravel::test(app = plain)]
async fn a_source_that_works_never_rests(_app: Application) {
    let _http = client::fake().with("qrng.anu.edu.au*", json!({ "success": true, "data": [1, 2, 3, 4] }));
    let source = Cooldown::new(AnuPublicSource::default(), "works", 120);

    for _ in 0..3 {
        assert_eq!(source.bytes(4).await.unwrap(), vec![1, 2, 3, 4]);
    }
}

/// A cache that is down must not take the randomness with it.
///
/// Getting this backwards means a site that cannot deal a card because memcached is restarting,
/// which is a far worse outage than the one the cooldown was saving. A store that does not exist
/// stands for a store that cannot be reached.
#[laravel::test(app = plain)]
async fn it_fails_open_when_the_cache_is_broken(_app: Application) {
    let _http = client::fake().with(
        "qrng.anu.edu.au*",
        json!({ "type": "uint8", "length": 4, "data": [1, 2, 3, 4], "success": true }),
    );

    let source = Cooldown::new(AnuPublicSource::default(), "open", 120).on_store("not-a-store");

    assert_eq!(source.bytes(4).await.unwrap(), vec![1, 2, 3, 4]);

    // And a failure is still the source's failure, not the cache's.
    let dead = Arc::new(BrokenSource::default());
    let source = Cooldown::from_arc(dead.clone(), "open", 120).on_store("not-a-store");

    for _ in 0..3 {
        let error = source.bytes(4).await.unwrap_err();

        assert_eq!(error.to_string(), "Down.");
    }

    assert_eq!(dead.calls(), 3);
}

/// The cooldown is remembered in a SHARED store, so one worker learning that the quota is gone
/// spares every other worker from finding out too.
#[laravel::test(app = plain)]
async fn the_rest_is_shared_between_processes(_app: Application) {
    let first = Arc::new(BrokenSource::default());

    assert!(Cooldown::from_arc(first.clone(), "shared", 120).bytes(8).await.is_err());

    // A different object, as a second worker would build.
    let second = Arc::new(BrokenSource::default());

    assert!(
        Cooldown::from_arc(second.clone(), "shared", 120)
            .bytes(8)
            .await
            .is_err()
    );
    assert_eq!(second.calls(), 0, "the second worker must not repeat the discovery");
}

#[laravel::test(app = plain)]
async fn each_name_rests_on_its_own(_app: Application) {
    let one = Arc::new(BrokenSource::default());
    let other = Arc::new(BrokenSource::default());

    assert!(Cooldown::from_arc(one.clone(), "name_one", 120).bytes(8).await.is_err());
    assert!(
        Cooldown::from_arc(other.clone(), "name_other", 120)
            .bytes(8)
            .await
            .is_err()
    );
    assert_eq!(other.calls(), 1);
}

#[laravel::test(app = plain)]
async fn the_reason_kept_is_cut_to_three_hundred_characters(_app: Application) {
    struct Wordy;

    #[async_trait::async_trait]
    impl RandomSource for Wordy {
        async fn bytes(&self, _count: usize) -> Result<Vec<u8>, lararand::RandomnessUnavailable> {
            Err(lararand::RandomnessUnavailable::new("é".repeat(1000)))
        }
    }

    let source = Cooldown::new(Wordy, "wordy", 120);

    assert!(source.bytes(1).await.is_err());

    let error = source.bytes(1).await.unwrap_err();
    let reason = error.to_string();

    assert!(reason.ends_with(&"é".repeat(300)));
    assert!(!reason.ends_with(&"é".repeat(301)));
}

/// End to end: through the chain the provider builds, a refusal is paid for once and the draws that
/// follow never knock on the remote door again, even with the buffer empty.
#[laravel::test(app = public_then_system)]
async fn a_rate_limited_source_is_asked_once_across_buffer_refills(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(
        "qrng.anu.edu.au*",
        client::response()
            .status(500)
            .body("The QRNG API is limited to 1 requests per minute."),
    );

    // Asks larger than the block bypass the buffer, so each of these reaches the chain.
    for _ in 0..5 {
        assert_eq!(lararand::bytes(2048).await?.len(), 2048);
    }

    http.assert_sent_count(1);

    Ok(())
}
