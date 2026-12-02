#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use lararand::{LararandConfig, LararandServiceProvider, RandomSource, RandomnessUnavailable};
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;

/// An application whose chain is the given source names, with keys for the remote sources that
/// need one so that the first thing to stop them is the fake HTTP client, not a missing key.
pub fn configure(chain: &[&str]) -> ApplicationBuilder {
    configure_with(chain, LararandServiceProvider::new())
}

/// The same, with a provider of your own, such as one that injects a source.
pub fn configure_with(chain: &[&str], provider: LararandServiceProvider) -> ApplicationBuilder {
    let chain: Vec<String> = chain.iter().map(|name| (*name).to_owned()).collect();

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("CACHE_STORE", "memory")])
        .with_providers(move |providers| {
            providers.add(provider.clone());
        })
        .with_config(move |config, _| {
            let lararand = config.section_mut::<LararandConfig>();

            lararand.chain = chain.clone();

            for name in ["anu_quantum", "random_org"] {
                if let Some(source) = lararand.sources.get_mut(name) {
                    source.key = Some("a-key".to_owned());
                }
            }
        })
}

/// The default configuration: the system source and nothing else.
pub fn plain() -> Application {
    configure(&["system"]).create()
}

pub fn quantum_then_system() -> Application {
    configure(&["anu_quantum", "system"]).create()
}

pub fn quantum_alone() -> Application {
    configure(&["anu_quantum"]).create()
}

pub fn longer_chain() -> Application {
    configure(&["anu_quantum", "random_org", "system"]).create()
}

pub fn public_then_system() -> Application {
    configure(&["anu_public", "system"]).create()
}

pub fn empty_chain() -> Application {
    configure(&[]).create()
}

pub fn unknown_chain() -> Application {
    configure(&["nonexistent"]).create()
}

/// A source that is always down.
#[derive(Default)]
pub struct BrokenSource {
    pub calls: AtomicUsize,
}

impl BrokenSource {
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl RandomSource for BrokenSource {
    async fn bytes(&self, _count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        self.calls.fetch_add(1, Ordering::SeqCst);

        Err(RandomnessUnavailable::new("Down."))
    }
}

/// A source that hands out bytes you chose, in order.
///
/// Randomness is the one thing you cannot test by looking at the output, so the only way to prove
/// the arithmetic is to remove the randomness: feed known bytes and assert the exact number that
/// comes out.
pub struct SequenceSource {
    values: Vec<u8>,
    cursor: AtomicUsize,
    pub calls: AtomicUsize,
}

impl SequenceSource {
    pub fn new(values: impl IntoIterator<Item = u8>) -> Arc<Self> {
        Arc::new(Self {
            values: values.into_iter().collect(),
            cursor: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
        })
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl RandomSource for SequenceSource {
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        self.calls.fetch_add(1, Ordering::SeqCst);

        let start = self.cursor.fetch_add(count, Ordering::SeqCst);

        self.values
            .get(start..start + count)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| RandomnessUnavailable::new("The scripted sequence ran out."))
    }
}
