//! `Buffer`, `Cooldown` and `Fallback` produce no randomness of their own: they are
//! [`RandomSource`](crate::RandomSource) by type and by no other measure, so they live apart from
//! [`sources`](crate::sources), which holds exactly what you can name in `chain`.

mod buffer;
mod cooldown;
mod fallback;

pub use buffer::Buffer;
pub use cooldown::Cooldown;
pub use fallback::Fallback;
