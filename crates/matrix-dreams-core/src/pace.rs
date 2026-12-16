//! How often to draw. A screen saver first: light on
//! the machine comes before smoothness. 30 frames a second by default;
//! 10 or 15 for less (the plain rain needs little: 8–10 is enough for it),
//! 60 for more, or Auto: 60 only where it shows and costs nothing
//! the user would notice.
//!
//! - The flat rain steps a whole cell at a time (and the films ran at
//!   24 fps): 60 frames show it no better than 30.
//! - Continuous motion (the flight into 3D, the corridor, effects, the fade
//!   from black) does look smoother at 60.
//! - Frames last a whole number of display refreshes, so each stays on
//!   screen equally long (30 fps on a 144 Hz monitor is 28.8: five
//!   refreshes a frame), and the clock is snapped to that grid, so motion
//!   advances in equal steps however the timer wakes.
//!
//! Pure functions of the preset, the seed and the time, like the rest: every
//! screen picks the same rate at the same moment.

use serde::{Deserialize, Serialize};

use crate::effects;
use crate::film::Preset;

/// How often to draw (the "Frame rate" setting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Smoothness {
    /// Always 10 frames a second: the lightest.
    #[serde(rename = "10")]
    Fps10,
    /// Always 15.
    #[serde(rename = "15")]
    Fps15,
    /// Always [`LIGHT_FPS`] (30): the default.
    #[default]
    #[serde(rename = "30")]
    Fps30,
    /// [`SMOOTH_FPS`] while something moves continuously, and only when
    /// the machine can spare it (see [`target_fps`]); else [`LIGHT_FPS`].
    #[serde(rename = "auto")]
    Auto,
    /// Always [`SMOOTH_FPS`] (60).
    #[serde(rename = "60")]
    Fps60,
}

/// The choices in dialog order.
pub const SMOOTHNESSES: [Smoothness; 5] = [
    Smoothness::Fps10,
    Smoothness::Fps15,
    Smoothness::Fps30,
    Smoothness::Auto,
    Smoothness::Fps60,
];

impl Smoothness {
    /// The rate of a fixed choice; Auto has none (see [`target_fps`]).
    pub fn fixed_fps(self) -> Option<f32> {
        match self {
            Smoothness::Fps10 => Some(10.0),
            Smoothness::Fps15 => Some(15.0),
            Smoothness::Fps30 => Some(LIGHT_FPS),
            Smoothness::Fps60 => Some(SMOOTH_FPS),
            Smoothness::Auto => None,
        }
    }

    /// What the settings dialogs call it: the rate and its cost.
    pub fn name(self) -> &'static str {
        match self {
            Smoothness::Fps10 => "10 fps \u{2013} lightest",
            Smoothness::Fps15 => "15 fps \u{2013} lighter",
            Smoothness::Fps30 => "30 fps \u{2013} default",
            Smoothness::Auto => "Auto \u{2013} 60 fps in 3D when idle",
            Smoothness::Fps60 => "60 fps \u{2013} smoother, twice the CPU",
        }
    }
}

/// Frames per second of the light rate.
pub const LIGHT_FPS: f32 = 30.0;
/// Frames per second of the smooth rate.
pub const SMOOTH_FPS: f32 = 60.0;
/// Seconds before motion starts that the smooth rate begins, and after it
/// ends that the rate stays up (no flicker between the two at the edges).
pub const LEAD: f32 = 0.5;
/// See [`LEAD`].
pub const HOLD: f32 = 1.0;

/// Whether anything on screen moves continuously at `t` (rather than cell
/// by cell): the fade from black, the corridor, the flight away from its
/// flat stage, an effect under way.
pub fn in_motion(preset: &Preset, seed: u32, t: f32) -> bool {
    if t < crate::FADE_IN.as_secs_f32() || preset.corridor {
        return true;
    }
    if preset.flight {
        let now = preset.flight_at(t);
        if now.reveal > 0.0 || preset.flight_at(t + 0.05).travel != now.travel {
            return true;
        }
    }
    let pool = effects::Pool::of(preset);
    if pool.any() {
        let only = effects::KINDS
            .iter()
            .find(|k| **k as u32 == preset.effect_only)
            .copied();
        if effects::at(seed, t, only, preset.effect_every, pool).is_some() {
            return true;
        }
    }
    false
}

/// [`in_motion`] a little before and after `t` too (see [`LEAD`]).
pub fn wants_smooth(preset: &Preset, seed: u32, t: f32) -> bool {
    [t, t + LEAD * 0.5, t + LEAD, t - HOLD * 0.5, t - HOLD]
        .into_iter()
        .any(|at| in_motion(preset, seed, at.max(0.0)))
}

/// Frames per second to aim for at `t`. `constrained` is the machine's
/// state: on battery, in a power-saving mode, hot, or busy with other work;
/// Auto then stays light.
pub fn target_fps(
    smoothness: Smoothness,
    preset: &Preset,
    seed: u32,
    t: f32,
    constrained: bool,
) -> f32 {
    match smoothness.fixed_fps() {
        Some(fps) => fps,
        None if !constrained && wants_smooth(preset, seed, t) => SMOOTH_FPS,
        None => LIGHT_FPS,
    }
}

/// A display's refresh rate as reported, made exact: Windows reports whole
/// numbers and rounds the video rates down (59.94 Hz as 59), and a timer
/// 1.6 % slow beside the display would show one frame twice every couple
/// of seconds. A whole rate one short of a common one is taken as its
/// 1000/1001 rate.
pub fn exact_refresh(hz: f32) -> f32 {
    const COMMON: [f32; 8] = [24.0, 30.0, 48.0, 60.0, 72.0, 120.0, 144.0, 240.0];
    if hz.fract() == 0.0 && COMMON.contains(&(hz + 1.0)) {
        (hz + 1.0) * 1000.0 / 1001.0
    } else {
        hz
    }
}

