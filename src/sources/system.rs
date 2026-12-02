use async_trait::async_trait;

use crate::error::RandomnessUnavailable;
use crate::source::RandomSource;

/// The machine's own CSPRNG, through the operating system (`getrandom(2)`, `getentropy`,
/// `BCryptGenRandom`), the same call PHP's `random_bytes()` makes.
///
/// The right answer unless the ORIGIN of the randomness is what you sell. Last in a chain: it
/// delivers or it fails.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemSource;

#[async_trait]
impl RandomSource for SystemSource {
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        let mut out = vec![0u8; count];

        if count > 0 {
            getrandom::fill(&mut out).map_err(|error| {
                RandomnessUnavailable::new(format!("The system has no usable source of entropy: {error}"))
            })?;
        }

        Ok(out)
    }
}
