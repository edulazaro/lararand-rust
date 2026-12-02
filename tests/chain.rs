mod common;

use lararand::{Error, Randomness};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

use common::{
    configure, empty_chain, longer_chain, plain, public_then_system, quantum_alone, quantum_then_system, unknown_chain,
};

/// The whole chain, not just the outermost decorator, because the nesting order is what decides
/// whether an outage costs one timeout or one per handful of bytes. See `fallback_cost.rs` for what
/// each order actually does.
#[laravel::test(app = quantum_then_system)]
async fn the_container_assembles_the_configured_source(_app: Application) -> laravel::Result<()> {
    assert_eq!(
        lararand::describe().await?,
        "Buffer(Fallback(Cooldown(AnuQuantumSource), SystemSource))"
    );

    Ok(())
}

/// A chain of one has nothing underneath it, so a failure is an error.
///
/// That is the point of expressing this as a list rather than a boolean: leaving `system` off the
/// end is a visible statement about what is acceptable, where `fallback => false` read like a
/// feature being switched off.
#[laravel::test(app = quantum_alone)]
async fn a_chain_of_one_has_no_backup(_app: Application) -> laravel::Result<()> {
    assert_eq!(lararand::describe().await?, "Buffer(Cooldown(AnuQuantumSource))");

    Ok(())
}

#[laravel::test(app = longer_chain)]
async fn a_longer_chain_nests_each_source_over_the_next(_app: Application) -> laravel::Result<()> {
    assert_eq!(
        lararand::describe().await?,
        "Buffer(Fallback(Cooldown(AnuQuantumSource), Fallback(Cooldown(RandomOrgSource), SystemSource)))"
    );

    Ok(())
}

#[laravel::test(app = public_then_system)]
async fn the_container_wraps_each_source_in_its_own_cooldown(_app: Application) -> laravel::Result<()> {
    // The system source has no cooldown: it does not fail and costs nothing.
    assert_eq!(
        lararand::describe().await?,
        "Buffer(Fallback(Cooldown(AnuPublicSource), SystemSource))"
    );

    Ok(())
}

#[laravel::test(app = plain)]
async fn the_system_source_is_neither_buffered_nor_backed(_app: Application) -> laravel::Result<()> {
    assert_eq!(lararand::describe().await?, "SystemSource");

    Ok(())
}

#[laravel::test(app = empty_chain)]
async fn an_empty_chain_is_a_configuration_error(_app: Application) {
    let error = lararand::randomness().await.err().expect("an error");
    let error = error.downcast_ref::<Error>().expect("a lararand error");

    assert!(matches!(error, Error::InvalidArgument(message) if message.contains("chain is empty")));
}

#[laravel::test(app = unknown_chain)]
async fn an_unknown_chain_is_a_configuration_error_not_a_silent_default(_app: Application) {
    let error = lararand::randomness().await.err().expect("an error");
    let error = error.downcast_ref::<Error>().expect("a lararand error");

    assert!(matches!(error, Error::InvalidArgument(message) if message.contains("[nonexistent]")));
}

#[laravel::test(app = quantum_then_system)]
async fn an_unknown_driver_is_a_configuration_error() {
    let mut config = lararand::LararandConfig {
        chain: vec!["custom".to_owned()],
        ..Default::default()
    };

    config
        .sources
        .insert("custom".to_owned(), lararand::SourceConfig::driver("nonexistent"));

    let error = lararand::build(&config).err().expect("an error");

    assert!(
        matches!(error, Error::InvalidArgument(message) if message.contains("Unknown randomness driver [nonexistent]"))
    );
}

#[laravel::test(app = quantum_then_system)]
async fn a_source_without_a_driver_uses_its_own_name(_app: Application) {
    let mut config = lararand::LararandConfig {
        chain: vec!["system".to_owned(), "random_org".to_owned()],
        ..Default::default()
    };

    config.sources.get_mut("system").expect("the system entry").driver = None;
    config.sources.get_mut("random_org").expect("the entry").driver = None;
    config.sources.get_mut("random_org").expect("the entry").cooldown = 0;

    let source = lararand::build(&config).expect("a chain");

    assert_eq!(source.describe(), "Buffer(Fallback(SystemSource, RandomOrgSource))");
}

/// Only a cooldown above zero wraps a source, as in PHP. An entry that replaces a shipped one with
/// `SourceConfig::driver` has the package's timeout and no cooldown, the way a PHP entry without a
/// `cooldown` key has none, so the cooldown is asked for again.
#[laravel::test(app = plain)]
async fn replacing_a_shipped_entry_drops_its_cooldown_until_it_is_given_again(_app: Application) {
    let mut config = lararand::LararandConfig {
        chain: vec!["anu_public".to_owned(), "system".to_owned()],
        ..Default::default()
    };

    assert_eq!(
        lararand::build(&config).expect("a chain").describe(),
        "Buffer(Fallback(Cooldown(AnuPublicSource), SystemSource))"
    );

    config
        .sources
        .insert("anu_public".to_owned(), lararand::SourceConfig::driver("anu_public"));

    assert_eq!(
        lararand::build(&config).expect("a chain").describe(),
        "Buffer(Fallback(AnuPublicSource, SystemSource))"
    );

    config.sources.insert(
        "anu_public".to_owned(),
        lararand::SourceConfig::driver("anu_public").cooldown(120),
    );

    assert_eq!(
        lararand::build(&config).expect("a chain").describe(),
        "Buffer(Fallback(Cooldown(AnuPublicSource), SystemSource))"
    );
}

