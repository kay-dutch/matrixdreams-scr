//! Matrix Dreams's platform-independent half: the code rain as pure
//! functions of a cell's world position and the time, the per-film
//! presets, colour palettes, the shared world of screens, and the
//! persisted settings.
//!
//! Nothing here has state that advances frame by frame, by design. Every
//! screen samples one infinite grid of cells laid over the whole desktop,
//! with one clock. That is what lets effects run across monitors: a column
//! that continues on the screen below, or a wave that crosses all screens,
//! is the same function evaluated by each screen's renderer. The GPU
//! shaders mirror [`rain`] exactly (integer hashes, same formulas), and
//! the tests here pin down the behaviour the films show.

pub mod color;
pub mod effects;
pub mod figure;
pub mod film;
pub mod flight;
pub mod machine;
pub mod pace;
pub mod rain;
pub mod settings;
pub mod showcase;
pub mod title;
pub mod trace;
pub mod world;

pub use film::{Film, GlyphSet, Look, Preset};

/// How long the picture takes to come up from black at the start, or after
/// a change of film or look: a short fade from black.
pub const FADE_IN: std::time::Duration = std::time::Duration::from_millis(1500);

/// Brightness `since` after a start or a change: up from black over
/// [`FADE_IN`], eased at both ends.
pub fn fade_in(since: std::time::Duration) -> f32 {
    let x = (since.as_secs_f32() / FADE_IN.as_secs_f32()).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A pause longer than this (nothing drawn: the displays off, every window
/// hidden, the saver's display link stopped) ends in a fresh start: a new
/// rain on a new clock, faded in. Nobody saw the old one, and the clock,
/// in f32 seconds on the GPU, never grows past one sitting: after a day
/// its steps are too coarse for smooth motion.
pub const FRESH_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// The seed for a fresh start after `seed`: another rain, the same one
/// each time for a given seed (so `--seed` runs stay repeatable).
pub fn fresh_seed(seed: u32) -> u32 {
    rain::mix(seed.wrapping_add(0x9e37_79b9))
}

pub use settings::Settings;
pub use world::{Grid, Rect, World};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_start_is_another_rain() {
        let mut seed = 7;
        let mut seen = std::collections::HashSet::from([seed]);
        for _ in 0..100 {
            seed = fresh_seed(seed);
            assert!(seen.insert(seed), "seed repeated");
        }
        assert_eq!(fresh_seed(7), fresh_seed(7));
    }
}
