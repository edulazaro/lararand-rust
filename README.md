![Lararand for Laravel Rust](art/banner.png)

# Lararand for Laravel Rust

<p align="center">
    <a href="https://github.com/edulazaro/lararand-rust/actions/workflows/tests.yml"><img src="https://github.com/edulazaro/lararand-rust/actions/workflows/tests.yml/badge.svg" alt="Tests"></a>
    <a href="https://crates.io/crates/lararand"><img src="https://img.shields.io/crates/v/lararand" alt="Crates.io"></a>
    <a href="https://crates.io/crates/lararand"><img src="https://img.shields.io/crates/d/lararand" alt="Downloads"></a>
    <a href="https://docs.rs/lararand"><img src="https://img.shields.io/docsrs/lararand" alt="Docs.rs"></a>
    <a href="https://github.com/edulazaro/lararand-rust/blob/main/LICENSE.md"><img src="https://img.shields.io/crates/l/lararand" alt="License"></a>
</p>

Randomness for Laravel Rust with a source you choose. Draw, shuffle and deal through one API,
and decide separately where the entropy comes from: the machine's CSPRNG, a quantum
generator measuring vacuum fluctuations, atmospheric noise. Swapping one for another is a
config line, and nothing that deals a hand ever learns which it got.

```rust
lararand::distinct(6, 49).await?;       // six lottery numbers, no repeats
lararand::shuffle(deck).await?;         // a real shuffle, every permutation equally likely
lararand::pick(prizes, 3).await?;       // three winners
lararand::int(1, 20).await?;            // a d20
lararand::string(12).await?;            // a code
```