#[laravel::test(app = quantum_then_system)]
async fn a_draw_still_lands_when_the_remote_source_is_down(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        client::response().status(403).json(json!({ "message": "Forbidden" })),
    );

    let draw = lararand::distinct(7, 78).await?;

    assert_eq!(draw.len(), 7);
    http.assert_sent_count(1);

    Ok(())
}

#[laravel::test(app = quantum_then_system)]
async fn a_draw_deals_from_the_remote_bytes_when_it_answers(_app: Application) -> laravel::Result<()> {
    let _http = client::fake().with(
        "api.quantumnumbers.anu.edu.au*",
        json!({ "success": true, "data": (0..1024).map(|i| i % 256).collect::<Vec<_>>() }),
    );

    // The buffer asked for a block of 1024 and the chain served it from the quantum source: the
    // first draw reads the first byte, which is 0.
    assert_eq!(lararand::below(78).await?, 0);
    assert_eq!(lararand::below(78).await?, 1);

    Ok(())
}

#[laravel::test(app = quantum_alone)]
async fn without_a_backup_a_down_source_fails_the_draw(_app: Application) {
    let _http = client::fake().with("api.quantumnumbers.anu.edu.au*", 500);

    let error = lararand::int(1, 6).await.expect_err("the draw fails");
    let error = error.downcast_ref::<Error>().expect("a lararand error");

    assert!(matches!(error, Error::Unavailable(_)));
}

/// The configuration reads the PHP package's environment variables.
#[laravel::test(app = plain)]
async fn the_config_reads_the_same_environment_variables(_app: Application) {
    let app = configure(&["system"])
        .with_envs([
            ("LARARAND_BLOCK", "512"),
            ("ANU_PUBLIC_TIMEOUT", "9"),
            ("ANU_PUBLIC_COOLDOWN", "30"),
            ("QUANTUM_ANU_API_KEY", "from-env"),
            ("QUANTUM_ANU_TIMEOUT", "7"),
            ("QUANTUM_ANU_COOLDOWN", "60"),
            ("RANDOM_ORG_KEY", "ro-key"),
            ("RANDOM_ORG_TIMEOUT", "6"),
            ("RANDOM_ORG_COOLDOWN", "90"),
        ])
        .create();

    app.scope(async || {
        let config = laravel::config().section::<lararand::LararandConfig>().clone();

        assert_eq!(config.block, 512);
        assert_eq!(config.chain, vec!["system".to_owned()]);
        assert_eq!(config.sources["anu_public"].timeout, 9);
        assert_eq!(config.sources["anu_public"].cooldown, 30);
        assert_eq!(config.sources["anu_quantum"].timeout, 7);
        assert_eq!(config.sources["anu_quantum"].cooldown, 60);
        assert_eq!(config.sources["random_org"].timeout, 6);
        assert_eq!(config.sources["random_org"].cooldown, 90);
    })
    .await;
}

#[laravel::test(app = plain)]
async fn the_defaults_are_the_php_packages(_app: Application) {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(lararand::LararandServiceProvider::new());
        })
        .create();

    app.scope(async || {
        let config = laravel::config().section::<lararand::LararandConfig>().clone();

        assert_eq!(config.chain, vec!["system".to_owned()]);
        assert_eq!(config.block, 1024);
        assert_eq!(config.sources["system"].driver.as_deref(), Some("system"));
        assert_eq!(config.sources["anu_public"].timeout, 4);
        assert_eq!(config.sources["anu_public"].cooldown, 120);
        assert_eq!(config.sources["anu_quantum"].cooldown, 864_000);
        assert_eq!(config.sources["anu_quantum"].key, None);
        assert_eq!(config.sources["random_org"].cooldown, 3600);
        assert_eq!(config.sources["random_org"].key, None);
    })
    .await;
}

#[laravel::test(app = plain)]
async fn the_facade_functions_are_the_manager_methods(_app: Application) -> laravel::Result<()> {
    assert_eq!(lararand::bytes(32).await?.len(), 32);
    assert!((0..78).contains(&lararand::below(78).await?));
    assert!((1..=6).contains(&lararand::int(1, 6).await?));
    assert_eq!(lararand::ints(5, 1, 6).await?.len(), 5);
    assert_eq!(lararand::distinct(6, 49).await?.len(), 6);
    assert_eq!(lararand::shuffle(vec![1, 2, 3]).await?.len(), 3);
    assert_eq!(lararand::pick(vec!["a", "b", "c"], 2).await?.len(), 2);
    assert!(["a", "b"].contains(&lararand::one(["a", "b"]).await?));
    assert!((0.0..1.0).contains(&lararand::float().await?));
    assert_eq!(lararand::string(12).await?.len(), 12);
    assert_eq!(lararand::string_with(5, "x").await?, "xxxxx");

    let manager: Randomness = (*lararand::randomness().await?).clone();

    assert_eq!(manager.bytes(3).await?.len(), 3);

    Ok(())
}
