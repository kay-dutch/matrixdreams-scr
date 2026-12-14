//! Effects on the rain, now and then: expanding squares of bright glyphs
//! (seen on 1's operator screens; Rezmason's "box" ripple), a sweep of
//! light across the desk, and interference. Each is placed on the whole
//! desktop, not one screen: a ripple started on one monitor spreads across
//! the others, the sweep runs from the first screen to the last.
//!
//! The schedule is a pure function of the seed and the time (slots of
//! [`SLOT`] seconds, each with one effect at a random moment, or none), so
//! every screen of a desktop shows the same effect at the same moment and
//! nothing is stored. The shader (`rain.wgsl`, `effect`) draws them; the
//! numbers here are shared with it through the frame's uniforms.

use serde::{Deserialize, Serialize};

use crate::rain::{hash, unit};

/// Seconds per slot at the normal frequency: at most one effect in each.
pub const SLOT: f32 = 20.0;
/// Share of slots with an effect.
pub const CHANCE: f32 = 0.7;
/// Seconds before the first slot: the first effect comes early.
pub const FIRST: f32 = 6.0;

/// How often effects come (a setting): the length of a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Frequency {
    /// About one a minute and a half.
    Rare,
    /// About one every half minute.
    #[default]
    Normal,
    /// About one every quarter minute.
    Often,
}

/// The frequencies in dialog order.
pub const FREQUENCIES: [Frequency; 3] = [Frequency::Rare, Frequency::Normal, Frequency::Often];

impl Frequency {
    /// Seconds per slot (each holds an effect [`CHANCE`] of the time).
    /// Never shorter than the longest effect.
    pub fn slot(self) -> f32 {
        match self {
            Frequency::Rare => 60.0,
            Frequency::Normal => SLOT,
            Frequency::Often => 10.0,
        }
    }

    /// What the settings dialogs call it.
    pub fn name(self) -> &'static str {
        match self {
            Frequency::Rare => "Rarely",
            Frequency::Normal => "Now and then",
            Frequency::Often => "Often",
        }
    }
}

/// The kinds of effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// An expanding square of bright glyphs, as on 1's operator screens
    /// (Rezmason's "box" ripple).
    Squares = 1,
    // 2 was thunder (Rezmason's "nightmare" flashes): removed, not in the
    // films; the other numbers stay as they were.
    /// A band of light runs across the whole desk.
    Sweep = 3,
    /// Interference, like an analog TV's: a few horizontal bars of glow
    /// (the glow only, the glyphs stay sharp) drift up and down across the
    /// whole desk and fade, a prelude to trouble.
    Interference = 4,
    /// The rain renews: a fresh rain (another seed) falls in over the old
    /// one, column by column, as the showcase's changes and the start do.
    /// The flat looks only (`Preset::renew`); drawn by the renderer as two
    /// layers, not by the rain shader.
    Renew = 5,
}

/// Every kind, for looking one up by number. (Rezmason's circles and
/// thunder are left out: they are not in the films.)
pub const KINDS: [Kind; 4] = [Kind::Squares, Kind::Sweep, Kind::Interference, Kind::Renew];

/// The kinds a look picks from: all of them where the rain may renew,
/// else all but [`Kind::Renew`].
fn pickable(renew: bool) -> &'static [Kind] {
    if renew { &KINDS } else { &KINDS[..3] }
}

impl Kind {
    /// How long it lasts, seconds.
    pub fn duration(self) -> f32 {
        match self {
            // Slower than Rezmason's: calm.
            Kind::Squares => 8.0,
            Kind::Sweep => 5.0,
            Kind::Interference => 6.5,
            Kind::Renew => crate::FALL_IN,
        }
    }
}

/// One effect under way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    /// What it is.
    pub kind: Kind,
    /// Seconds since it began.
    pub age: f32,
    /// Where on the desk it starts, as shares (0..1) of the desk's width
    /// and height.
    pub at: [f32; 2],
    /// Left to right (1) or right to left (-1), for the sweep.
    pub dir: f32,
}

mod salt {
    pub const HAS: u32 = 401;
    pub const WHEN: u32 = 402;
    pub const KIND: u32 = 403;
    pub const AT_X: u32 = 404;
    pub const AT_Y: u32 = 405;
    pub const DIR: u32 = 406;
    pub const RENEW: u32 = 407;
}