It is the port of [Lararand](https://github.com/edulazaro/lararand), the PHP package, to
[Laravel Rust](https://laravel.com/rust). **It targets Laravel Rust 0.1, which is in beta, and its
API follows the framework's changes until 1.0.** The behaviour, the names and this document follow
the PHP package: the free functions of the crate are the methods of its `Rand` facade, with the same
names. The [differences](#differences-from-the-php-package) are collected at the end.

## Why not just the system generator

Most of the time you should. The system CSPRNG is what every session id on the box already rests on,
it costs nothing and it cannot be down. This crate exists for the case where the *origin* of the
randomness is part of what you are selling: a draw someone could contest, a shuffle a regulator asks
about, a product whose whole claim is that nobody arranged the outcome. "Our lottery runs on quantum
vacuum noise" is a sentence you can put in front of a customer. "We called `getrandom`" is not, even
though it is a fine answer.

And once you have written that sentence you need the rest of this: a remote generator will be down,
rate limited or slow, and a draw that fails in front of a customer is worse than one drawn locally.

## Installation

```bash
cargo add lararand
```

Register the service provider in `src/app.rs`:

```rust
use lararand::LararandServiceProvider;

pub fn configure() -> ApplicationBuilder {
    Application::configure().with_providers(|providers| {
        providers.add(LararandServiceProvider::new());
    })
}
```

Out of the box it uses the system CSPRNG and nothing else happens. To go further, list the sources
you want:

```rust
use lararand::LararandConfig;

Application::configure().with_config(|config, _| {
    config.section_mut::<LararandConfig>().chain = vec!["anu_public".into(), "system".into()];
})
```

`anu_public` is the Australian National University's free endpoint and needs no account at all, so
that one line is the whole setup.

Pin `["system"]` in your test suite. An external generator there spends quota on nothing and makes
the suite fail on somebody else's bad day rather than on your bugs.

## Sources

| Key            | Where it comes from                                    | Needs      |
| -------------- | ------------------------------------------------------ | ---------- |
| `system`       | The machine's CSPRNG, through the operating system     | nothing    |
| `anu_public`   | The same ANU vacuum noise, free endpoint, 1 req/min    | nothing    |
| `anu_quantum`  | Vacuum fluctuations, measured at the [ANU][anu]        | an API key |
| `random_org`   | Atmospheric noise, from [random.org][ro]               | an API key |

[anu]: https://quantumnumbers.anu.edu.au/api-key
[ro]: https://api.random.org/dashboard

A quantum generator is unpredictable because there is nothing to invert: the field jitters whether or
not anyone is measuring it. A CSPRNG is unpredictable because inverting it is expensive. That
distinction rarely changes a threat model, and it changes what you can say.

The remote sources go out through Laravel Rust's HTTP client, so `client::fake()` answers them in your
tests.

Adding a provider is a type implementing `RandomSource` and an entry in the config. One method,
`bytes(count) -> Result<Vec<u8>, RandomnessUnavailable>`. To use your own source, hand it to the
provider with `LararandServiceProvider::new().using(source)`, which replaces the configured chain.

`sources` holds exactly what you can name in `chain`, and nothing else. `Buffer`, `Cooldown` and
`Fallback` live in `decorators` because they produce no randomness of their own: they are
`RandomSource` by type and by no other measure, and filing them beside the real ones would make a
directory of four files look like four things to choose between.

## One contract, and it is bytes

Everything else is derived by the crate: integers in a range, draws without replacement, shuffles.
Not to keep drivers small, but because the derivation is where the bug lives.

`byte % 78` looks like it gives a card from a deck of 78, and it does, but not evenly. 256 is not a
multiple of 78, so the first 22 cards come up four times per 256 bytes and the rest three: a 33% edge
on a third of the deck, forever. Nothing fails. Any test that checks the range passes. It only shows up
if you count.

So integers go through rejection sampling, once, in one place, instead of in every driver that would
have had to rediscover it. [The test for that](tests/randomness.rs) feeds every byte value 0-255
through and asserts each of the 78 outcomes appears exactly three times, and does the same at the
points where the sample widens, 255, 256 and 257 outcomes.

Shuffles are Fisher-Yates walking down and swapping with a position at or below, not the tempting
version that swaps with any position at all: that one spreads n^n paths over n! outcomes, and the two
do not divide.

## The chain

`chain` is a list, tried left to right: the first source that answers serves the bytes.

```rust
config.section_mut::<LararandConfig>().chain = ["anu_public", "anu_quantum", "random_org", "system"]
    .map(str::to_owned)
    .to_vec();
```

The provider folds it, wraps each source whose `cooldown` is above zero in its own `Cooldown`, and puts one
buffer over the whole thing. With the shipped config that is every source but `system`:

```
Buffer( Fallback( Cooldown(AnuPublicSource),
        Fallback( Cooldown(AnuQuantumSource),
        Fallback( Cooldown(RandomOrgSource), SystemSource ))))
```

`lararand::describe().await?` prints exactly that for the chain your application runs. A source whose
cooldown is zero is printed without `Cooldown(...)`, so `["anu_public", "system"]` is
`Buffer(Fallback(Cooldown(AnuPublicSource), SystemSource))` and the same chain with `anu_public` at a
cooldown of 0 is `Buffer(Fallback(AnuPublicSource, SystemSource))`.

A list rather than one source plus a `fallback` flag, because a flag is a boolean that secretly names a
source: it says "yes" and the code decides the backup is the CSPRNG. Here the backup is written down,
and there can be more than one.

The **last entry** is the one with nothing underneath it. Put `system` there and a draw can never fail;
leave it out and a draw fails loudly when the provider does. Do that where the origin is a guarantee
you have made rather than a preference, a public lottery, an audited shuffle, because there an error is
more honest than a quiet substitution.

**Buffered** because the arithmetic asks for a byte at a time, and dealing seven cards unbuffered is
eight HTTP requests. A kilobyte block makes it one, and the next few hundred draws free. These
providers meter calls, not bytes.

The buffer goes **outside** the chain, and the order is not a detail. Inside, the thing that fills the
buffer is the thing that can fail, so a provider that is down means the buffer never fills and every
scrap of entropy goes back out to the network: seven cards become eight chained timeouts. Outside, the
block is asked for once, the chain settles it whoever is down, and a failed provider is not retried
until the block runs out, a circuit breaker for free.

**Watch the log.** Every fall is a `warn` event on `tracing`. This matters more than it looks: a
fallback nobody watches means believing you run on a quantum generator while the free tier ran out in
March. Silence looks exactly like success here.

## Cooldown

A source that has just refused is skipped for a while rather than asked again on every buffer refill.
Because a rate limit is not an outage: the ANU public endpoint allows one request a minute and answers
the second one instantly, so without this every refill spends a round trip rediscovering that, and on a
metered provider it spends quota rediscovering that the quota is gone.

Set it to roughly the window the provider measures, divided by how many probes you are willing to spend
on finding out it has recovered:

| Source         | Its limit          | Cooldown | Why                                         |
| -------------- | ------------------ | -------- | ------------------------------------------- |
| `anu_public`   | 1 request / minute | 2 min    | The window is a minute, and probing is free |
| `anu_quantum`  | 100 / month (free) | 10 days  | A probe is 1% of the month; 10 days is 3    |
| `random_org`   | 1,000 / day        | 1 hour   | 24 of 1,000 a day, to recover the same day  |

The cooldown is a number of seconds on each entry of `sources`, and zero means none: a source with a
cooldown of 0 is not wrapped at all. The shipped entries carry the values in the table (`system` has none,
because it cannot fail). An entry you write yourself starts with no cooldown, so replacing a shipped one
with `SourceConfig::driver("anu_public")` drops its default; give it back with `.cooldown(120)`, or edit
the entry in place. This is what PHP does when you replace the array of a source without a `cooldown` key.

The state lives in your application's default cache store and is SHARED, so one worker learning that
the quota is gone spares every other worker from finding out too.

It fails **open**: a cache that is down must not make randomness unavailable, or a site stops dealing
cards because the cache is restarting.

## Configuration

The keys, the defaults and the environment variables are the PHP package's, in snake case. The chain
and the sources are set in `src/app.rs` with `with_config`; the secrets and the numbers an operator
changes are read from the environment:

| Field                          | Variable                                | Default            |
| ------------------------------ | --------------------------------------- | ------------------ |
| `chain`                        |                                         | `["system"]`       |
| `block`                        | `LARARAND_BLOCK`                        | `1024`             |
| `sources["anu_public"]`        | `ANU_PUBLIC_TIMEOUT`, `ANU_PUBLIC_COOLDOWN` | `4`, `120`     |
| `sources["anu_quantum"]`       | `QUANTUM_ANU_API_KEY`, `QUANTUM_ANU_TIMEOUT`, `QUANTUM_ANU_COOLDOWN` | none, `4`, `864000` |
| `sources["random_org"]`        | `RANDOM_ORG_KEY`, `RANDOM_ORG_TIMEOUT`, `RANDOM_ORG_COOLDOWN` | none, `4`, `3600` |

Timeouts are deliberately short. Somebody is waiting on the other side of this, and a slow generator
should hand over to the fallback rather than hold up the response.

## API

```rust
lararand::bytes(32).await?;                         // raw bytes
lararand::below(78).await?;                         // 0 to 77
lararand::int(1, 6).await?;                         // 1 to 6, both included
lararand::ints(5, 1, 6).await?;                     // five dice, repeats allowed
lararand::distinct(6, 49).await?;                   // six of 49, no repeats, random order
lararand::shuffle(items).await?;                    // a permutation
lararand::pick(items, 3).await?;                    // three items, no item twice
lararand::one(items).await?;                        // one item
lararand::float().await?;                           // 0.0 to 1.0, exclusive at the top
lararand::string(12).await?;                        // letters and digits
lararand::string_with(12, "ABCDEF0123456789").await?;
```

Take a `Randomness` instead of using the functions wherever you would rather say what you depend on:
`lararand::randomness().await?` hands you the one the application runs, and `Inject<Randomness>` works
in a handler's arguments. Its methods are the same ones.

`distinct()` switches strategy on the ratio it is given. Asking for a sliver of a wide range draws and
discards repeats; asking for most of the range shuffles the range instead, because the last few values
of 78 out of 78 need some 78 draws each and rejection sampling would spend 390 draws where a shuffle
spends 78.

## Testing

Point the chain at `system` and it never leaves the machine. To assert exact numbers, hand the provider
a source that gives bytes you chose:

```rust
struct Scripted;

#[async_trait]
impl RandomSource for Scripted {
    async fn bytes(&self, count: usize) -> Result<Vec<u8>, RandomnessUnavailable> {
        Ok(vec![0; count])
    }
}

Application::configure().with_providers(|providers| {
    providers.add(LararandServiceProvider::new().using(Scripted));
})
```

To test the remote sources, fake the HTTP client, and prevent stray requests so that a forgotten fake
fails instead of reaching the real API, which Laravel Rust's fake allows by default. Each source has its
own host, so match the one in your chain: `qrng.anu.edu.au*` for `anu_public`,
`api.quantumnumbers.anu.edu.au*` for `anu_quantum` and `api.random.org*` for `random_org`:

```rust
let http = client::fake()
    .with("api.quantumnumbers.anu.edu.au*", json!({ "success": true, "data": [0, 127, 255, 42] }))
    .prevent_stray_requests();
```

Randomness is the one thing you cannot test by looking at the output. Take the randomness away and
assert the arithmetic.

## Not in scope

Signed draws. random.org can sign a result so a third party can verify it was not altered, which is the
right tool for a public lottery, and doing it properly means storing signatures and offering
verification rather than just calling a different endpoint. If you need that today, call their API
directly.

## Differences from the PHP package

- **Everything that draws is `async`**, because a source may be an HTTP call and the cooldown is the
  cache. Each function returns `laravel::Result`, and a failure is a `lararand::Error` inside it:
  `InvalidArgument` for what is `InvalidArgumentException` in PHP and `Unavailable` for
  `RandomnessUnavailable`. `RandomSource::bytes` returns `Result<Vec<u8>, RandomnessUnavailable>`, so a
  source can fail in no other way and `Fallback` has nothing else to let through.
- **No default arguments.** `Rand::string(12, $alphabet)` is `string(12)` for the default alphabet and
  `string_with(12, alphabet)` for yours. `Rand::pick($items)` has no default count: use `one()` or pass
  the count.
- **Typed numbers.** Values and bounds are `i64`, counts and lengths are `usize`, so a negative count or
  length cannot be written. `int()` fails with `InvalidArgument` when `max - min + 1` does not fit in
  an `i64`, where PHP would silently turn it into a float.
- **Items are moved, not copied.** `shuffle`, `pick` and `one` take anything iterable and hand back the
  items themselves, with no `Clone` bound. PHP's array keys do not exist, so there is nothing to drop.
- **`string` draws characters, not bytes.** An alphabet such as `"áé€"` yields whole characters; PHP
  would index its bytes.
- **The facade is the crate root.** `Rand::int(1, 6)` is `lararand::int(1, 6)`, and `Randomness` is
  there for injection, as in PHP.
- **The system source asks the operating system through `getrandom`**, the same call behind PHP's
  `random_bytes()`.
- **The chain is built when the `Randomness` is first resolved**, as in PHP, and the cooldown resolves the
  default cache store on every call, so that a store that is missing or down fails open.
- **Config entries are typed.** A source is a `SourceConfig` with a `driver`, a `key`, a `timeout` and
  a `cooldown` (zero, the default of `SourceConfig::driver`, means none); a source without a `driver`
  uses its name as the driver. The sources the package ships
  are in `LararandConfig::default()`. A custom driver class cannot be named from config, as in PHP
  (`make` only knows the four), so use `.using(source)`.
- **Two things PHP does not have.** `describe()` prints the shape of the chain, and
  `LararandServiceProvider::using()` replaces it, the equivalent of
  `$this->app->instance(Randomness::class, ...)`.
- **No commands, and none were added**: the PHP package has none.
- **The log is `tracing`**, not a Laravel log channel, so the `$channel` argument of `Fallback` is gone.

## Sponsors

Lararand for Laravel Rust is supported by the following sponsors. Thank you for keeping it growing:

<p>
  <a href="https://kenodo.com"><img src="art/logo-kenodo.png" width="24" alt="Kenodo"></a>&nbsp;<a href="https://kenodo.com">Kenodo</a>&nbsp;&nbsp;&nbsp;&nbsp;
  <a href="https://andorradev.com"><img src="art/logo-andorradev.png" width="24" alt="AndorraDev"></a>&nbsp;<a href="https://andorradev.com">AndorraDev</a>
</p>

## Author

Created by [Edu Lazaro](https://edulazaro.com)

## License

Lararand for Laravel Rust is open-sourced software licensed under the [MIT license](LICENSE.md).
