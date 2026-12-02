use async_trait::async_trait;
use laravel::http::client;
use laravel::time::ToSpan;
use serde_json::Value;

use super::{excerpt, pack};
use crate::error::RandomnessUnavailable;
use crate::source::RandomSource;

/// The open endpoint. No credentials of any kind.
const ENDPOINT: &str = "https://qrng.anu.edu.au/API/jsonI.php";

/// The API caps a single response at 1024 values. Longer asks are split.
const MAX_PER_REQUEST: usize = 1024;

const LABEL: &str = "ANU public generator";

/// The Australian National University's free quantum generator, no key required.
///
/// One request per minute: wants [`Buffer`](crate::Buffer) in front of it,
/// [`Cooldown`](crate::Cooldown) and [`Fallback`](crate::Fallback) around it.
///
/// See <https://qrng.anu.edu.au/>.
#[derive(Debug, Clone)]
pub struct AnuPublicSource {
    timeout: u64,
}

impl AnuPublicSource {
    /// A source that waits `timeout` seconds on a single request.
    pub fn new(timeout: u64) -> Self {
        Self { timeout }
    }

    /// One request, at most `MAX_PER_REQUEST` bytes.
    ///
    /// The rate limit is an HTTP 500 with a plain-text body, not JSON: the status is checked before
    /// the body is parsed.
    async fn fetch(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        let response = client::get(ENDPOINT)
            .timeout((self.timeout as i64).seconds())
            .query([("length", count.to_string()), ("type", "uint8".to_owned())])
            .await
            .map_err(|error| {
                RandomnessUnavailable::with_source(format!("Could not reach the {LABEL}: {error}"), error)
            })?;

        if !response.successful() {
            return Err(RandomnessUnavailable::new(format!(
                "The {LABEL} refused the request (HTTP {}): {}",
                response.status().as_u16(),
                excerpt(&response.text(), 200),
            )));
        }

        let body = response.json::<Value>().ok();

        let Some(body) = body.filter(|body| body.is_object() || body.is_array()) else {
            return Err(not_a_success(&response.text()));
        };

        if body.get("success") != Some(&Value::Bool(true)) {
            return Err(not_a_success(&response.text()));
        }

        pack(LABEL, body.get("data"), count)
    }
}

fn not_a_success(body: &str) -> RandomnessUnavailable {
    RandomnessUnavailable::new(format!(
        "The {LABEL} answered with something that is not a success: {}",
        excerpt(body, 200)
    ))
}

impl Default for AnuPublicSource {
    fn default() -> Self {
        Self::new(4)
    }
}

#[async_trait]
impl RandomSource for AnuPublicSource {
    async fn bytes(&self, mut count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        let mut out = Vec::with_capacity(count);

        while count > 0 {
            let chunk = count.min(MAX_PER_REQUEST);

            out.extend(self.fetch(chunk).await?);
            count -= chunk;
        }

        Ok(out)
    }
}
