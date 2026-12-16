//! A figure in the corridor, after the film's "woman in the red dress": now
//! and then a woman is there ahead in the corridor, seen from behind,
//! walking away. She fades in out of nothing, walks calmly down the
//! corridor faster than the eye follows, and dissolves into the dark, far
//! off and faint, like a ghost. She is made of code like everything else;
//! her dress (a fitted red satin halter cocktail dress to the knee) is red
//! glyphs, raining pixels at that distance. Generic at a distance: a
//! silhouette, not a portrait.
//!
//! A pure function of the seed and the time, like the rest: every screen
//! draws her at the same place. Depths are relative to the eye, in units of
//! `z0` (see `flight.rs`); her height is [`HEIGHT`].

use crate::rain::{hash, unit};

/// Seconds between appearances.
pub const PERIOD: f32 = 150.0;
/// Seconds before the first.
pub const FIRST: f32 = 20.0;
/// Seconds she is in view, from the first trace of her to the last.
pub const WALK: f32 = 50.0;
/// Seconds she takes to appear out of nothing.
pub const FADE_IN: f32 = 5.0;
/// Seconds she takes to dissolve into the dark.
pub const FADE_OUT: f32 = 10.0;
/// Her height, in `z0` (the corridor is 0.54 high).
pub const HEIGHT: f32 = 0.34;
/// Depth where she appears: far down the corridor, like an idea or a ghost.
pub const START: f32 = 6.0;
/// How solid she is at most: translucent, the code behind her shows
/// through, like a ghost.
pub const OPACITY: f32 = 0.65;
/// Her walking speed along the corridor, `z0` a second: a calm walk
/// (about 1.1 m/s for her height).
pub const SPEED: f32 = 0.22;
/// The eye's own walk down the corridor, `z0` a second (`CORRIDOR_SPEED`
/// in `rain.wgsl`): she draws away at the difference.
pub const EYE_SPEED: f32 = 0.12;
/// Length of one of her steps, `z0` (about 0.41 of her height).
pub const STEP: f32 = 0.14;

/// Where the figure is and what she is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Figure {
    /// Depth from the eye, in `z0`.
    pub depth: f32,
    /// Sideways offset from the corridor's middle, in `z0`.
    pub x: f32,
    /// The walk cycle's phase, radians (still while standing).
    pub walk: f32,
    /// How far she has turned, 0 (facing the viewer) to 1 (her back).
    pub turn: f32,
    /// Her hand on her hip, 0 (arm down) to 1, while she stands.
    pub pose: f32,
    /// Fade, 0 to 1, at the ends of her appearance.
    pub alpha: f32,
    /// The rotoscoped frame to show (an index into
    /// `assets/figure/woman_sdf.png`, see [`frames`]).
    pub frame: u32,
}

/// Where each set of rotoscoped frames starts in the atlas, and how many
/// frames it has (`tools/make_figure_atlas.py` packs them in this order).
pub mod frames {
    /// Walking toward the viewer: one cycle (two steps).
    pub const WALK_FRONT: (u32, u32) = (0, 8);
    /// Walking away.
    pub const WALK_BACK: (u32, u32) = (8, 8);
    /// Standing, turning from facing the viewer (0°) to her back (180°).
    pub const TURN: (u32, u32) = (16, 7);
    /// From arms down to a hand on her hip.
    pub const HIP_IN: (u32, u32) = (23, 4);
    /// Waiting, hand on hip: a loop.
    pub const IDLE_HIP: (u32, u32) = (27, 4);
    /// Frames in the atlas.
    pub const COUNT: u32 = 31;
}

/// Frame `i` of `set` (clamped).
fn of(set: (u32, u32), i: u32) -> u32 {
    set.0 + i.min(set.1 - 1)
}

