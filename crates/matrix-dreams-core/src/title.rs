//! The title that opens the showcase: "Matrix Dreams" in green letters,
//! standing in the first look's rain, already cut by an invisible blade
//! into [`BANDS`] horizontal bands, each shifted a little sideways, as if
//! broken. It holds still, then flies toward the eye as one piece, the
//! broken shape unchanged, rising as it comes, and passes over the viewer
//! out of sight, leaving the rain. Its own motion is plain: no wobble
//! of its own (the ripple below runs through the picture, not the title).
//!
//! A pure function of the time, like the rest; depths and offsets are in
//! units of `z0` (see `flight.rs`), the title centred on the main screen
//! (where its viewer sits; the desktop's centre can be the gap between two
//! screens), growing across the others as it comes.
//!
//! While it holds, a ripple rises through the desk once, bottom to top, as
//! through the studio logos at the start of 1 (the lot, 3.7-5.7 s, where
//! the bands cross sideways): a soft band in which the picture, title and
//! rain alike, bends sideways in waves.

/// Horizontal bands the title is cut into.
pub const BANDS: usize = 4;
/// Seconds it takes to appear.
pub const APPEAR: f32 = 1.5;
/// When it starts toward the eye: after it has held for the ripple
/// ([`WAVE`]).
pub const FLY: f32 = APPEAR + WAVE;
/// Seconds it takes to pass the eye.
pub const FLIGHT: f32 = 3.0;
/// Seconds from the title's start to its end.
pub const DURATION: f32 = FLY + FLIGHT;
/// The title's width, in `z0` (the reference screen's width).
pub const WIDTH: f32 = 0.62;
/// How far it comes: its depth at the end of its flight, in `z0`.
pub const NEAREST: f32 = 0.05;
/// Each band's sideways shift, top first, in `z0`: the broken look, small
/// enough to read easily.
pub const SHIFTS: [f32; BANDS] = [-0.0045, 0.003, -0.002, 0.004];
/// Seconds the ripple takes to rise through the desk: the whole hold, from
/// fully shown to the start of the flight (the film's crossed in 2 s; this
/// one slower, for calm).
pub const WAVE: f32 = 4.0;
/// The ripple's size, in `z0` (the reference screen's width), measured on
/// the film's frames: the picture shifts sideways by up to 1.5 % of the
/// width, in waves 40 % of the height long (16:9), inside a band about a
/// fifth of the width (its half width here).
pub const WAVE_SHIFT: f32 = 0.015;
/// See [`WAVE_SHIFT`].
pub const WAVE_LENGTH: f32 = 0.225;
/// See [`WAVE_SHIFT`].
pub const WAVE_BAND: f32 = 0.1;

/// How far the ripple has risen through the desk `t` seconds after the
/// title starts, 0 (below its bottom) to 1 (above its top); `None` before
/// and after.
pub fn wave_at(t: f32) -> Option<f32> {
    let s = (t - APPEAR) / WAVE;
    (0.0..1.0).contains(&s).then_some(s)
}

/// One band of the title at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    /// Depth from the eye, in `z0` (1: in the screens' plane).
    pub depth: f32,
    /// Offset of its centre from the desk's, in `z0` (y down).
    pub offset: [f32; 2],
    /// How much of it shows, 0 to 1.
    pub alpha: f32,
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The title `t` seconds after it starts, top band first; `None` before it
/// starts and once it has gone.
pub fn at(t: f32) -> Option<[Band; BANDS]> {
    if !(0.0..DURATION).contains(&t) {
        return None;
    }
    // The flight: slow to start, then quicker, rising so it passes above
    // the eye; fading as it goes by.
    let s = ((t - FLY) / FLIGHT).clamp(0.0, 1.0);
    let e = s * s;
    let alpha = ease(t / APPEAR) * (1.0 - ease((s - 0.8) / 0.2));
    Some(std::array::from_fn(|k| Band {
        depth: 1.0 - (1.0 - NEAREST) * e,
        offset: [SHIFTS[k], -0.11 * e],
        alpha,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ripple_crosses_once_while_the_title_holds() {
        assert_eq!(wave_at(APPEAR - 0.01), None);
        assert_eq!(wave_at(APPEAR), Some(0.0));
        assert_eq!(wave_at(FLY), None);
        let mut last = -1.0;
        for i in 0..100 {
            let t = APPEAR + WAVE * i as f32 / 100.0;
            let s = wave_at(t).expect("under way");
            assert!(s > last);
            last = s;
            // The title stands whole meanwhile.
            assert!(
                at(t)
                    .unwrap()
                    .iter()
                    .all(|b| b.alpha == 1.0 && b.depth == 1.0)
            );
        }
    }

    #[test]
    fn appears_broken_holds_and_flies_as_one() {
        assert!(at(-0.1).is_none());
        let start = at(0.0).expect("starts");
        assert!(start.iter().all(|b| b.alpha == 0.0 && b.depth == 1.0));
        // Broken from the start, and the shape never changes.
        let whole = at(FLY - 0.1).unwrap();
        assert!(whole.iter().all(|b| b.alpha == 1.0));
        assert!(whole.windows(2).all(|p| p[0].offset[0] != p[1].offset[0]));
        for i in 0..(DURATION * 30.0) as u32 {
            let now = at(i as f32 / 30.0).unwrap();
            for (k, b) in now.iter().enumerate() {
                assert_eq!(b.offset[0], SHIFTS[k]);
                assert_eq!(
                    (b.depth, b.offset[1], b.alpha),
                    (now[0].depth, now[0].offset[1], now[0].alpha)
                );
            }
        }
        // Flying: nearer and higher; gone at the end, smoothly.
        let flying = at(FLY + FLIGHT * 0.6).unwrap();
        assert!(flying[0].depth < 1.0 && flying[0].offset[1] < 0.0);
        assert!(at(DURATION - 0.01).unwrap()[0].alpha < 0.01);
        assert!(at(DURATION).is_none());
        let mut last = at(0.0).unwrap()[0];
        for i in 1..(DURATION * 60.0) as u32 {
            let now = at(i as f32 / 60.0).unwrap()[0];
            assert!((now.alpha - last.alpha).abs() < 0.05 && (now.depth - last.depth).abs() < 0.05);
            last = now;
        }
    }
}
