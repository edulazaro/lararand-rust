use std::collections::HashSet;
use std::sync::Arc;

use crate::error::{Result, invalid};
use crate::source::RandomSource;

/// Widest sample in bytes. Beyond this the rejection span overflows a signed integer.
const MAX_WIDTH: u32 = 7;

/// The alphabet [`Randomness::string`] draws from.
pub const DEFAULT_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Everything derived from bytes: integers in a range, shuffles, deals without repeats.
///
/// The same arithmetic whoever produced the bytes, so it lives here once, not per source.
#[derive(Clone)]
pub struct Randomness {
    source: Arc<dyn RandomSource>,
}

impl Randomness {
    /// Derive everything from one source of bytes.
    pub fn new(source: impl RandomSource + 'static) -> Self {
        Self::from_arc(Arc::new(source))
    }

    /// The same, for a source that is already shared.
    pub fn from_arc(source: Arc<dyn RandomSource>) -> Self {
        Self { source }
    }

    /// The shape of the configured chain, such as `Buffer(Fallback(AnuPublicSource, SystemSource))`.
    pub fn describe(&self) -> String {
        self.source.describe()
    }

    /// Raw bytes, straight from the source.
    ///
    /// # Errors
    ///
    /// Fails with `Unavailable` when the source cannot deliver.
    pub async fn bytes(&self, count: usize) -> Result<Vec<u8>> {
        if count == 0 {
            return Ok(Vec::new());
        }

        Ok(self.source.bytes(count).await?)
    }

    /// A uniformly distributed integer in `[0, bound)`.
    ///
    /// Modulo alone would favour the low end: 256 is not a multiple of 78, so a byte taken `% 78`
    /// returns the first 22 values more often. Those draws are discarded instead.
    ///
    /// # Errors
    ///
    /// Fails with `InvalidArgument` when `bound` is below 1 or too wide, and with `Unavailable` when
    /// the source cannot deliver.
    pub async fn below(&self, bound: i64) -> Result<i64> {
        if bound < 1 {
            return Err(invalid(format!("An upper bound must be at least 1, got {bound}.")));
        }

        if bound == 1 {
            return Ok(0);
        }

        let width = width_for(bound - 1)?;
        let span = 1i64 << (width * 8);
        let limit = span - (span % bound);

        loop {
            let value = unsigned(&self.bytes(width as usize).await?);

            if value < limit {
                return Ok(value % bound);
            }
        }
    }

    /// A uniformly distributed integer in `[min, max]`, both included.
    ///
    /// # Errors
    ///
    /// Fails with `InvalidArgument` when `min` is above `max` or the range is too wide, and with
    /// `Unavailable` when the source cannot deliver.
    pub async fn int(&self, min: i64, max: i64) -> Result<i64> {
        if min > max {
            return Err(invalid(format!("An empty range: {min} is above {max}.")));
        }

        let size = max
            .checked_sub(min)
            .and_then(|span| span.checked_add(1))
            .ok_or_else(|| invalid("The range is too wide for this generator."))?;

        Ok(min + self.below(size).await?)
    }

    /// `count` integers in `[min, max]`, repeats allowed. A die, not a deal.
    ///
    /// # Errors
    ///
    /// Fails with `InvalidArgument` when the range is empty, and with `Unavailable` when the source
    /// cannot deliver.
    pub async fn ints(&self, count: usize, min: i64, max: i64) -> Result<Vec<i64>> {
        let mut values = Vec::with_capacity(count);

        for _ in 0..count {
            values.push(self.int(min, max).await?);
        }

        Ok(values)
    }

    /// `count` DISTINCT integers in `[0, bound)`, in random order. A deal, not a die.
    ///
    /// # Errors
    ///
    /// Fails with `InvalidArgument` when `count` is larger than `bound`, and with `Unavailable` when
    /// the source cannot deliver or stops varying.
    pub async fn distinct(&self, count: usize, bound: i64) -> Result<Vec<i64>> {
        if i64::try_from(count).map_or(true, |count| count > bound) {
            return Err(invalid(format!(
                "Cannot draw {count} distinct values from a range of {bound}."
            )));
        }

        if count == 0 {
            return Ok(Vec::new());
        }

        if count as i64 > bound / 2 {
            self.draw_by_shuffling(count, bound).await
        } else {
            self.draw_by_rejecting(count, bound).await
        }
    }

    /// The items, shuffled.
    ///
    /// Fisher-Yates walks DOWN, swapping with a position at or below. Walking up and swapping with
    /// any position at all does not come out uniform.
    ///
    /// # Errors
    ///
    /// Fails with `Unavailable` when the source cannot deliver.
    pub async fn shuffle<T>(&self, items: impl IntoIterator<Item = T>) -> Result<Vec<T>> {
        let mut values: Vec<T> = items.into_iter().collect();

        for i in (1..values.len()).rev() {
            let j = self.below(i as i64 + 1).await? as usize;

            values.swap(i, j);
        }

        Ok(values)
    }

