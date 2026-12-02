mod common;

use std::sync::Arc;

use lararand::sources::SystemSource;
use lararand::{Buffer, Fallback, LararandServiceProvider, Randomness};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

use common::{BrokenSource, SequenceSource, quantum_then_system};

/// What a draw costs while the remote source is down.
///
/// Not a micro-benchmark. Every attempt against a dead provider is a whole timeout, so where the
/// retry sits decides whether an outage costs one of them or one per handful of bytes, and the
/// second reads to whoever is waiting as the site being broken.
#[tokio::test]
async fn a_dead_source_is_retried_once_per_block_and_not_once_per_byte() {
    let dead = Arc::new(BrokenSource::default());

    // The order the service provider builds.
    let source = Buffer::new(Fallback::from_arcs(dead.clone(), Arc::new(SystemSource)), 1024);

    Randomness::new(source).distinct(7, 78).await.unwrap();

    assert_eq!(dead.calls(), 1);
}

/// The other nesting, kept as a test so the reason for the order does not get lost.
#[tokio::test]
async fn buffering_inside_the_fallback_retries_for_every_scrap() {
    let dead = Arc::new(BrokenSource::default());

    let source = Fallback::new(Buffer::from_arc(dead.clone(), 1024), SystemSource);

    Randomness::new(source).distinct(7, 78).await.unwrap();

    // The buffer never fills, because what fills it is what fails.
    assert!(dead.calls() > 5, "{} calls", dead.calls());
}

/// The buffer must outlive one draw, or a metered provider is charged per draw.
///
/// ANU's free tier is 100 requests a month. Resolved fresh each time, that is 100 draws a month;
/// held for the life of the process it is a few hundred draws per request.
#[laravel::test(app = quantum_then_system)]
async fn the_buffer_survives_between_draws(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        json!({ "success": true, "data": (0..1024).map(|i| i % 256).collect::<Vec<_>>() }),
    );

    for _ in 0..20 {
        lararand::distinct(7, 78).await?;
    }

    http.assert_sent_count(1);

    Ok(())
}

/// And the fallback must not quietly become the normal path: a working provider still serves the
/// draw.
#[tokio::test]
async fn a_working_source_is_the_one_that_gets_used() {
    let upstream = SequenceSource::new((0..=255).cycle().take(4096));
    let source = Buffer::new(Fallback::from_arcs(upstream.clone(), Arc::new(SystemSource)), 1024);

    Randomness::new(source).distinct(7, 78).await.unwrap();

    assert_eq!(upstream.calls(), 1);
}

/// An injected source replaces the configured chain, as `app->instance(Randomness::class, ...)` does.
#[laravel::test(app = scripted)]
async fn an_injected_source_replaces_the_chain(_app: Application) -> laravel::Result<()> {
    assert_eq!(lararand::describe().await?, "SequenceSource");
    assert_eq!(lararand::int(10, 12).await?, 10);
    assert_eq!(lararand::int(10, 12).await?, 11);
    assert_eq!(lararand::int(10, 12).await?, 12);

    Ok(())
}

fn scripted() -> Application {
    common::configure_with(
        &["anu_quantum", "system"],
        LararandServiceProvider::new().using(SequenceSource::new([0, 1, 2])),
    )
    .create()
}
