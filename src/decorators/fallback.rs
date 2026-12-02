use std::sync::Arc;

use async_trait::async_trait;

use crate::error::RandomnessUnavailable;
use crate::source::RandomSource;

/// A preferred source with another one underneath. Every fall is logged.
///
/// Only [`RandomnessUnavailable`] is a reason to fall: a source can fail in no other way.
pub struct Fallback {
    preferred: Arc<dyn RandomSource>,
    backup: Arc<dyn RandomSource>,
}

impl Fallback {
    /// Wrap the preferred source over the one that covers it.
    pub fn new(preferred: impl RandomSource + 'static, backup: impl RandomSource + 'static) -> Self {
        Self::from_arcs(Arc::new(preferred), Arc::new(backup))
    }

    /// The same, for sources that are already shared.
    pub fn from_arcs(preferred: Arc<dyn RandomSource>, backup: Arc<dyn RandomSource>) -> Self {
        Self { preferred, backup }
    }
}

#[async_trait]
impl RandomSource for Fallback {
    /// Bytes from the preferred source, or from the backup with a warning logged.
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        match self.preferred.bytes(count).await {
            Ok(bytes) => Ok(bytes),
            Err(error) => {
                tracing::warn!(
                    preferred = %self.preferred.name(),
                    backup = %self.backup.name(),
                    reason = %error,
                    "The preferred source of randomness failed; falling back."
                );

                self.backup.bytes(count).await
            }
        }
    }

    fn describe(&self) -> String {
        format!("Fallback({}, {})", self.preferred.describe(), self.backup.describe())
    }
}