    /// `count` items, no item twice, in random order.
    ///
    /// # Errors
    ///
    /// Fails with `InvalidArgument` when `count` exceeds the item count, and with `Unavailable` when
    /// the source cannot deliver or stops varying.
    pub async fn pick<T>(&self, items: impl IntoIterator<Item = T>, count: usize) -> Result<Vec<T>> {
        let mut values: Vec<Option<T>> = items.into_iter().map(Some).collect();
        let indexes = self.distinct(count, values.len() as i64).await?;

        Ok(indexes
            .into_iter()
            .filter_map(|index| values[index as usize].take())
            .collect())
    }

    /// One item.
    ///
    /// # Errors
    ///
    /// Fails with `InvalidArgument` when there are no items, and with `Unavailable` when the source
    /// cannot deliver.
    pub async fn one<T>(&self, items: impl IntoIterator<Item = T>) -> Result<T> {
        let mut values: Vec<T> = items.into_iter().collect();

        if values.is_empty() {
            return Err(invalid("Cannot pick from an empty array."));
        }

        let index = self.below(values.len() as i64).await? as usize;

        Ok(values.swap_remove(index))
    }

    /// A float in `[0, 1)`. 53 bits, the whole mantissa of a double.
    ///
    /// # Errors
    ///
    /// Fails with `Unavailable` when the source cannot deliver.
    pub async fn float(&self) -> Result<f64> {
        let value = unsigned(&self.bytes(7).await?) >> 3;

        Ok(value as f64 / (1u64 << 53) as f64)
    }

    /// A string of `length` characters drawn from [`DEFAULT_ALPHABET`], repeats allowed.
    ///
    /// # Errors
    ///
    /// Fails with `Unavailable` when the source cannot deliver.
    pub async fn string(&self, length: usize) -> Result<String> {
        self.string_with(length, DEFAULT_ALPHABET).await
    }

    /// A string of `length` characters drawn from `alphabet`, repeats allowed.
    ///
    /// # Errors
    ///
    /// Fails with `InvalidArgument` when `alphabet` is empty, and with `Unavailable` when the source
    /// cannot deliver.
    pub async fn string_with(&self, length: usize, alphabet: &str) -> Result<String> {
        let characters: Vec<char> = alphabet.chars().collect();

        if characters.is_empty() {
            return Err(invalid("Cannot build a string from an empty alphabet."));
        }

        let mut out = String::with_capacity(length);

        for _ in 0..length {
            out.push(characters[self.below(characters.len() as i64).await? as usize]);
        }

        Ok(out)
    }

    /// Draw and discard repeats. For when the range is much larger than the ask.
    ///
    /// Attempts are capped: a source stuck on one value would otherwise spin here forever.
    async fn draw_by_rejecting(&self, count: usize, bound: i64) -> Result<Vec<i64>> {
        let mut seen = HashSet::with_capacity(count);
        let mut drawn = Vec::with_capacity(count);

        let limit = count * 20 + 100;
        let mut attempts = 0;

        while drawn.len() < count {
            attempts += 1;

            if attempts > limit {
                return Err(crate::RandomnessUnavailable::new(format!(
                    "Gave up drawing {count} distinct values below {bound} after {limit} attempts: the source is not varying."
                ))
                .into());
            }

            let value = self.below(bound).await?;

            if seen.insert(value) {
                drawn.push(value);
            }
        }

        Ok(drawn)
    }

    /// Shuffle the range and take the front. For when the ask is a big share of it.
    async fn draw_by_shuffling(&self, count: usize, bound: i64) -> Result<Vec<i64>> {
        let mut pool: Vec<i64> = (0..bound).collect();

        // Only the first `count` positions need settling; the rest of the shuffle is discarded.
        for i in 0..count {
            let j = i + self.below(bound - i as i64).await? as usize;

            pool.swap(i, j);
        }

        pool.truncate(count);

        Ok(pool)
    }
}

/// How many bytes it takes to hold `value`.
fn width_for(value: i64) -> Result<u32> {
    let mut width = 1;

    while value >= (1i64 << (width * 8)) - 1 && width < MAX_WIDTH {
        width += 1;
    }

    if value >= (1i64 << (MAX_WIDTH * 8)) - 1 {
        return Err(invalid("The range is too wide for this generator."));
    }

    Ok(width)
}

/// Read bytes as a big-endian unsigned integer.
fn unsigned(bytes: &[u8]) -> i64 {
    bytes.iter().fold(0i64, |value, byte| (value << 8) | i64::from(*byte))
}
