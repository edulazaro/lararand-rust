use async_trait::async_trait;
use laravel::http::client;
use laravel::time::ToSpan;
use serde_json::Value;

use super::{blank, pack};
use crate::error::RandomnessUnavailable;
use crate::source::RandomSource;

/// Base URL of the ANU quantum numbers API.
const ENDPOINT: &str = "https://api.quantumnumbers.anu.edu.au";

/// The API caps a single response at 1024 values. Longer asks are split.
const MAX_PER_REQUEST: usize = 1024;

const LABEL: &str = "ANU quantum generator";

/// Quantum randomness from the Australian National University, via vacuum fluctuations.
///
/// Never degrades to a local generator: every failure is a [`RandomnessUnavailable`]. Wrap it in
/// [`Fallback`](crate::Fallback) if a weaker answer beats none, in [`Buffer`](crate::Buffer) to
/// avoid a round trip per draw.
///
/// See <https://quantumnumbers.anu.edu.au>.
#[derive(Debug, Clone)]
pub struct AnuQuantumSource {
    key: Option<String>,
    timeout: u64,
}

impl AnuQuantumSource {
    /// A source with an API key, or `None`, in which case every call fails without going out.
    pub fn new(key: Option<String>, timeout: u64) -> Self {
        Self { key, timeout }
    }

    /// One request, at most `MAX_PER_REQUEST` bytes.
    async fn fetch(&self, key: &str, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        let response = client::get(ENDPOINT)
            .timeout((self.timeout as i64).seconds())
            .header("x-api-key", key)
            .accept_json()
            .query([("length", count.to_string()), ("type", "uint8".to_owned())])
            .await
            .map_err(|error| {
                RandomnessUnavailable::with_source(format!("Could not reach the {LABEL}: {error}"), error)
            })?;

        let body = response
            .json::<Value>()
            .ok()
            .filter(|body| body.is_object() || body.is_array());

        // An exhausted quota answers 200 with success:false and null data, so the status alone
        // lets it through.
        let succeeded = body
            .as_ref()
            .is_some_and(|body| body.get("success") == Some(&Value::Bool(true)));

        if !response.successful() || !succeeded {
            let reason = match &body {
                Some(body) => body.get("message").and_then(Value::as_str).unwrap_or("no message"),
                None => "unreadable body",
            };

            return Err(RandomnessUnavailable::new(format!(
                "The {LABEL} refused the request (HTTP {}): {reason}",
                response.status().as_u16(),
            )));
        }

        pack(LABEL, body.as_ref().and_then(|body| body.get("data")), count)
    }
}

#[async_trait]
impl RandomSource for AnuQuantumSource {
    async fn bytes(&self, mut count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        if count == 0 {
            return Ok(Vec::new());
        }

        let key = match &self.key {
            Some(key) if !blank(&self.key) => key.as_str(),
            _ => {
                return Err(RandomnessUnavailable::new(
                    "No ANU API key configured: the quantum generator cannot run without one.",
                ));
            }
        };

        let mut out = Vec::with_capacity(count);

        while count > 0 {
            let chunk = count.min(MAX_PER_REQUEST);

            out.extend(self.fetch(key, chunk).await?);
            count -= chunk;
        }

        Ok(out)
    }
}
