//! The rain, as pure functions of a cell `(column, row)` and the time.
//!
//! The glyphs never move. Each column carries a sawtooth wave of
//! brightness that slides down it (Rezmason's model): bright at the bottom
//! of each tooth, the head, fading linearly upward, then cut off. Drops in
//! one column move rigidly together at the column's speed, so they never
//! collide. Glyphs change in place on their own clock.
//!
//! Rows count **down** the screen, columns to the right, both in the
//! world's grid (see [`crate::world`]), so every screen of a desktop
//! samples the same rain. `shaders/rain.wgsl` in `matrix-dreams-gpu` is a
//! line-for-line copy of these functions: integer hashes and `f32` maths,
//! so the CPU and the GPU agree and tests here describe what is drawn.

use crate::film::{Change, Preset};

/// `√2` and `√5`, the incommensurable wobble frequencies.
const SQRT_2: f32 = std::f32::consts::SQRT_2;
const SQRT_5: f32 = 2.236_068;

/// Hash salts, one per use, so draws for different purposes differ.
mod salt {
    pub const COLUMN_OFFSET: u32 = 1;
    pub const COLUMN_SPEED: u32 = 2;
    pub const HEAD: u32 = 3;
    pub const GAP: u32 = 4;
    pub const GLYPH_PHASE: u32 = 5;
    pub const GLYPH_START: u32 = 6;
    pub const GLYPH_PICK: u32 = 7;
    pub const BUSY: u32 = 8;
    pub const GLYPH_RARE: u32 = 9;
    pub const STAMMER: u32 = 10;
}

/// 1999's stammer (`Preset::stammer`): every so often every head stops for
/// one film frame, all at once, and falls a row behind. Measured on the
/// film's opening rain (0:31.7-0:34.4, 24 fps): about every 0.4 s (0.17 to
/// 0.8 s apart), mostly one frame. One stammer in each slot of this many
/// seconds, at its own moment in the slot.
pub const STAMMER_SLOT: f32 = 0.4;
/// How long the rain's fall holds at a stammer: one film frame.
pub const STAMMER_HOLD: f32 = 1.0 / 24.0;

/// A 32-bit integer mix with good avalanche (Chris Wellons' lowbias32).
pub fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Hash three integers under a seed and a salt.
pub fn hash(seed: u32, salt: u32, a: u32, b: u32, c: u32) -> u32 {
    mix(mix(mix(mix(seed.wrapping_add(salt.wrapping_mul(0x9e37_79b9))) ^ a) ^ b) ^ c)
}

/// A hash as a number in `[0, 1)` (24 bits, exact in `f32`).
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// Rezmason's wobble: varies the length and spacing of drops (not their
/// speed, since it acts on the combined space-time phase).
pub fn wobble(x: f32) -> f32 {
    x + 0.3 * (SQRT_2 * x).sin() + 0.2 * (SQRT_5 * x).sin()
}

/// What a cell shows at one moment, before glyph shapes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// The wave, 1 at a drop's bottom cell falling to 0 at its top; 0 in
    /// a dark (deletion) drop.
    pub wave: f32,
    /// Displayed brightness, before the palette (0 = unlit).
    pub brightness: f32,
    /// Whether this is a drop's white head.
    pub head: bool,
}

/// Which glyph a cell shows: `now`, and while a change is blending,
/// `before` with weight `blend`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// The glyph index in the atlas.
    pub now: u32,
    /// The glyph before the last change.
    pub before: u32,
    /// Weight of `before`: 0, or 0.5 on the frame of a 1999 change.
    pub blend: f32,
}

/// The rain of one preset under one seed.
#[derive(Debug, Clone)]
pub struct Rain {
    /// The world's seed: every screen of a desktop uses the same one.
    pub seed: u32,
    /// The look.
    pub preset: Preset,
}

impl Rain {
    /// The rain for `preset` under `seed`.
    pub fn new(preset: Preset, seed: u32) -> Rain {
        Rain { seed, preset }
    }

    fn h(&self, salt: u32, a: u32, b: u32, c: u32) -> f32 {
        unit(hash(self.seed, salt, a, b, c))
    }

    /// Column `c`'s speed factor, `speed_min` to 1.
    pub fn column_speed(&self, c: i32) -> f32 {
        let min = self.preset.speed_min;
        min + (1.0 - min) * self.h(salt::COLUMN_SPEED, c as u32, 0, 0)
    }

