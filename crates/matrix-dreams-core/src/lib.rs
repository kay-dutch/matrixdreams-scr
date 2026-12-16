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
pub mod lift;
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

/// How long the rain takes to fall in from black at the start, or after a
/// change of film or look, as the films' rain begins: column by column,
/// each from its own moment, as the showcase's changes and as slowly
/// (looks that open on the flat rain; the others fade in).
pub const FALL_IN: f32 = crate::showcase::CHANGE;

/// How far the fall-in is `since` a start or a change: 0 to 1 over
/// [`FALL_IN`].
pub fn fall_in(since: std::time::Duration) -> f32 {
    (since.as_secs_f32() / FALL_IN).clamp(0.0, 1.0)
}

/// Whether the date (month 1-12, day) is in the festive season, 15
/// December to 7 January: the showcase's title and the corridor's woman
/// wear a Christmas hat.
pub fn festive(month: u32, day: u32) -> bool {
    (month == 12 && day >= 15) || (month == 1 && day <= 7)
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
    fn the_festive_season_runs_from_mid_december_to_twelfth_night() {
        assert!(!festive(12, 14));
        assert!(festive(12, 15) && festive(12, 25) && festive(12, 31));
        assert!(festive(1, 1) && festive(1, 7));
        assert!(!festive(1, 8) && !festive(6, 15) && !festive(11, 30));
    }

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

    #[test]
    fn the_flat_rain_falls_in_from_black_the_others_fade() {
        let at = |s: f32| fall_in(std::time::Duration::from_secs_f32(s));
        assert_eq!(at(0.0), 0.0);
        assert!((at(FALL_IN / 2.0) - 0.5).abs() < 1e-6);
        assert_eq!(at(FALL_IN + 1.0), 1.0);
        for film in [Film::One, Film::Two, Film::Three, Film::Four] {
            for look in [Look::Rain, Look::Flight, Look::Golden] {
                assert!(film.preset_in(look).fall_in, "{film:?} {look:?}");
            }
            for look in [Look::Trace, Look::Flight3d, Look::Golden3d, Look::Corridor] {
                assert!(!film.preset_in(look).fall_in, "{film:?} {look:?}");
            }
            // The showcase's looks rain in over each other instead.
            assert!(!film.preset_in(Look::Rain).in_showcase().fall_in);
        }
    }
}
