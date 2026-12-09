//! The flight: the flat rain breaks up into 3D, the camera flies forward
//! through a field of rain columns, then comes to rest before a new wall of
//! rain, flat again; and again.
//!
//! The field is layers of column strips at growing depth, each layer the
//! rain under a seed of its own. Every [`LAYERS_PER_CYCLE`]th layer is a
//! *wall*: at rest the camera stands one screen distance (`z0`) before a
//! wall, which then fills the screen exactly as the 2D rain does (the wall
//! of the first cycle *is* the 2D rain: same seed, same cells). Leaving, the
//! wall's columns drop out and the layers behind fade in; arriving, the
//! reverse. Distances are in units of `z0`.
//!
//! Like the rest of the rain this is a pure function of the time: every
//! screen of a desktop computes the same camera, and nothing is stored.

/// Depth between layers, in units of `z0`.
pub const LAYER_GAP: f32 = 0.25;
/// Layers flown through per cycle, wall to wall.
pub const LAYERS_PER_CYCLE: u32 = 48;
/// Share of columns present in an ordinary layer.
pub const OCCUPANCY: f32 = 0.1;
/// Layers drawn behind the nearest (the field's visible depth).
pub const VISIBLE_LAYERS: u32 = 24;
/// Seconds of flat rain at the start of a cycle.
pub const FLAT: f32 = 45.0;
/// Seconds of flat rain before the first flight: shorter, so nobody waits
/// long for it (15–20 s); the timeline starts this far
/// into the first cycle's flat stage.
pub const FIRST_FLAT: f32 = 18.0;
/// Seconds the wall takes to break up while the camera speeds up.
pub const BREAK: f32 = 8.0;
/// Seconds of flight at cruising speed.
pub const CRUISE: f32 = 50.0;
/// Seconds the camera takes to slow to a stop before the next wall.
pub const ARRIVE: f32 = 10.0;
/// Seconds per cycle.
pub const CYCLE: f32 = FLAT + BREAK + CRUISE + ARRIVE;

/// Cruising speed in `z0` per second: chosen so that a cycle's travel is a
/// whole number of layers and every cycle ends exactly before a wall.
pub fn cruise_speed() -> f32 {
    LAYERS_PER_CYCLE as f32 * LAYER_GAP / (BREAK / 2.0 + CRUISE + ARRIVE / 2.0)
}

/// The flight at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlightState {
    /// The wall this cycle started from (an absolute layer number).
    pub wall: u32,
    /// How far the camera has come since that wall, in `z0`.
    pub travel: f32,
    /// How much of the field shows: 0 flat (the wall only), 1 in flight.
    pub reveal: f32,
}

/// Smoothstep.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The flight at `t` seconds.
pub fn at(t: f32) -> FlightState {
    let t = t.max(0.0) + (FLAT - FIRST_FLAT);
    let cycle = (t / CYCLE).floor();
    let local = t - cycle * CYCLE;
    let wall = cycle as u32 * LAYERS_PER_CYCLE;
    let v = cruise_speed();
    let (travel, reveal) = if local < FLAT {
        (0.0, 0.0)
    } else if local < FLAT + BREAK {
        let x = local - FLAT;
        (v * x * x / (2.0 * BREAK), ease(x / BREAK))
    } else if local < FLAT + BREAK + CRUISE {
        let x = local - FLAT - BREAK;
        (v * BREAK / 2.0 + v * x, 1.0)
    } else {
        let x = local - FLAT - BREAK - CRUISE;
        (
            v * BREAK / 2.0 + v * CRUISE + v * x - v * x * x / (2.0 * ARRIVE),
            1.0 - ease(x / ARRIVE),
        )
    };
    FlightState {
        wall,
        travel,
        reveal,
    }
}

/// Hash salts of the layers (shared with `rain.wgsl`).
pub const SALT_LAYER_OCC: u32 = 31;
/// See [`SALT_LAYER_OCC`].
pub const SALT_LAYER_X: u32 = 32;
/// See [`SALT_LAYER_OCC`].
pub const SALT_LAYER_Y: u32 = 33;

/// One layer of the field as the shader draws it this frame: everything
/// about it that is the same for every pixel, worked out once here rather
/// than per pixel and layer on the GPU (the flight was 7× the
/// flat rain's cost, mostly this).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// Its number (absolute, counting from the first wall).
    pub number: u32,
    /// Depth from the eye, in `z0`.
    pub depth: f32,
    /// Brightness: reveal, falling off with depth, fading at both ends.
    pub bright: f32,
    /// Sideways shift of its columns, in cells (walls: none).
    pub shift: [f32; 2],
    /// The rain's seed in this layer.
    pub seed: u32,
    /// The occupancy hash with the column still to mix in:
    /// `hash(seed, SALT_LAYER_OCC, n, c, 0)` is `mix(mix(column_key ^ c) ^ 0)`.
    pub column_key: u32,
    /// Whether it is a wall (whole at rest, thinning as it breaks up).
    pub wall: bool,
}

