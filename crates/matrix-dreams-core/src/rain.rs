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
}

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
    /// Seconds since the glyph changed from `before` to `now` (large when
    /// it has not changed for a long while), for afterglow.
    pub since: f32,
}

/// `since` for a glyph that has held for longer than any afterglow lasts.
pub const LONG_AGO: f32 = 1000.0;

/// In 1999's synchronized changes, how many ticks back [`Rain::glyph`]
/// looks for a cell's last change: as far as an afterglow shows (three
/// time constants: rain.wgsl eases the ghost out between two and three,
/// lighter than the 0.7 % tail of five and no different to see), so an
/// old glyph's ghost fades out rather than vanishing at the next tick;
/// with no afterglow, only the current tick.
/// The renderer passes the same number to the shader (`crt1.z`).
pub fn afterglow_reach(preset: &Preset) -> u32 {
    match (preset.change, preset.crt) {
        (Change::Synchronized { tick_hz, .. }, Some(crt)) if crt.afterglow > 0.0 => {
            (3.0 * crt.afterglow * tick_hz).ceil() as u32
        }
        _ => 0,
    }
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

    /// The column's wave phase at row `r`: it grows with time and falls
    /// down the column; whole numbers are drop boundaries.
    pub fn phase(&self, c: i32, r: i32, t: f32) -> f32 {
        let p = &self.preset;
        let offset = self.h(salt::COLUMN_OFFSET, c as u32, 0, 0) * 100.0;
        let column_time = offset + t * p.fall_speed * self.column_speed(c);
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

    /// Seconds since the head of the drop now lighting cell `(c, r)`
    /// passed it, and whether that drop has a head at all (in 1999 most do
    /// not). The wave falls linearly behind the head, so the age is the
    /// wave's drop over the column's rate (wobble ignored: it stretches
    /// drops by tens of percent, invisible in a glow that fades in a tenth
    /// of a second).
    pub fn since_head(&self, c: i32, r: i32, t: f32) -> (f32, bool) {
        let p = &self.preset;
        let (wave, drop) = self.wave(c, r, t);
        let has_head = wave > 0.0 && self.h(salt::HEAD, c as u32, drop as u32, 0) < p.head_share;
        let age = (1.0 - wave) * p.drop_length / (p.fall_speed * self.column_speed(c));
        (age, has_head)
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
                    since: (x - x.floor()) / rate,
                }
            }
            Change::Random { rate } => {
                let x = t * rate + self.h(salt::GLYPH_PHASE, cu, ru, 0);
                let n = x.floor() as u32;
                Glyph {
                    now: pick(n),
                    before: pick(n.wrapping_sub(1)),
                    blend: 0.0,
                    since: (x - x.floor()) / rate,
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
                let block_ticks = busy_ticks.max(1);
                // Whether the cell is busy in a block of ticks.
                let busy_in = |block: u32| self.h(salt::BUSY, cu, ru, block) < busy_share;
                let calm = calm_ticks.max(1);
                let lag = hash(self.seed, salt::GLYPH_PHASE, cu, ru, 0) % calm;
                // The draw number at tick k: every tick when busy, else
                // every `calm` ticks at the cell's own offset (`calm_draw`
                // = (k + lag) / calm).
                let draw = |k: u32, busy: bool, calm_draw: u32| {
                    if busy {
                        k.wrapping_mul(2).wrapping_add(1)
                    } else {
                        calm_draw * 2
                    }
                };
                // The last visible change (a new draw may pick the same
                // glyph): at this tick, or as far back as an afterglow
                // still shows (`afterglow_reach`). Stepping back counts
                // the block and the calm draw down instead of dividing,
                // hashes busy-or-calm once a block and a glyph only where
                // the draw changes: a calm cell's step is a few additions.
                let reach = afterglow_reach(p);
                let (mut block, mut in_block) = (tick / block_ticks, tick % block_ticks);
                let (mut calm_draw, mut in_calm) = ((tick + lag) / calm, (tick + lag) % calm);
                let mut busy = busy_in(block);
                let now_draw = draw(tick, busy, calm_draw);
                let now = pick(now_draw);
                let mut at = tick;
                let mut later_draw = now_draw;
                let mut before = now;
                while at > 0 {
                    let k = at - 1;
                    if in_block == 0 {
                        block -= 1;
                        in_block = block_ticks - 1;
                        busy = busy_in(block);
                    } else {
                        in_block -= 1;
                    }
                    if in_calm == 0 {
                        calm_draw -= 1;
                        in_calm = calm - 1;
                    } else {
                        in_calm -= 1;
                    }
                    let d = draw(k, busy, calm_draw);
                    let g = if d == later_draw { now } else { pick(d) };
                    if g != now || tick - at >= reach {
                        before = g;
                        break;
                    }
                    at -= 1;
                    later_draw = d;
                }
                let changed = at > 0 && now != before;
                let since = since + (tick - at) as f32 / tick_hz;
                Glyph {
                    now,
                    before,
                    blend: if changed && at == tick && since < blend {
                        0.5
                    } else {
                        0.0
                    },
                    since: if changed { since } else { LONG_AGO },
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

    #[test]
    fn a_changed_glyphs_ghost_fades_on_past_the_next_tick() {
        use crate::film::{Film, Look};
        let operator = Film::One.preset_in(Look::Operator);
        let Change::Synchronized { tick_hz, .. } = operator.change else {
            panic!("1999 changes on ticks");
        };
        let tick = 1.0 / tick_hz;
        let tau = operator.crt.expect("a CRT").afterglow;
        let plain = Rain::new(Film::One.preset(), 7);
        let rain = Rain::new(operator, 7);
        let mut seen = 0;
        for c in 0..120 {
            for r in 0..40 {
                for k in 20..60u32 {
                    // Just before tick k + 1, and just after it.
                    let t0 = (k as f32 + 0.98) * tick;
                    let t1 = (k as f32 + 1.02) * tick;
                    let (a, b) = (rain.glyph(c, r, t0), rain.glyph(c, r, t1));
                    // Changed at tick k, not at k + 1: the ghost carries on.
                    if a.since < tick && a.now == b.now {
                        seen += 1;
                        assert_eq!(b.before, a.before, "{c},{r} at {k}");
                        assert!(
                            (b.since - a.since - 0.04 * tick).abs() < 1e-3,
                            "{a:?} -> {b:?}"
                        );
                        // Without an afterglow nothing is looked up: as before.
                        assert_eq!(plain.glyph(c, r, t1).since, LONG_AGO);
                    }
                    // Never looked back further than the afterglow's reach.
                    let reach = afterglow_reach(&rain.preset) as f32 * tick;
                    assert!(b.since == LONG_AGO || b.since < reach + tick, "{b:?}");
                    assert!(reach >= 3.0 * tau);
                }
            }
        }
        assert!(seen > 20, "only {seen} changes seen");
    }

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
            ("TITLE_BANDS", crate::title::BANDS as u32),
        ] {
            assert_eq!(wgsl_const(rain, name), f64::from(value), "{name}");
        }
        assert_eq!(wgsl_const(rain, "LONG_AGO"), f64::from(LONG_AGO));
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
    fn the_head_glow_fades_up_the_trail() {
        // Behind a head, the time since it passed grows by one row's time
        // per row: afterglow fades smoothly over several cells.
        let rain = rain(Film::Two);
        let c = 3;
        let head = heads(&rain, c, 10.0, 1000)[1];
        let speed = 100.0 * rain.preset.fall_speed * rain.column_speed(c);
        let ages: Vec<f32> = (0..6)
            .map(|k| rain.since_head(c, head - k, 10.0).0)
            .collect();
        assert!(ages[0] < 1.0 / speed, "{ages:?}");
        for pair in ages.windows(2) {
            let step = pair[1] - pair[0];
            assert!(step > 0.3 / speed && step < 3.0 / speed, "{ages:?}");
        }
        assert!(rain.since_head(c, head, 10.0).1);
    }

    #[test]
    fn glyph_ages() {
        let rain = rain(Film::Two);
        let g0 = rain.glyph(5, 5, 3.0);
        let g1 = rain.glyph(5, 5, 3.0 + 0.01);
        if g0.now == g1.now {
            assert!((g1.since - g0.since - 0.01).abs() < 1e-3);
        }
        assert_eq!((g0.before + 1) % 57, g0.now);
        assert!(g0.since >= 0.0 && g0.since < 1.0 / 1.8 + 1e-3);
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
