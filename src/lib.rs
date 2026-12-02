//! Randomness for Laravel Rust with a source you choose.
//!
//! Draw, shuffle and deal through one API, and decide separately where the entropy comes from: the
//! machine's CSPRNG, a quantum generator measuring vacuum fluctuations, atmospheric noise. Swapping
//! one for another is a config line, and nothing that deals a hand ever learns which it got.
//!
//! ```ignore
//! lararand::distinct(6, 49).await?;       // six lottery numbers, no repeats
//! lararand::shuffle(deck).await?;         // a real shuffle, every permutation equally likely
//! lararand::pick(prizes, 3).await?;       // three winners
//! lararand::int(1, 20).await?;            // a d20
//! lararand::string(12).await?;            // a code
//! ```
//!
//! It is the port of the PHP package [`edulazaro/lararand`](https://github.com/edulazaro/lararand)
//! to Laravel Rust 0.1 (beta), and its API follows the framework's changes until 1.0. The free
//! functions of this crate are the methods of its `Rand` facade, with the same names.

mod config;
pub mod decorators;
mod error;
mod provider;
mod randomness;
mod source;
pub mod sources;

pub use config::{LararandConfig, SourceConfig};
pub use decorators::{Buffer, Cooldown, Fallback};
pub use error::{Error, RandomnessUnavailable, Result};
pub use provider::{LararandServiceProvider, build};
pub use randomness::{DEFAULT_ALPHABET, Randomness};
pub use source::RandomSource;

use laravel::container::Inject;

/// The [`Randomness`] of the running application, the equivalent of injecting
/// `EduLazaro\Lararand\Randomness`.
///
/// # Errors
///
/// Fails when the [`LararandServiceProvider`] is not registered, and with `InvalidArgument` when
/// the configured chain is empty or names an unknown source.
pub async fn randomness() -> laravel::Result<Inject<Randomness>> {
    laravel::resolve::<Randomness>().await
}

/// The shape of the configured chain, such as `Buffer(Fallback(Cooldown(AnuPublicSource), SystemSource))`.
///
/// # Errors
///
/// Fails when [`randomness`] does.
pub async fn describe() -> laravel::Result<String> {
    Ok(randomness().await?.describe())
}

/// Raw bytes, straight from the source.
///
/// # Errors
///
/// Fails when [`randomness`] does, and with `Unavailable` when the source cannot deliver.
pub async fn bytes(count: usize) -> laravel::Result<Vec<u8>> {
    Ok(randomness().await?.bytes(count).await?)
}

/// A uniformly distributed integer in `[0, bound)`.
///
/// # Errors
///
/// Fails with `InvalidArgument` when `bound` is below 1, and with `Unavailable` when the source
/// cannot deliver.
pub async fn below(bound: i64) -> laravel::Result<i64> {
    Ok(randomness().await?.below(bound).await?)
}

/// A uniformly distributed integer in `[min, max]`, both included.
///
/// # Errors
///
/// Fails with `InvalidArgument` when `min` is above `max`, and with `Unavailable` when the source
/// cannot deliver.
pub async fn int(min: i64, max: i64) -> laravel::Result<i64> {
    Ok(randomness().await?.int(min, max).await?)
}

/// `count` integers in `[min, max]`, repeats allowed. A die, not a deal.
///
/// # Errors
///
/// Fails like [`int`].
pub async fn ints(count: usize, min: i64, max: i64) -> laravel::Result<Vec<i64>> {
    Ok(randomness().await?.ints(count, min, max).await?)
}

/// `count` DISTINCT integers in `[0, bound)`, in random order. A deal, not a die.
///
/// # Errors
///
/// Fails with `InvalidArgument` when `count` is larger than `bound`, and with `Unavailable` when the
/// source cannot deliver or stops varying.
pub async fn distinct(count: usize, bound: i64) -> laravel::Result<Vec<i64>> {
    Ok(randomness().await?.distinct(count, bound).await?)
}

/// The items, shuffled.
///
/// # Errors
///
/// Fails with `Unavailable` when the source cannot deliver.
pub async fn shuffle<T>(items: impl IntoIterator<Item = T>) -> laravel::Result<Vec<T>> {
    Ok(randomness().await?.shuffle(items).await?)
}

/// `count` items, no item twice, in random order.
///
/// # Errors
///
/// Fails with `InvalidArgument` when `count` exceeds the item count, and with `Unavailable` when the
/// source cannot deliver or stops varying.
pub async fn pick<T>(items: impl IntoIterator<Item = T>, count: usize) -> laravel::Result<Vec<T>> {
    Ok(randomness().await?.pick(items, count).await?)
}

/// One item.
///
/// # Errors
///
/// Fails with `InvalidArgument` when there are no items, and with `Unavailable` when the source
/// cannot deliver.
pub async fn one<T>(items: impl IntoIterator<Item = T>) -> laravel::Result<T> {
    Ok(randomness().await?.one(items).await?)
}

/// A float in `[0, 1)`. 53 bits, the whole mantissa of a double.
///
/// # Errors
///
/// Fails with `Unavailable` when the source cannot deliver.
pub async fn float() -> laravel::Result<f64> {
    Ok(randomness().await?.float().await?)
}

/// A string of `length` letters and digits, repeats allowed.
///
/// # Errors
///
/// Fails with `Unavailable` when the source cannot deliver.
pub async fn string(length: usize) -> laravel::Result<String> {
    Ok(randomness().await?.string(length).await?)
}

/// A string of `length` characters drawn from `alphabet`, repeats allowed.
///
/// # Errors
///
/// Fails with `InvalidArgument` when `alphabet` is empty, and with `Unavailable` when the source
/// cannot deliver.
pub async fn string_with(length: usize, alphabet: &str) -> laravel::Result<String> {
    Ok(randomness().await?.string_with(length, alphabet).await?)
}