    /// The clock the rain falls by at `t`: `t` itself, or with 1999's
    /// stammer, `t` less every hold so far (the glyphs keep their own
    /// clock). Every column holds together, so the strings stay as they
    /// are relative to each other; the film shows it in the heads, which
    /// stop all at once.
    pub fn fall_time(&self, t: f32) -> f32 {
        if !self.preset.stammer {
            return t;
        }
        let k = (t / STAMMER_SLOT).floor();
        let at = k * STAMMER_SLOT
            + self.h(salt::STAMMER, k as u32, 0, 0) * (STAMMER_SLOT - STAMMER_HOLD);
        t - k * STAMMER_HOLD - (t - at).clamp(0.0, STAMMER_HOLD)
    }

    /// The column's wave phase at row `r`: it grows with time and falls
    /// down the column; whole numbers are drop boundaries.
    pub fn phase(&self, c: i32, r: i32, t: f32) -> f32 {
        let p = &self.preset;
        let offset = self.h(salt::COLUMN_OFFSET, c as u32, 0, 0) * 100.0;
        let column_time = offset + self.fall_time(t) * p.fall_speed * self.column_speed(c);
        wobble((column_time - 0.01 * r as f32) / p.drop_length)
    }

    /// The wave at `(c, r)`: `(wave, drop)`, where `drop` numbers the
    /// drops of the column and `wave` is 0 in a dark one.
    pub fn wave(&self, c: i32, r: i32, t: f32) -> (f32, i32) {
        let u = self.phase(c, r, t);
        let drop = u.floor() as i32;
        let dark = self.h(salt::GAP, c as u32, drop as u32, 0) < self.preset.gap_share;
        let wave = if dark { 0.0 } else { 1.0 - u.fract_positive() };
        (wave, drop)
    }

    /// What cell `(c, r)` shows at time `t`.
    pub fn cell(&self, c: i32, r: i32, t: f32) -> Cell {
        let p = &self.preset;
        let (wave, drop) = self.wave(c, r, t);
        let (below, _) = self.wave(c, r + 1, t);
        let bottom = wave > below;
        let head = bottom && self.h(salt::HEAD, c as u32, drop as u32, 0) < p.head_share;
        let mut brightness = wave * p.base_contrast + p.base_brightness;
        if let Some(flat) = p.flat
            && brightness > 0.0
            && !head
        {
            brightness = flat;
        }
        Cell {
            wave,
            brightness: brightness.max(0.0),
            head,
        }
    }

    /// The glyph cell `(c, r)` shows at time `t`.
    pub fn glyph(&self, c: i32, r: i32, t: f32) -> Glyph {
        let count = self.preset.glyphs.count();
        let (cu, ru) = (c as u32, r as u32);
        let p = &self.preset;
        // Mostly the common glyphs (the first `glyph_common` of the atlas);
        // `glyph_rare` of the picks range over the whole set.
        let pick = |n: u32| {
            let rare = self.h(salt::GLYPH_RARE, cu, ru, n) < p.glyph_rare;
            let range = if rare {
                count
            } else {
                p.glyph_common.clamp(1, count)
            };
            hash(self.seed, salt::GLYPH_PICK, cu, ru, n) % range
        };
        match self.preset.change {
            Change::Cycle { rate } => {
                let x = t * rate + self.h(salt::GLYPH_PHASE, cu, ru, 0);
                let n = x.floor() as u32;
                let start = hash(self.seed, salt::GLYPH_START, cu, ru, 0);
                Glyph {
                    now: start.wrapping_add(n) % count,
                    before: start.wrapping_add(n).wrapping_sub(1) % count,
                    blend: 0.0,
                }
            }
            Change::Random { rate } => {
                let x = t * rate + self.h(salt::GLYPH_PHASE, cu, ru, 0);
                let n = x.floor() as u32;
                Glyph {
                    now: pick(n),
                    before: pick(n.wrapping_sub(1)),
                    blend: 0.0,
                }
            }
            Change::Synchronized {
                tick_hz,
                busy_share,
                busy_ticks,
                calm_ticks,
                blend,
            } => {
                let tick = (t * tick_hz).floor().max(0.0) as u32;
                let since = t - tick as f32 / tick_hz;
                let busy_at =
                    |k: u32| self.h(salt::BUSY, cu, ru, k / busy_ticks.max(1)) < busy_share;
                let calm = calm_ticks.max(1);
                let lag = hash(self.seed, salt::GLYPH_PHASE, cu, ru, 0) % calm;
                // The draw number at tick k: every tick when busy, else
                // every `calm` ticks at the cell's own offset.
                let draw = |k: u32| {
                    if busy_at(k) {
                        k.wrapping_mul(2).wrapping_add(1)
                    } else {
                        (k + lag) / calm * 2
                    }
                };
                // The glyph at the tick before (a new draw may pick the
                // same one): a calm cell's draw is mostly unchanged, and
                // the same draw is the same glyph, with nothing to hash.
                let now_draw = draw(tick);
                let before_draw = draw(tick.saturating_sub(1));
                let now = pick(now_draw);
                let before = if before_draw == now_draw {
                    now
                } else {
                    pick(before_draw)
                };
                let changed = tick > 0 && now != before;
                Glyph {
                    now,
                    before,
                    blend: if changed && since < blend { 0.5 } else { 0.0 },
                }
            }
        }
    }
}

