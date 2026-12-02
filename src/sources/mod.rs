//! `sources` holds exactly what you can name in `chain`, and nothing else.

mod anu_public;
mod anu_quantum;
mod random_org;
mod system;

pub use anu_public::AnuPublicSource;
pub use anu_quantum::AnuQuantumSource;
pub use random_org::RandomOrgSource;
pub use system::SystemSource;

use serde_json::Value;

use crate::error::RandomnessUnavailable;

/// Turn the `uint8` array into bytes, checking it first.
///
/// A short or malformed answer fails instead of being padded into a plausible draw.
pub(crate) fn pack(label: &str, data: Option<&Value>, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
    let Some(values) = data.and_then(Value::as_array).filter(|values| values.len() == count) else {
        return Err(RandomnessUnavailable::new(format!(
            "The {label} did not return the {count} values asked for."
        )));
    };

    values
        .iter()
        .map(|value| {
            value
                .as_u64()
                .and_then(|value| u8::try_from(value).ok())
                .ok_or_else(|| {
                    RandomnessUnavailable::new(format!("The {label} returned something that is not a byte."))
                })
        })
        .collect()
}

/// At most `limit` characters of a body, trimmed, for an error message.
pub(crate) fn excerpt(body: &str, limit: usize) -> String {
    body.chars().take(limit).collect::<String>().trim().to_owned()
}

/// PHP's `blank()` for an optional key: missing, empty or only whitespace.
pub(crate) fn blank(key: &Option<String>) -> bool {
    key.as_deref().is_none_or(|key| key.trim().is_empty())
}
