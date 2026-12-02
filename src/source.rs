use std::sync::Arc;

use async_trait::async_trait;

use crate::error::RandomnessUnavailable;

/// Where randomness comes from. One method, and it is bytes.
///
/// [`Randomness`](crate::Randomness) derives integers and shuffles, so rejection sampling lives in
/// one place.
#[async_trait]
pub trait RandomSource: Send + Sync {
    /// Return exactly `count` uniformly distributed random bytes.
    ///
    /// # Errors
    ///
    /// Fails with [`RandomnessUnavailable`] when the source cannot deliver. It is the only failure
    /// a fallback moves on from.
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable>;

    /// The name this source goes by in logs and in [`describe`](Self::describe).
    fn name(&self) -> String {
        let full = std::any::type_name::<Self>();

        full.rsplit("::").next().unwrap_or(full).to_owned()
    }

    /// The shape of the chain below this source, such as `Buffer(Fallback(AnuPublicSource, SystemSource))`.
    fn describe(&self) -> String {
        self.name()
    }
}

#[async_trait]
impl<T: RandomSource + ?Sized> RandomSource for Arc<T> {
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        (**self).bytes(count).await
    }

    fn name(&self) -> String {
        (**self).name()
    }

    fn describe(&self) -> String {
        (**self).describe()
    }
}
