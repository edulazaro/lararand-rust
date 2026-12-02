use std::error::Error as StdError;
use std::fmt;
use std::sync::Arc;

/// A source could not produce randomness. The only failure a fallback retries on.
#[derive(Debug, Clone)]
pub struct RandomnessUnavailable {
    message: String,
    source: Option<Arc<dyn StdError + Send + Sync>>,
}

impl RandomnessUnavailable {
    /// A failure with a reason.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    /// A failure with a reason and the error underneath it.
    pub fn with_source(message: impl Into<String>, source: impl StdError + Send + Sync + 'static) -> Self {
        Self {
            message: message.into(),
            source: Some(Arc::new(source)),
        }
    }

    /// The reason, without the underlying error.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for RandomnessUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl StdError for RandomnessUnavailable {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        self.source.as_deref().map(|source| source as &(dyn StdError + 'static))
    }
}

/// What can go wrong when drawing.
///
/// `InvalidArgument` is `InvalidArgumentException` in the PHP package: a bad range, a negative
/// count, an empty chain. `Unavailable` is `RandomnessUnavailable`.
#[derive(Debug, Clone)]
pub enum Error {
    /// The call or the configuration is wrong. Retrying cannot help.
    InvalidArgument(String),
    /// The source could not deliver.
    Unavailable(RandomnessUnavailable),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArgument(message) => f.write_str(message),
            Self::Unavailable(unavailable) => unavailable.fmt(f),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::InvalidArgument(_) => None,
            Self::Unavailable(unavailable) => Some(unavailable),
        }
    }
}

impl From<RandomnessUnavailable> for Error {
    fn from(unavailable: RandomnessUnavailable) -> Self {
        Self::Unavailable(unavailable)
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidArgument(message.into())
}

/// The result of drawing.
pub type Result<T> = std::result::Result<T, Error>;