/// Seconds per slot: `every`, or just over the duration of the one kind
/// being tried, so it comes back to back.
fn slot(only: Option<Kind>, every: f32) -> f32 {
    only.map_or(every, |k| k.duration() + 2.0)
}

/// The effect in slot `k`, if any: kind and start time.
fn planned(seed: u32, k: u32, only: Option<Kind>, every: f32, renew: bool) -> Option<(Kind, f32)> {
    let h = |s: u32| unit(hash(seed, s, k, 0, 0));
    if only.is_none() && h(salt::HAS) >= CHANCE {
        return None;
    }
    // Forcing a renewal in a look that does not renew: nothing.
    if only == Some(Kind::Renew) && !renew {
        return None;
    }
    let kinds = pickable(renew);
    let kind =
        only.unwrap_or(kinds[(hash(seed, salt::KIND, k, 0, 0) % kinds.len() as u32) as usize]);
    // Anywhere in the slot that leaves room to finish.
    let slot = slot(only, every);
    let start = FIRST + k as f32 * slot + h(salt::WHEN) * (slot - kind.duration()).max(0.0);
    Some((kind, start))
}

/// The effect under way at `t`, if any, with slots of `every` seconds (see
/// [`Frequency::slot`]); `only` forces every slot to hold one of that kind
/// (for trying them); `renew`: whether the rain may renew in this look.
pub fn at(seed: u32, t: f32, only: Option<Kind>, every: f32, renew: bool) -> Option<Effect> {
    if t < FIRST {
        return None;
    }
    let k = ((t - FIRST) / slot(only, every)).floor() as u32;
    let (kind, start) = planned(seed, k, only, every, renew)?;
    let age = t - start;
    if age < 0.0 || age >= kind.duration() {
        return None;
    }
    let h = |s: u32| unit(hash(seed, s, k, 0, 0));
    Some(Effect {
        kind,
        age,
        // Squares grow from anywhere on the desk (random
        // places, not only the middle), spreading to the other screens;
        // the others start anywhere not too near an edge.
        at: if kind == Kind::Squares {
            [0.1 + 0.8 * h(salt::AT_X), 0.1 + 0.8 * h(salt::AT_Y)]
        } else {
            [0.15 + 0.7 * h(salt::AT_X), 0.2 + 0.6 * h(salt::AT_Y)]
        },
        dir: if h(salt::DIR) < 0.5 { 1.0 } else { -1.0 },
    })
}

/// Where the rain's renewals stand at `t` (see [`Kind::Renew`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Renewal {
    /// Renewals finished: the rain shows [`renewed_seed`] of this many.
    pub done: u32,
    /// One under way: how far, 0 to 1 (the next rain falls in over the
    /// current one).
    pub progress: Option<f32>,
}

/// The renewals by `t` under the same schedule as [`at`] (with `renew`
/// on): every slot up to `t` looked at, so it costs a few hashes per slot
/// gone by (a slot is 10 s or more).
pub fn renewal(seed: u32, t: f32, only: Option<Kind>, every: f32) -> Renewal {
    let mut done = 0;
    if t < FIRST {
        return Renewal {
            done,
            progress: None,
        };
    }
    let current = ((t - FIRST) / slot(only, every)).floor() as u32;
    for k in 0..=current {
        if let Some((Kind::Renew, start)) = planned(seed, k, only, every, true) {
            let age = t - start;
            if age >= Kind::Renew.duration() {
                done += 1;
            } else if age >= 0.0 {
                return Renewal {
                    done,
                    progress: Some(age / Kind::Renew.duration()),
                };
            }
        }
    }
    Renewal {
        done,
        progress: None,
    }
}

