use std::sync::Arc;

use async_trait::async_trait;
use laravel::cache;
use laravel::time::ToSpan;

use crate::error::RandomnessUnavailable;
use crate::source::RandomSource;

const PREFIX: &str = "lararand:cooldown:";

/// Stops asking a source that has just told you no.
///
/// A decorator, not a source: a failure is remembered in the cache and the source refused on its
/// behalf until the cooldown expires. It should last about as long as the window the provider
/// measures, minutes for a minute-rate, days for a monthly quota.
///
/// Fails OPEN. Every cache call is guarded, so a cache that is down or not yet booted never makes
/// the randomness unavailable.
pub struct Cooldown {
    source: Arc<dyn RandomSource>,
    name: String,
    seconds: u64,
    store: Option<String>,
}

impl Cooldown {
    /// Protect `source`, remembered under `name` for `seconds` after a failure. Zero disables it.
    ///
    /// The state lives in the application's default cache store.
    pub fn new(source: impl RandomSource + 'static, name: impl Into<String>, seconds: u64) -> Self {
        Self::from_arc(Arc::new(source), name, seconds)
    }

    /// The same, for a source that is already shared.
    pub fn from_arc(source: Arc<dyn RandomSource>, name: impl Into<String>, seconds: u64) -> Self {
        Self {
            source,
            name: name.into(),
            seconds,
            store: None,
        }
    }

    /// Remember failures in a named cache store instead of the default one.
    #[must_use]
    pub fn on_store(mut self, store: impl Into<String>) -> Self {
        self.store = Some(store.into());

        self
    }

    fn key(&self) -> String {
        format!("{PREFIX}{}", self.name)
    }

    fn repository(&self) -> laravel::Result<cache::Repository> {
        match &self.store {
            Some(store) => cache::store(store),
            None => cache::manager().default_store(),
        }
    }

    /// The reason this source is resting, or `None` if it is not.
    async fn resting(&self) -> Option<String> {
        if self.seconds == 0 {
            return None;
        }

        self.repository().ok()?.get::<String>(&self.key()).await.ok().flatten()
    }

    /// Remember that this source failed.
    async fn rest(&self, reason: &str) {
        if self.seconds == 0 {
            return;
        }

        let Ok(repository) = self.repository() else {
            return;
        };

        // The source already failed and the chain covers for it; all that is lost if this fails is
        // the saving on the next attempt.
        let _ = repository
            .put(
                &self.key(),
                reason.chars().take(300).collect::<String>(),
                (self.seconds as i64).seconds(),
            )
            .await;
    }
}

#[async_trait]
impl RandomSource for Cooldown {
    /// Exactly `count` random bytes, unless this source is resting.
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        if let Some(reason) = self.resting().await {
            return Err(RandomnessUnavailable::new(format!(
                "[{}] is resting for up to {} more seconds after: {reason}",
                self.name, self.seconds
            )));
        }

        match self.source.bytes(count).await {
            Ok(bytes) => Ok(bytes),
            Err(error) => {
                self.rest(&error.to_string()).await;

                Err(error)
            }
        }
    }

    fn name(&self) -> String {
        self.source.name()
    }

    fn describe(&self) -> String {
        format!("Cooldown({})", self.source.describe())
    }
}
