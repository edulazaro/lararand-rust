use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::blank;
use crate::error::RandomnessUnavailable;
use crate::source::RandomSource;

/// The JSON-RPC endpoint, version 4 of the API.
const ENDPOINT: &str = "https://api.random.org/json-rpc/4/invoke";

/// `generateBlobs` caps a single blob at 128 KiB.
const MAX_PER_REQUEST: usize = 131_072;

/// Atmospheric noise, from random.org.
///
/// A third party on a metered quota, so it belongs behind a fallback. Every way it can fail leaves
/// here as [`RandomnessUnavailable`], so the chain below can take over.
///
/// See <https://random.org>.
#[derive(Debug, Clone)]
pub struct RandomOrgSource {
    key: Option<String>,
    timeout: u64,
}

impl RandomOrgSource {
    /// A source with an API key, or `None`, in which case every call fails without going out.
    pub fn new(key: Option<String>, timeout: u64) -> Self {
        Self { key, timeout }
    }

    /// One request, at most `MAX_PER_REQUEST` bytes.
    ///
    /// JSON-RPC answers 200 with the error inside the body, so the status code alone lets a bad key
    /// through. The blob length is checked too: a short answer still looks right.
    async fn fetch(&self, key: &str, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        let response = client::post(ENDPOINT)
            .timeout((self.timeout as i64).seconds())
            .accept_json()
            .json(json!({
                "jsonrpc": "2.0",
                "method": "generateBlobs",
                "params": {
                    "apiKey": key,
                    "n": 1,
                    // generateBlobs counts BITS, not bytes.
                    "size": count * 8,
                    "format": "base64",
                },
                "id": 1,
            }))
            .await
            .map_err(|error| {
                RandomnessUnavailable::with_source(format!("Could not reach random.org: {error}"), error)
            })?;

        let body = response
            .json::<Value>()
            .ok()
            .filter(|body| body.is_object() || body.is_array());

        if let Some(error) = body
            .as_ref()
            .and_then(|body| body.get("error"))
            .filter(|error| !error.is_null())
        {
            return Err(RandomnessUnavailable::new(format!(
                "random.org returned an error: {}",
                error.get("message").and_then(Value::as_str).unwrap_or("no message"),
            )));
        }

        let Some(body) = body.filter(|_| response.successful()) else {
            return Err(RandomnessUnavailable::new(format!(
                "random.org answered with HTTP {}.",
                response.status().as_u16()
            )));
        };

        let raw = body
            .pointer("/result/random/data/0")
            .and_then(Value::as_str)
            .and_then(|blob| STANDARD.decode(blob).ok())
            .filter(|raw| raw.len() == count);

        raw.ok_or_else(|| RandomnessUnavailable::new(format!("random.org did not return the {count} bytes asked for.")))
    }
}

#[async_trait]
impl RandomSource for RandomOrgSource {
    async fn bytes(&self, mut count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        if count == 0 {
            return Ok(Vec::new());
        }

        let key = match &self.key {
            Some(key) if !blank(&self.key) => key.as_str(),
            _ => return Err(RandomnessUnavailable::new("No random.org API key configured.")),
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
