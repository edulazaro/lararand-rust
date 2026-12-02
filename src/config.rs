use std::collections::BTreeMap;

use laravel::config::{Env, Section};

/// One entry of `sources`: how a source named in `chain` is built.
///
/// A source without a `driver` uses its own name as the driver.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceConfig {
    /// `system`, `anu_public`, `anu_quantum` or `random_org`. Defaults to the entry's name.
    pub driver: Option<String>,
    /// The API key, for the drivers that need one.
    pub key: Option<String>,
    /// Seconds to wait on a single request.
    pub timeout: u64,
    /// Seconds a source that just failed is left alone. Zero means never.
    pub cooldown: u64,
}

impl SourceConfig {
    /// An entry for a driver, with the package's timeout and no cooldown.
    pub fn driver(driver: impl Into<String>) -> Self {
        Self {
            driver: Some(driver.into()),
            key: None,
            timeout: 4,
            cooldown: 0,
        }
    }

    /// The API key.
    #[must_use]
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());

        self
    }

    /// Seconds to wait on a single request.
    #[must_use]
    pub fn timeout(mut self, seconds: u64) -> Self {
        self.timeout = seconds;

        self
    }

    /// Seconds a source that just failed is left alone.
    #[must_use]
    pub fn cooldown(mut self, seconds: u64) -> Self {
        self.cooldown = seconds;

        self
    }
}

/// The package's configuration, the equivalent of `config/lararand.php`.
///
/// The keys and the defaults are the PHP package's, and the environment variables are the same:
/// `LARARAND_BLOCK`, `ANU_PUBLIC_TIMEOUT`, `ANU_PUBLIC_COOLDOWN`, `QUANTUM_ANU_API_KEY`,
/// `QUANTUM_ANU_TIMEOUT`, `QUANTUM_ANU_COOLDOWN`, `RANDOM_ORG_KEY`, `RANDOM_ORG_TIMEOUT` and
/// `RANDOM_ORG_COOLDOWN`. The chain is set in `src/app.rs` with `with_config`:
///
/// ```ignore
/// use lararand::LararandConfig;
///
/// Application::configure().with_config(|config, _| {
///     config.section_mut::<LararandConfig>().chain = vec!["anu_public".into(), "system".into()];
/// })
/// ```
#[derive(Debug, Clone, Section)]
pub struct LararandConfig {
    /// Where randomness comes from, in order of preference.
    ///
    /// Tried left to right: the first source that answers serves the bytes. The names come from
    /// `sources`.
    ///
    /// The LAST entry is the one with nothing underneath it. Put `system` there and a draw can
    /// never fail; leave it out and a draw fails loudly when the provider does, which is what you
    /// want where the origin is a guarantee rather than a preference: a public lottery, an audited
    /// shuffle. `system` never fails in practice, so anything listed after it is dead.
    ///
    /// Pin this to `["system"]` in your test suite.
    #[section(default = vec!["system".to_owned()])]
    pub chain: Vec<String>,

    /// How many bytes to fetch at a time.
    ///
    /// Remote sources are read through a buffer, because the arithmetic that turns bytes into
    /// numbers asks for a few bytes at a time and one HTTP request per few bytes is not a design.
    /// A kilobyte covers a few hundred typical draws.
    #[env("LARARAND_BLOCK", default = 1024)]
    pub block: usize,

    /// The sources a name in `chain` can refer to.
    #[section(default = default_sources())]
    #[env(with = sources_from_env)]
    pub sources: BTreeMap<String, SourceConfig>,
}

fn default_sources() -> BTreeMap<String, SourceConfig> {
    sources_from_env(&Env::default()).unwrap_or_default()
}

fn present(env: &Env, name: &str) -> Option<String> {
    env.get::<String>(name).filter(|value| !value.trim().is_empty())
}

fn sources_from_env(env: &Env) -> Option<BTreeMap<String, SourceConfig>> {
    let seconds = |name: &str, default: u64| env.get::<u64>(name).unwrap_or(default);

    Some(BTreeMap::from([
        ("system".to_owned(), SourceConfig::driver("system")),
        // 120 seconds of cooldown because the limit is measured per minute: one refusal means
        // waiting out that minute, and two minutes clears it with margin. Nothing is spent finding
        // out, so there is no reason to wait longer.
        (
            "anu_public".to_owned(),
            SourceConfig {
                driver: Some("anu_public".to_owned()),
                key: None,
                timeout: seconds("ANU_PUBLIC_TIMEOUT", 4),
                cooldown: seconds("ANU_PUBLIC_COOLDOWN", 120),
            },
        ),
        // 10 days. The free tier is 100 requests a MONTH, so every probe that only rediscovers an
        // exhausted quota costs 1% of it. Ten days is three probes a month. Lower it hard on a paid
        // plan.
        (
            "anu_quantum".to_owned(),
            SourceConfig {
                driver: Some("anu_quantum".to_owned()),
                key: present(env, "QUANTUM_ANU_API_KEY"),
                timeout: seconds("QUANTUM_ANU_TIMEOUT", 4),
                cooldown: seconds("QUANTUM_ANU_COOLDOWN", 864_000),
            },
        ),
        // An hour. The free tier is 1,000 requests a DAY and resets daily, so hourly probing spends
        // 24 of 1,000 in the worst case.
        (
            "random_org".to_owned(),
            SourceConfig {
                driver: Some("random_org".to_owned()),
                key: present(env, "RANDOM_ORG_KEY"),
                timeout: seconds("RANDOM_ORG_TIMEOUT", 4),
                cooldown: seconds("RANDOM_ORG_COOLDOWN", 3600),
            },
        ),
    ]))
}
