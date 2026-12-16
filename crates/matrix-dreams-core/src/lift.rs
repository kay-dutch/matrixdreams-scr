//! The column wave, one of our own 3D effects (the "3D effects" setting,
//! not the films'): a wave runs across the desk, from one edge to the
//! other, and as it passes the columns of code rise a little toward the
//! viewer, one after another, and settle back, as if the flat rain were a
//! surface of strips with depth. Plain rain looks only. It comes on the
//! effects' one schedule (`crate::effects::Kind::Wave`), so never beside
//! another effect.

/// Seconds a wave takes to cross the desk, whatever its width, at the
/// "Calm" speed: the longest, so the effects' schedule keeps this much room
/// for it (`crate::effects::Kind::Wave`).
pub const DURATION: f32 = 5.0;
/// Seconds it takes at the films' speed: briskly, as a ripple runs over
/// water (`Preset::effects_3d_time`; also the flight's page turn).
pub const QUICK: f32 = 3.0;
/// How far a column rises at the wave's crest: this share of the way
/// toward the eye (its glyphs grow by 1 / (1 - LIFT)).
pub const LIFT: f32 = 0.1;
/// The wave's half width, in screen widths (`z0`).
pub const HALF_WIDTH: f32 = 0.18;

/// How far a column rises at distance `d` from the crest, in half widths:
/// a smooth hump, `LIFT` at the crest, 0 a half width away and beyond.
pub fn rise(d: f32) -> f32 {
    let x = d.abs().min(1.0);
    LIFT * 0.5 * (1.0 + (std::f32::consts::PI * x).cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hump_peaks_at_the_crest_and_dies_out_at_its_edge() {
        assert!((rise(0.0) - LIFT).abs() < 1e-6);
        assert!(rise(1.0).abs() < 1e-6 && rise(-2.0) == 0.0);
        assert!(rise(0.3) > rise(0.6) && rise(0.6) > 0.0);
    }
}
