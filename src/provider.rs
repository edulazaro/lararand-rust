use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::config::{LararandConfig, SourceConfig};
use crate::decorators::{Buffer, Cooldown, Fallback};
use crate::error::{Error, Result, invalid};
use crate::randomness::Randomness;
use crate::source::RandomSource;
use crate::sources::{AnuPublicSource, AnuQuantumSource, RandomOrgSource, SystemSource};

/// Wires the configured chain of random sources into the container.
///
/// The buffer wraps the whole chain, not each source: inside, the call that refills it is the one
/// that can fail, so a downed provider costs a timeout per draw. The [`Randomness`] is a singleton,
/// so one block serves many requests instead of one metered call each.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(LararandServiceProvider::new());
/// })
/// ```
#[derive(Clone, Default)]
pub struct LararandServiceProvider {
    source: Option<Arc<dyn RandomSource>>,
}

impl LararandServiceProvider {
    /// A provider that builds the chain from the configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Use this source instead of the configured chain, as `$app->instance(Randomness::class, ...)`
    /// does in the PHP package. Inject bytes you chose to assert exact numbers.
    #[must_use]
    pub fn using(mut self, source: impl RandomSource + 'static) -> Self {
        self.source = Some(Arc::new(source));

        self
    }
}

impl ServiceProvider for LararandServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let source = self.source.clone();

        app.singleton(move |_app| {
            let source = source.clone();

            async move {
                let source = match source {
                    Some(source) => source,
                    None => build(laravel::config().section::<LararandConfig>())?,
                };

                Ok(Randomness::from_arc(source))
            }
        });
    }
}

/// Assemble the chain: each source with the next one underneath, buffered on top.
///
/// Folded from the end, so `[a, b, c]` becomes `Fallback(a, Fallback(b, c))`.
///
/// # Errors
///
/// Fails with `InvalidArgument` when the chain is empty or names an unknown source.
pub fn build(config: &LararandConfig) -> Result<Arc<dyn RandomSource>> {
    if config.chain.is_empty() {
        return Err(invalid(
            "lararand.chain is empty. List at least one source, e.g. [\"system\"].",
        ));
    }

    let mut sources = config
        .chain
        .iter()
        .map(|name| source(config, name))
        .collect::<Result<Vec<_>>>()?;

    if sources.iter().all(|(_, local)| *local) {
        return Ok(sources.swap_remove(0).0);
    }

    let (mut chain, _) = sources.pop().expect("the chain is not empty");

    while let Some((preferred, _)) = sources.pop() {
        chain = Arc::new(Fallback::from_arcs(preferred, chain));
    }

    // Outside the whole chain, never inside a source: see the struct docs.
    Ok(Arc::new(Buffer::from_arc(chain, config.block)))
}

/// One named source from the config, rested by its own cooldown if it has one, and whether nothing
/// about it can fail or costs anything.
fn source(config: &LararandConfig, name: &str) -> Result<(Arc<dyn RandomSource>, bool)> {
    let Some(entry) = config.sources.get(name) else {
        return Err(invalid(format!(
            "No source named [{name}] is configured in config/lararand."
        )));
    };

    let built = make(entry, name)?;

    // Per source and not once around the chain: each provider rests on its own schedule.
    if entry.cooldown > 0 {
        return Ok((Arc::new(Cooldown::from_arc(built, name, entry.cooldown)), false));
    }

    let local = entry.driver.as_deref().unwrap_or(name) == "system";

    Ok((built, local))
}

/// Build one source from its config entry, falling back to the name as the driver.
fn make(entry: &SourceConfig, name: &str) -> Result<Arc<dyn RandomSource>> {
    let driver = entry.driver.as_deref().unwrap_or(name);

    Ok(match driver {
        "system" => Arc::new(SystemSource),
        "anu_public" => Arc::new(AnuPublicSource::new(entry.timeout)),
        "anu_quantum" => Arc::new(AnuQuantumSource::new(entry.key.clone(), entry.timeout)),
        "random_org" => Arc::new(RandomOrgSource::new(entry.key.clone(), entry.timeout)),
        other => return Err(Error::InvalidArgument(format!("Unknown randomness driver [{other}]."))),
    })
}
