//! The flight: the flat rain breaks up into 3D, the camera flies forward
//! through a field of rain columns, then comes to rest before a new wall of
//! rain, flat again; and again. The 3D looks fly on for ever instead
//! ([`endless`]): cruising from the start, no flat stage, no walls.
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
/// How much the spreading dissolve ("3D effects") speeds up as it runs:
/// it starts at its plain pace and ends `1 / (1 - TEAR_ACCEL)` times
/// faster (see [`tear_reach`]).
pub const TEAR_ACCEL: f32 = 0.75;
/// Seconds the spreading dissolve ("3D effects") takes at the films'
/// speed, a little quicker than the column wave (`Preset::tear_time`; at
/// the "Calm" speed it takes `lift::DURATION`, as the wave).
pub const TEAR_QUICK: f32 = 2.0;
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
    /// The spreading dissolve's clock ("3D effects"): 0 flat, 1 done; at
    /// an even pace over `page_time` seconds (see [`at`]; as brisk as the
    /// column wave), well ahead of the reveal. 0 again for the arrival,
    /// which gathers the next wall without it.
    pub page: f32,
    /// Whether every [`LAYERS_PER_CYCLE`]th layer is a wall (the flight
    /// into 3D); the endless flight has none.
    pub walls: bool,
}

/// When the spreading dissolve reaches the point `share` of its run away
/// from its origin, as a share of its plain run (`share` itself): the same
/// pace at the start, then faster and faster, `accel` (0 to below 1)
/// setting how much. `rain.wgsl`'s `tear_share` does the same.
pub fn tear_reach(share: f32, accel: f32) -> f32 {
    let s = share.clamp(0.0, 1.0);
    s - 0.5 * accel * s * s
}

/// Smoothstep.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The flight at `t` seconds, its wall's page (the "3D effects" tear)
/// turning over `page_time` seconds (`Preset::tear_time`).
pub fn at(t: f32, page_time: f32) -> FlightState {
    let t = t.max(0.0) + (FLAT - FIRST_FLAT);
    let cycle = (t / CYCLE).floor();
    let local = t - cycle * CYCLE;
    let wall = cycle as u32 * LAYERS_PER_CYCLE;
    let v = cruise_speed();
    let (travel, reveal, page) = if local < FLAT {
        (0.0, 0.0, 0.0)
    } else if local < FLAT + BREAK {
        let x = local - FLAT;
        (
            v * x * x / (2.0 * BREAK),
            ease(x / BREAK),
            (x / page_time).min(1.0),
        )
    } else if local < FLAT + BREAK + CRUISE {
        let x = local - FLAT - BREAK;
        (v * BREAK / 2.0 + v * x, 1.0, 1.0)
    } else {
        let x = local - FLAT - BREAK - CRUISE;
        (
            v * BREAK / 2.0 + v * CRUISE + v * x - v * x * x / (2.0 * ARRIVE),
            1.0 - ease(x / ARRIVE),
            0.0,
        )
    };
    FlightState {
        wall,
        travel,
        reveal,
        page,
        walls: true,
    }
}

/// Seconds the endless flight takes over one cycle's layers.
pub fn endless_period() -> f32 {
    LAYERS_PER_CYCLE as f32 * LAYER_GAP / cruise_speed()
}