/// The layers in front of the eye at `state`, nearest first, for the world
/// `seed`: at most [`VISIBLE_LAYERS`], only those bright enough to draw.
/// Flat, the wall alone.
pub fn layers(seed: u32, state: FlightState) -> Vec<Layer> {
    use crate::rain::{hash, mix, unit};
    let count = VISIBLE_LAYERS as i32;
    let far = VISIBLE_LAYERS as f32 * LAYER_GAP;
    let first = ((state.travel - 1.0 + 0.05) / LAYER_GAP).ceil().max(0.0) as i32;
    let last = if state.reveal <= 0.0 {
        first + 1
    } else {
        first + count
    };
    (first..last)
        .filter_map(|k| {
            let depth = 1.0 + k as f32 * LAYER_GAP - state.travel;
            if depth <= 0.05 {
                return None;
            }
            let n = state.wall + k as u32;
            let wall = n.is_multiple_of(LAYERS_PER_CYCLE);
            let bright = if wall { 1.0 } else { state.reveal }
                * (1.0f32.min(1.0 / depth)
                    * ((far - depth) / (0.4 * far)).clamp(0.0, 1.0)
                    * ((depth - 0.08) / 0.3).clamp(0.0, 1.0));
            if bright <= 0.001 {
                return None;
            }
            let seed = seed ^ mix(n);
            let shift = if wall {
                [0.0, 0.0]
            } else {
                [
                    unit(hash(seed, SALT_LAYER_X, n, 0, 0)),
                    unit(hash(seed, SALT_LAYER_Y, n, 0, 0)),
                ]
            };
            Some(Layer {
                number: n,
                depth,
                bright,
                shift,
                seed,
                column_key: mix(
                    mix(seed.wrapping_add(SALT_LAYER_OCC.wrapping_mul(0x9e37_79b9))) ^ n,
                ),
                wall,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_are_the_wall_alone_when_flat() {
        let flat = layers(7, at(1.0));
        assert_eq!(flat.len(), 1);
        let wall = flat[0];
        assert!(wall.wall && wall.depth == 1.0 && wall.bright > 0.0);
        assert_eq!(wall.shift, [0.0, 0.0]);
        let flying = layers(7, at(FIRST_FLAT + BREAK + 10.0));
        assert!(flying.len() > 4 && flying.len() <= VISIBLE_LAYERS as usize);
        assert!(flying.windows(2).all(|p| p[0].depth < p[1].depth));
        // The column key is the occupancy hash with the column left out.
        use crate::rain::{hash, mix};
        for l in &flying {
            assert_eq!(l.seed, 7 ^ mix(l.number));
            for c in [0u32, 5, 77, 1000] {
                assert_eq!(
                    mix(mix(l.column_key ^ c)),
                    hash(l.seed, SALT_LAYER_OCC, l.number, c, 0)
                );
            }
        }
    }

    #[test]
    fn a_cycle_starts_flat_and_ends_exactly_before_the_next_wall() {
        let start = at(0.0);
        assert_eq!((start.wall, start.travel, start.reveal), (0, 0.0, 0.0));
        assert_eq!(at(FIRST_FLAT - 0.01).reveal, 0.0);
        assert!(at(FIRST_FLAT + 0.5).reveal > 0.0);
        // Times below are of the timeline proper (the first flat shortened).
        let at = |t: f32| at(t - (FLAT - FIRST_FLAT));
        let end = at(CYCLE - 1e-3);
        let span = LAYERS_PER_CYCLE as f32 * LAYER_GAP;
        assert!((end.travel - span).abs() < 1e-3, "{}", end.travel);
        assert!(end.reveal < 1e-3);
        let next = at(CYCLE + 1e-3);
        assert_eq!(
            (next.wall, next.travel, next.reveal),
            (LAYERS_PER_CYCLE, 0.0, 0.0)
        );
    }

    #[test]
    fn the_camera_moves_smoothly_forward() {
        // One whole cycle of the timeline proper.
        let at = |t: f32| at(t - (FLAT - FIRST_FLAT));
        let mut last = at(0.0);
        let dt = 1.0 / 30.0;
        let mut top = 0.0f32;
        for i in 1..(CYCLE / dt) as u32 {
            let s = at(i as f32 * dt);
            let step = s.travel - last.travel;
            assert!(step >= -1e-4, "backwards at {}", i as f32 * dt);
            // No jumps: at most the cruising speed's step.
            assert!(step <= cruise_speed() * dt * 1.001 + 1e-4);
            top = top.max(step / dt);
            last = s;
        }
        assert!((top - cruise_speed()).abs() < 0.01);
    }
}