/// The rain's seed after `n` renewals of the world's `seed` (`seed` itself
/// for none).
pub fn renewed_seed(seed: u32, n: u32) -> u32 {
    if n == 0 {
        seed
    } else {
        hash(seed, salt::RENEW, n, 0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_come_now_and_then_and_never_overlap() {
        let seed = 11;
        let (mut busy, mut kinds) = (0u32, std::collections::HashSet::new());
        let mut last: Option<Effect> = None;
        let steps = 20_000;
        for i in 0..steps {
            let t = i as f32 * 0.1;
            let e = at(seed, t, None, SLOT, false);
            if let Some(e) = e {
                busy += 1;
                kinds.insert(e.kind as u32);
                assert!(e.age >= 0.0 && e.age < e.kind.duration());
                if let Some(l) = last {
                    // The same effect, a moment older; or a new one.
                    assert!(e.kind != l.kind || e.age > l.age || e.age < 0.2);
                }
            }
            last = e;
        }
        assert_eq!(kinds.len(), KINDS.len() - 1, "every kind but Renew");
        // Roughly CHANCE × mean duration / SLOT of the time.
        let share = busy as f32 / steps as f32;
        assert!((0.12..0.35).contains(&share), "{share}");
        assert!(at(seed, FIRST - 0.1, None, SLOT, false).is_none());
    }

    #[test]
    fn the_rain_renews_now_and_then_and_hands_over_seamlessly() {
        let seed = 21;
        let mut last = renewal(seed, 0.0, None, SLOT);
        assert_eq!(
            last,
            Renewal {
                done: 0,
                progress: None
            }
        );
        let mut renewals = 0;
        for i in 0..72_000 {
            let t = i as f32 * 0.1;
            let now = renewal(seed, t, None, SLOT);
            // The schedule and the renewals agree: Renew is under way
            // exactly while a renewal is.
            let e = at(seed, t, None, SLOT, true);
            assert_eq!(
                e.is_some_and(|e| e.kind == Kind::Renew),
                now.progress.is_some(),
                "{t}"
            );
            match (last.progress, now.progress) {
                // Under way: only forward.
                (Some(a), Some(b)) => {
                    assert_eq!(now.done, last.done);
                    assert!(b > a);
                }
                // Just ended: the next rain, now whole, is the rain.
                (Some(a), None) => {
                    assert!(a > 0.97, "{a}");
                    assert_eq!(now.done, last.done + 1);
                    renewals += 1;
                }
                _ => assert_eq!(now.done, last.done),
            }
            last = now;
        }
        // Two hours at the normal frequency: a renewal is one pick in
        // four of the slots that hold an effect, about one in 114 s.
        assert!((30..100).contains(&renewals), "{renewals}");
        // Without renewing (the other looks) the schedule never picks it.
        assert!((0..72_000).all(|i| {
            at(seed, i as f32 * 0.1, None, SLOT, false).is_none_or(|e| e.kind != Kind::Renew)
        }));
        let seeds: std::collections::HashSet<u32> =
            (0..50).map(|n| renewed_seed(seed, n)).collect();
        assert_eq!(seeds.len(), 50);
        assert_eq!(renewed_seed(seed, 0), seed);
    }

    #[test]
    fn frequency_sets_how_often() {
        let count = |f: Frequency| {
            let mut starts = 0;
            let mut was = false;
            for i in 0..36_000 {
                let now = at(5, i as f32 * 0.1, None, f.slot(), false).is_some();
                starts += u32::from(now && !was);
                was = now;
            }
            starts
        };
        let (rare, normal, often) = (
            count(Frequency::Rare),
            count(Frequency::Normal),
            count(Frequency::Often),
        );
        // An hour: about 42, 126 and 252 (CHANCE per slot).
        assert!(rare < normal && normal < often, "{rare} {normal} {often}");
        assert!(
            (25..60).contains(&rare) && (90..160).contains(&normal),
            "{rare} {normal}"
        );
        let longest = KINDS.iter().map(|k| k.duration()).fold(0.0, f32::max);
        assert!(FREQUENCIES.iter().all(|f| f.slot() >= longest));
    }

    #[test]
    fn forcing_a_kind() {
        let kinds: Vec<Kind> = (0..200)
            .filter_map(|i| at(3, FIRST + i as f32 * 0.5, Some(Kind::Squares), SLOT, false))
            .map(|e| e.kind)
            .collect();
        assert!(!kinds.is_empty());
        assert!(kinds.iter().all(|&k| k == Kind::Squares));
        // Squares start anywhere on the desk, inside a margin.
        let spots: Vec<[f32; 2]> = (0..400)
            .filter_map(|i| at(3, FIRST + i as f32 * 0.5, Some(Kind::Squares), SLOT, false))
            .map(|e| e.at)
            .collect();
        assert!(
            spots
                .iter()
                .all(|p| p.iter().all(|v| (0.1..=0.9).contains(v)))
        );
        assert!(spots.iter().any(|p| (p[0] - 0.5).abs() > 0.2));
        assert!(spots.iter().any(|p| (p[1] - 0.5).abs() > 0.2));
    }
}
