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
pub use settings::Settings;
pub use world::{Grid, Rect, World};