/// Display refreshes per frame for `fps` on a display refreshing `refresh`
/// times a second: a whole number, at least 1, so every frame stays on
/// screen equally long. An unknown rate (0) counts as 60 Hz.
pub fn refreshes_per_frame(refresh: f32, fps: f32) -> u32 {
    let refresh = if refresh.is_finite() && refresh > 1.0 {
        refresh
    } else {
        60.0
    };
    ((refresh / fps.max(1.0)).round() as u32).max(1)
}

/// The rain's clock for a frame shown `elapsed` seconds after the start:
/// snapped to the grid of `period` seconds (one frame), so motion advances
/// in equal steps whatever the timer's jitter.
pub fn snap(elapsed: f64, period: f64) -> f64 {
    if period > 0.0 {
        (elapsed / period).round() * period
    } else {
        elapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight;

    #[test]
    fn rounded_down_video_rates_are_made_exact() {
        assert!((exact_refresh(59.0) - 59.94).abs() < 0.001);
        assert!((exact_refresh(119.0) - 119.88).abs() < 0.001);
        assert_eq!(exact_refresh(60.0), 60.0);
        assert_eq!(exact_refresh(59.94), 59.94);
        assert_eq!(exact_refresh(75.0), 75.0);
        assert_eq!(refreshes_per_frame(exact_refresh(59.0), 30.0), 2);
    }
    use crate::film::{Film, Look};

    #[test]
    fn whole_refreshes_per_frame() {
        assert_eq!(refreshes_per_frame(60.0, 30.0), 2);
        assert_eq!(refreshes_per_frame(60.0, 60.0), 1);
        assert_eq!(refreshes_per_frame(120.0, 30.0), 4);
        assert_eq!(refreshes_per_frame(144.0, 30.0), 5);
        assert_eq!(refreshes_per_frame(144.0, 60.0), 2);
        assert_eq!(refreshes_per_frame(165.0, 60.0), 3);
        assert_eq!(refreshes_per_frame(30.0, 60.0), 1);
        assert_eq!(refreshes_per_frame(0.0, 30.0), 2);
        assert_eq!(refreshes_per_frame(f32::NAN, 60.0), 1);
    }

    #[test]
    fn snapping_gives_equal_steps() {
        let period = 1.0 / 30.0;
        // Wake-ups up to a few milliseconds early or late.
        let jitter = [0.0, 0.004, -0.003, 0.002, -0.004, 0.001];
        let times: Vec<f64> = jitter
            .iter()
            .enumerate()
            .map(|(i, j)| snap(i as f64 * period + j, period))
            .collect();
        for pair in times.windows(2) {
            assert!((pair[1] - pair[0] - period).abs() < 1e-9);
        }
        assert_eq!(snap(1.234, 0.0), 1.234);
    }

    #[test]
    fn light_unless_moving_and_free() {
        let rain = Film::One
            .preset_in(Look::Rain)
            .with_effects(false, Default::default());
        let flight = Film::Two
            .preset_in(Look::Flight)
            .with_effects(false, Default::default());
        let corridor = Film::One.preset_in(Look::Corridor);
        let t_flat = 8.0;
        let t_flying = flight::FIRST_FLAT + flight::BREAK + 5.0;
        // The fade from black moves; then the flat rain does not.
        assert!(in_motion(&rain, 1, 0.5));
        assert!(!wants_smooth(&rain, 1, t_flat));
        assert!(!wants_smooth(&flight, 1, t_flat));
        assert!(wants_smooth(&flight, 1, t_flying));
        // Up a little before the break-up starts.
        assert!(wants_smooth(&flight, 1, flight::FIRST_FLAT - 0.3));
        assert!(wants_smooth(&corridor, 1, 100.0));
        let auto = |p: &Preset, t, constrained| target_fps(Smoothness::Auto, p, 1, t, constrained);
        assert_eq!(auto(&flight, t_flying, false), SMOOTH_FPS);
        assert_eq!(auto(&flight, t_flying, true), LIGHT_FPS);
        assert_eq!(auto(&flight, t_flat, false), LIGHT_FPS);
        assert_eq!(
            target_fps(Smoothness::Fps30, &corridor, 1, 100.0, false),
            LIGHT_FPS
        );
        assert_eq!(
            target_fps(Smoothness::Fps60, &rain, 1, t_flat, true),
            SMOOTH_FPS
        );
        // A fixed rate is that rate whatever moves.
        assert_eq!(
            target_fps(Smoothness::Fps10, &flight, 1, t_flying, false),
            10.0
        );
        assert_eq!(
            target_fps(Smoothness::Fps15, &corridor, 1, 100.0, false),
            15.0
        );
        assert_eq!(refreshes_per_frame(60.0, 10.0), 6);
        assert_eq!(refreshes_per_frame(144.0, 15.0), 10);
    }

    #[test]
    fn effects_count_as_motion() {
        let p = Film::Two.preset_in(Look::Rain);
        let busy = (0..2000)
            .map(|i| i as f32 * 0.1)
            .find(|&t| {
                t > 5.0 && effects::at(3, t, None, p.effect_every, effects::Pool::of(&p)).is_some()
            })
            .expect("an effect within 200 s");
        assert!(in_motion(&p, 3, busy));
    }
}