/// The top of her head in each rotoscoped frame ([`frames`] order), in
/// units of her height from the soles of her feet: x from her centre line,
/// y up. Measured from `assets/figure/woman.json` (the frame's highest
/// point, and the middle of its outline within 0.06 of it).
pub const HEADS: [[f32; 2]; frames::COUNT as usize] = [
    [0.0000, 0.9939],
    [-0.0030, 0.9944],
    [-0.0042, 1.0058],
    [-0.0030, 1.0022],
    [0.0000, 0.9939],
    [0.0030, 0.9944],
    [0.0042, 1.0058],
    [0.0030, 1.0022],
    [0.0000, 0.9939],
    [0.0030, 0.9944],
    [0.0042, 1.0058],
    [0.0030, 1.0022],
    [0.0000, 0.9939],
    [-0.0030, 0.9944],
    [-0.0042, 1.0058],
    [-0.0030, 1.0022],
    [0.0000, 1.0073],
    [-0.0057, 1.0073],
    [-0.0091, 1.0073],
    [-0.0095, 1.0073],
    [-0.0074, 1.0073],
    [-0.0040, 1.0073],
    [0.0000, 1.0073],
    [0.0000, 1.0074],
    [-0.0025, 1.0080],
    [-0.0070, 1.0076],
    [-0.0094, 1.0064],
    [-0.0094, 1.0064],
    [-0.0094, 1.0065],
    [-0.0123, 1.0062],
    [-0.0094, 1.0063],
];

/// The frame of a walk set at walk phase `walk` (radians; a cycle is 2π).
fn walking(set: (u32, u32), walk: f32) -> u32 {
    let cycle = (walk / std::f32::consts::TAU).rem_euclid(1.0);
    of(set, (cycle * set.1 as f32) as u32)
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The figure at `t`, if she is in the corridor.
pub fn at(seed: u32, t: f32) -> Option<Figure> {
    if t < FIRST {
        return None;
    }
    let k = ((t - FIRST) / PERIOD).floor() as u32;
    let local = t - FIRST - k as f32 * PERIOD;
    if local >= WALK {
        return None;
    }
    let x = (unit(hash(seed, 601, k, 0, 0)) - 0.5) * 0.16;
    // Her steps keep pace with her speed (no sliding feet): half a walk
    // cycle (π) per step.
    let walk = local * SPEED / STEP * std::f32::consts::PI;
    Some(Figure {
        depth: START + (SPEED - EYE_SPEED) * local,
        x,
        walk,
        turn: 1.0,
        pose: 0.0,
        alpha: OPACITY * ease(local / FADE_IN) * ease((WALK - local) / FADE_OUT),
        frame: walking(frames::WALK_BACK, walk),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn her_head_tops_every_frame() {
        assert_eq!(HEADS.len(), frames::COUNT as usize);
        assert!(
            HEADS
                .iter()
                .all(|h| h[0].abs() < 0.03 && (0.98..1.02).contains(&h[1]))
        );
    }

    #[test]
    fn she_appears_walks_away_and_dissolves() {
        assert!(at(1, FIRST - 0.1).is_none());
        let start = at(1, FIRST + 0.01).expect("she appears");
        assert!((start.depth - START).abs() < 0.01 && start.alpha < 0.01);
        // Seen from behind, walking, all the while.
        let mid = at(1, FIRST + WALK / 2.0).expect("walking away");
        assert_eq!((mid.alpha, mid.turn, mid.pose), (OPACITY, 1.0, 0.0));
        let f = |t: f32| at(1, FIRST + t).unwrap().frame;
        let seen: std::collections::HashSet<u32> = (0..1000).map(|i| f(i as f32 * 0.05)).collect();
        assert_eq!(
            seen,
            (frames::WALK_BACK.0..frames::WALK_BACK.0 + 8).collect()
        );
        // Away from the eye, steadily, and gone at the end.
        let mut last = start.depth;
        for i in 1..(WALK * 30.0) as u32 {
            let d = at(1, FIRST + i as f32 / 30.0).map_or(last, |f| f.depth);
            assert!(d > last && d - last < 0.01, "{last} -> {d}");
            last = d;
        }
        assert!(at(1, FIRST + WALK - 0.01).unwrap().alpha < 0.01);
        assert!(at(1, FIRST + WALK + 0.1).is_none());
        assert!(at(1, FIRST + PERIOD + 1.0).is_some());
    }
}
