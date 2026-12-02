use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::error::RandomnessUnavailable;
use crate::source::RandomSource;

/// Fetch bytes in blocks and serve them from memory.
///
/// A decorator, not a source: it cannot be named in `chain`. Without it a remote source costs an
/// HTTP request per few bytes drawn, and these providers meter calls.
pub struct Buffer {
    source: Arc<dyn RandomSource>,
    block: usize,
    buffer: Mutex<Vec<u8>>,
}

impl Buffer {
    /// Wrap a source so that its bytes are fetched `block` at a time.
    pub fn new(source: impl RandomSource + 'static, block: usize) -> Self {
        Self::from_arc(Arc::new(source), block)
    }

    /// The same, for a source that is already shared.
    pub fn from_arc(source: Arc<dyn RandomSource>, block: usize) -> Self {
        Self {
            source,
            block,
            buffer: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl RandomSource for Buffer {
    /// Exactly `count` bytes, refilling from the wrapped source when short.
    ///
    /// The lock is held across the refill, so concurrent draws wait for one fetch instead of each
    /// paying for their own.
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        if count == 0 {
            return Ok(Vec::new());
        }

        if count >= self.block {
            return self.source.bytes(count).await;
        }

        let mut buffer = self.buffer.lock().await;

        if buffer.len() < count {
            // Top up rather than replace: bytes dropped here have already been paid for.
            let fetched = self.source.bytes(self.block).await?;

            buffer.extend(fetched);
        }

        Ok(buffer.drain(..count).collect())
    }

    fn describe(&self) -> String {
        format!("Buffer({})", self.source.describe())
    }
}