/// `fract` that is never negative (WGSL's `fract` is `x - floor(x)`).
trait FractPositive {
    fn fract_positive(self) -> f32;
}

impl FractPositive for f32 {
    fn fract_positive(self) -> f32 {
        self - self.floor()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of `const NAME: type = value;` in WGSL `source`.
    fn wgsl_const(source: &str, name: &str) -> f64 {
        let line = source
            .lines()
            .find(|l| l.trim_start().starts_with(&format!("const {name}:")))
            .unwrap_or_else(|| panic!("no const {name} in the shader"));
        let value = line
            .split('=')
            .nth(1)
            .expect("a value")
            .split(';')
            .next()
            .expect("a value");
        value
            .trim()
            .trim_end_matches('u')
            .parse()
            .expect("a number")
    }

    /// The constants rain.wgsl and trace.wgsl repeat by hand: each must
    /// equal its Rust original (the shaders cannot import them).
    #[test]
    fn the_shaders_mirror_the_constants() {
        let rain = include_str!("../../matrix-dreams-gpu/src/shaders/rain.wgsl");
        let trace = include_str!("../../matrix-dreams-gpu/src/shaders/trace.wgsl");
        for (name, value) in [
            ("SALT_COLUMN_OFFSET", salt::COLUMN_OFFSET),
            ("SALT_COLUMN_SPEED", salt::COLUMN_SPEED),
            ("SALT_HEAD", salt::HEAD),
            ("SALT_GAP", salt::GAP),
            ("SALT_GLYPH_PHASE", salt::GLYPH_PHASE),
            ("SALT_GLYPH_START", salt::GLYPH_START),
            ("SALT_GLYPH_PICK", salt::GLYPH_PICK),
            ("SALT_BUSY", salt::BUSY),
            ("SALT_GLYPH_RARE", salt::GLYPH_RARE),
            ("SALT_STAMMER", salt::STAMMER),
            ("TITLE_BANDS", crate::title::BANDS as u32),
        ] {
            assert_eq!(wgsl_const(rain, name), f64::from(value), "{name}");
        }
        assert_eq!(wgsl_const(rain, "STAMMER_SLOT") as f32, STAMMER_SLOT);
        assert_eq!(wgsl_const(rain, "STAMMER_HOLD") as f32, STAMMER_HOLD);
        assert_eq!(
            wgsl_const(rain, "CORRIDOR_SPEED") as f32,
            crate::figure::EYE_SPEED,
            "the figure walks with the corridor's eye"
        );
        assert_eq!(
            wgsl_const(trace, "REVEAL_SOFT") as f32,
            crate::trace::REVEAL_SOFT
        );
        // Array sizes in the uniform block.
        let layers = format!("array<vec4<f32>, {}>", crate::flight::VISIBLE_LAYERS);
        assert!(
            rain.contains(&format!("layer_f: {layers}")),
            "layer_f holds VISIBLE_LAYERS"
        );
        let layers_u = format!("array<vec4<u32>, {}>", crate::flight::VISIBLE_LAYERS);
        assert!(
            rain.contains(&format!("layer_u: {layers_u}")),
            "layer_u holds VISIBLE_LAYERS"
        );
        let bands = format!("title_bands: array<vec4<f32>, {}>", crate::title::BANDS);
        assert!(rain.contains(&bands), "title_bands holds title::BANDS");
    }
    use crate::film::Film;

    fn rain(film: Film) -> Rain {
        Rain::new(film.preset(), 7)
    }

    /// Rows of the heads in column `c` between rows 0 and `rows`.
    fn heads(rain: &Rain, c: i32, t: f32, rows: i32) -> Vec<i32> {
        (0..rows)
            .filter(|&r| {
                let (w, _) = rain.wave(c, r, t);
                let (below, _) = rain.wave(c, r + 1, t);
                w > below && w > 0.0
            })
            .collect()
    }

    #[test]
    fn in_1999_every_head_stops_at_once_now_and_then() {
        use crate::film::Look;
        let one = Rain::new(Film::One.preset_in(Look::Rain), 7);
        assert!(one.preset.stammer);
        // The fall clock never runs back and loses one film frame a slot.
        let mut last = one.fall_time(0.0);
        let mut held = Vec::new();
        let dt = 0.001;
        let mut was = false;
        for i in 1..20_000 {
            let t = i as f32 * dt;
            let now = one.fall_time(t);
            assert!(now >= last - 1e-5, "{t}");
            let holding = now - last < dt * 0.5;
            if holding && !was {
                held.push(t);
            }
            was = holding;
            last = now;
        }
        let slots = (20.0 / STAMMER_SLOT) as usize;
        assert!(
            held.len().abs_diff(slots) <= 1,
            "{} stammers in {slots} slots",
            held.len()
        );
        let lost = 20.0 - one.fall_time(20.0);
        assert!((lost - slots as f32 * STAMMER_HOLD).abs() < 0.01, "{lost}");
        // During a hold every column's wave stands still, all at once.
        let t = held[3] + STAMMER_HOLD * 0.3;
        for c in 0..40 {
            assert_eq!(
                one.phase(c, 10, t),
                one.phase(c, 10, t + STAMMER_HOLD * 0.5)
            );
        }
        // Between stammers the rain falls as without.
        let gap = (held[3] + held[4]) / 2.0;
        assert!(one.phase(5, 10, gap + 0.01) > one.phase(5, 10, gap));
        // Only film 1's flat rain.
        for (film, look) in [
            (Film::One, Look::Trace),
            (Film::Two, Look::Rain),
            (Film::One, Look::Flight),
            (Film::Four, Look::Rain),
        ] {
            assert!(!film.preset_in(look).stammer, "{film:?} {look:?}");
        }
        let two = Rain::new(Film::Two.preset_in(Look::Rain), 7);
        assert_eq!(two.fall_time(12.34), 12.34);
    }

    #[test]
    fn hashes_are_stable() {
        // The shader must produce the same numbers: pin a few.
        assert_eq!(mix(0), 0);
        assert_eq!(mix(1), 0x6889_90c0);
        assert_eq!(hash(7, 1, 2, 3, 4), hash(7, 1, 2, 3, 4));
        assert_ne!(hash(7, 1, 2, 3, 4), hash(8, 1, 2, 3, 4));
        let u = unit(u32::MAX);
        assert!(u < 1.0 && u > 0.999);
    }

    #[test]
    fn drops_fall_at_the_column_speed_and_keep_their_spacing() {
        let rain = rain(Film::Two);
        for c in 0..20 {
            let speed = 100.0 * rain.preset.fall_speed * rain.column_speed(c);
            // As measured on 2's opening rain: about 19 to 34 cells/s.
            assert!((19.0..=34.0).contains(&speed), "{speed}");
            let a = heads(&rain, c, 50.0, 2000);
            let dt = 1.0;
            let b = heads(&rain, c, 50.0 + dt, 2000);
            assert!(a.len() > 3, "column {c}: {a:?}");
            // Every head has moved down by speed·dt (±1 row of rounding);
            // the gaps between heads are unchanged (rigid motion).
            let moved = (speed * dt).round() as i32;
            for (&r0, &r1) in a
                .iter()
                .zip(b.iter().skip_while(|&&r| r < a[0] + moved - 1))
            {
                assert!(
                    (r1 - r0 - moved).abs() <= 1,
                    "column {c}: {r0} → {r1}, {moved}"
                );
            }
        }
    }

    #[test]
    fn trail_fades_upward_from_the_head_then_cuts_off() {
        let rain = rain(Film::Two);
        let c = 3;
        let hs = heads(&rain, c, 10.0, 1000);
        let head = hs[1];
        let at = |r| rain.cell(c, r, 10.0);
        assert!(at(head).head);
        assert!(at(head).brightness > at(head - 5).brightness);
        assert!(at(head - 5).brightness > at(head - 10).brightness);
        // The visible part of a trail averages about 41 cells (wave > 0.455).
        let lit: usize = (0..20_000).filter(|&r| at(r).brightness > 0.0).count();
        let drops = heads(&rain, c, 10.0, 20_000).len();
        let average = lit as f32 / drops as f32;
        assert!((25.0..60.0).contains(&average), "{average}");
    }

    #[test]
    fn heads_and_gaps_in_1999() {
        let one = rain(Film::One);
        let (mut bottoms, mut white) = (0, 0);
        for c in 0..200 {
            for r in 0..400 {
                let cell = one.cell(c, r, 5.0);
                let (w, _) = one.wave(c, r, 5.0);
                let (below, _) = one.wave(c, r + 1, 5.0);
                if w > below && w > 0.0 {
                    bottoms += 1;
                    white += usize::from(cell.head);
                }
                // Flat: lit cells other than heads all have one brightness.
                if !cell.head && cell.brightness > 0.0 {
                    assert_eq!(cell.brightness, 0.55);
                }
            }
        }
        let share = white as f32 / bottoms as f32;
        assert!((0.15..0.25).contains(&share), "{share}");
        // In 2 every drop has its head.
        let two = rain(Film::Two);
        let c = 11;
        for r in heads(&two, c, 5.0, 1000) {
            assert!(two.cell(c, r, 5.0).head);
        }
    }

    #[test]
    fn glyphs_step_through_the_cycle_in_2() {
        let rain = rain(Film::Two);
        let mut steps = 0;
        let mut last = rain.glyph(4, 9, 0.0).now;
        for i in 1..6000 {
            let g = rain.glyph(4, 9, i as f32 * 0.001);
            if g.now != last {
                assert_eq!(g.now, (last + 1) % 57);
                steps += 1;
                last = g.now;
            }
        }
        // About 1.8 changes per second.
        assert!((9..=12).contains(&steps), "{steps}");
    }

    #[test]
    fn glyphs_change_together_in_1999() {
        let rain = rain(Film::One);
        let Change::Synchronized { tick_hz, .. } = rain.preset.change else {
            panic!("1999 changes in sync");
        };
        let (mut changes, mut blends) = (0, 0);
        for k in 1..200u32 {
            let tick = k as f32 / tick_hz;
            for c in 0..40 {
                for r in 0..40 {
                    // Within a tick nothing changes.
                    let early = rain.glyph(c, r, tick + 0.001).now;
                    let late = rain.glyph(c, r, tick + 0.9 / tick_hz).now;
                    assert_eq!(early, late);
                    let before = rain.glyph(c, r, tick - 0.001).now;
                    if early != before {
                        changes += 1;
                        blends += usize::from(rain.glyph(c, r, tick + 0.001).blend > 0.0);
                    }
                }
            }
        }
        // Mostly still, with some change on every tick; every change
        // shows both glyphs for its first frame.
        let per_tick = changes as f32 / 199.0 / 1600.0;
        assert!((0.02..0.2).contains(&per_tick), "{per_tick}");
        assert_eq!(changes, blends);
    }

    #[test]
    fn the_glyph_before_is_the_cycles_previous() {
        let rain = rain(Film::Two);
        let g = rain.glyph(5, 5, 3.0);
        assert_eq!((g.before + 1) % 57, g.now);
        assert_eq!(g.blend, 0.0);
    }

    #[test]
    fn glyphs_in_4_are_mostly_the_common_ones() {
        let rain = rain(Film::Four);
        let common = rain.preset.glyph_common;
        let mut seen = std::collections::HashSet::new();
        let mut rare = 0;
        for c in 0..200 {
            for r in 0..200 {
                let g = rain.glyph(c, r, 3.0).now;
                seen.insert(g);
                rare += usize::from(g >= common);
            }
        }
        // Every glyph appears, the new script-inspired ones rarely.
        assert_eq!(seen.len(), 135);
        let share = rare as f32 / 40_000.0;
        assert!((0.02..0.05).contains(&share), "{share}");
    }
}