/// The endless flight at `t` seconds (the 3D looks): at cruising speed from
/// the start, the whole field shown, no walls. The count restarts every
/// [`endless_period`] as the flight's does, so the numbers stay small
/// however long it runs; the camera's position goes on smoothly across.
pub fn endless(t: f32) -> FlightState {
    let period = endless_period();
    // One cycle in, so the layers nearer than the screen are there from
    // the first frame.
    let t = t.max(0.0) + period;
    let cycle = (t / period).floor();
    FlightState {
        wall: cycle as u32 * LAYERS_PER_CYCLE,
        travel: cruise_speed() * (t - cycle * period),
        reveal: 1.0,
        page: 1.0,
        walls: false,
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
/// `torn`: whether the wall tears open (`Preset::tear`), the field behind
/// then left whole here for the shader to show where torn.
pub fn layers(seed: u32, state: FlightState, torn: bool) -> Vec<Layer> {
    use crate::rain::{hash, mix, unit};
    let count = VISIBLE_LAYERS as i32;
    let far = VISIBLE_LAYERS as f32 * LAYER_GAP;
    // With walls nothing lies between the eye and the cycle's wall; the
    // endless flight goes on into the layers counted from the cycle before.
    let lowest = if state.walls { 0 } else { -(state.wall as i32) };
    let first = (((state.travel - 1.0 + 0.05) / LAYER_GAP).ceil() as i32).max(lowest);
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
            let n = (state.wall as i32 + k) as u32;
            let wall = state.walls && n.is_multiple_of(LAYERS_PER_CYCLE);
            // The field fades in with the reveal; or, when the wall tears
            // (`torn`), shows where it has torn (the shader masks it: see
            // `rain.wgsl`'s tear).
            let bright = if wall || torn { 1.0 } else { state.reveal }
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
    fn the_dissolve_starts_at_its_pace_then_speeds_up() {
        assert_eq!(tear_reach(0.3, 0.0), 0.3);
        let pace = |s: f32| (tear_reach(s + 1e-3, TEAR_ACCEL) - tear_reach(s, TEAR_ACCEL)) / 1e-3;
        assert!((pace(0.0) - 1.0).abs() < 1e-2);
        // Always onward, ever faster, done sooner.
        let mut last = pace(0.0);
        for i in 1..=99 {
            let now = pace(i as f32 / 100.0);
            assert!(now > 0.0 && now < last);
            last = now;
        }
        assert!(tear_reach(1.0, TEAR_ACCEL) < 1.0);
    }

    #[test]
    fn the_page_turns_briskly_and_the_arrival_does_without() {
        let start = FIRST_FLAT;
        assert_eq!(at(start - 0.01, crate::lift::QUICK).page, 0.0);
        // Turned within crate::lift::QUICK seconds, while the break goes on.
        assert!((at(start + crate::lift::QUICK, crate::lift::QUICK).page - 1.0).abs() < 1e-6);
        assert!(at(start + crate::lift::QUICK, crate::lift::QUICK).reveal < 1.0);
        assert!(
            at(start + crate::lift::QUICK / 2.0, crate::lift::QUICK).page
                > at(start + crate::lift::QUICK / 2.0, crate::lift::QUICK).reveal
        );
        // Whole through the cruise; none in the arrival.
        let arrive = start + BREAK + CRUISE;
        assert_eq!(at(arrive - 1.0, crate::lift::QUICK).page, 1.0);
        assert_eq!(at(arrive + 0.01, crate::lift::QUICK).page, 0.0);
        assert_eq!(at(arrive + ARRIVE - 0.01, crate::lift::QUICK).page, 0.0);
        // Never back and forth within a phase.
        let mut last = 0.0;
        for i in 0..((crate::lift::QUICK * 100.0) as u32) {
            let p = at(start + i as f32 / 100.0, crate::lift::QUICK).page;
            assert!(p >= last);
            last = p;
        }
    }

    #[test]
    fn layers_are_the_wall_alone_when_flat() {
        let flat = layers(7, at(1.0, crate::lift::QUICK), false);
        assert_eq!(flat.len(), 1);
        let wall = flat[0];
        assert!(wall.wall && wall.depth == 1.0 && wall.bright > 0.0);
        assert_eq!(wall.shift, [0.0, 0.0]);
        let flying = layers(7, at(FIRST_FLAT + BREAK + 10.0, crate::lift::QUICK), false);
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
        let start = at(0.0, crate::lift::QUICK);
        assert_eq!((start.wall, start.travel, start.reveal), (0, 0.0, 0.0));
        assert_eq!(at(FIRST_FLAT - 0.01, crate::lift::QUICK).reveal, 0.0);
        assert!(at(FIRST_FLAT + 0.5, crate::lift::QUICK).reveal > 0.0);
        // Times below are of the timeline proper (the first flat shortened).
        let at = |t: f32| at(t - (FLAT - FIRST_FLAT), crate::lift::QUICK);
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
    fn the_endless_flight_never_lands_and_goes_on_smoothly() {
        let p = endless_period();
        // In flight from the first frame, the field full, no walls.
        let start = endless(0.0);
        assert_eq!((start.reveal, start.walls), (1.0, false));
        let field = layers(7, start, false);
        assert!(field.len() > 12 && field.iter().all(|l| !l.wall));
        assert!(field[0].depth < 0.5, "layers nearer than the screen");
        // Across the count's restart: every layer stays where it was,
        // only a frame's travel nearer; none lost, none popping in near.
        for k in 1..4 {
            let t = k as f32 * p;
            let dt = 1.0 / 30.0;
            let before = layers(7, endless(t - dt / 2.0), false);
            let after = layers(7, endless(t + dt / 2.0), false);
            let step = cruise_speed() * dt;
            for b in &before {
                if let Some(a) = after.iter().find(|a| a.number == b.number) {
                    assert!((b.depth - a.depth - step).abs() < 1e-3, "{b:?} -> {a:?}");
                    assert_eq!(a.seed, b.seed);
                } else {
                    assert!(
                        b.depth < 0.1 + step,
                        "layer {} lost at {}",
                        b.number,
                        b.depth
                    );
                }
            }
            assert!(after.len() + 1 >= before.len());
        }
        // Always moving at cruising speed.
        let a = endless(1000.0);
        let b = endless(1000.0 + 1.0 / 30.0);
        let pos = |s: FlightState| s.wall as f32 * LAYER_GAP + s.travel;
        assert!(((pos(b) - pos(a)) * 30.0 - cruise_speed()).abs() < 0.01);
    }

    #[test]
    fn the_camera_moves_smoothly_forward() {
        // One whole cycle of the timeline proper.
        let at = |t: f32| at(t - (FLAT - FIRST_FLAT), crate::lift::QUICK);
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
