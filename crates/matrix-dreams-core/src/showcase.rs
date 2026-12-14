//! The showcase: every look in turn, each for 20 seconds after its
//! change in, back to the first and round again, so it can run for ever.
//! Each look shows in its plain form (no effects, no figure). A look
//! changes into the next by raining in: the new look falls down over the
//! old one column by column, each column's front starting at its own
//! moment (drawn by the renderer from the change's progress, the new
//! layer's alpha). Each look runs on its own clock from the start of its
//! change, so it begins as it would on its own (the trace on a new
//! number); the flight joins its clock just before it breaks up into 3D.
//!
//! A pure function of the time, like the rest: every screen shows the same
//! look at the same moment.

use crate::film::{Film, Look, VARIATIONS};

/// Seconds of a change from one look to the next.
pub const CHANGE: f32 = 4.0;

/// Seconds a look shows on its own, once its change in is done.
pub const LENGTH: f32 = 20.0;

/// How long `look` holds the screen, its change in included: [`CHANGE`]
/// plus a full [`LENGTH`], the same for every look.
pub fn length(_look: Look) -> f32 {
    CHANGE + LENGTH
}

/// Where on its own clock a look joins the showcase: the flight (and the
/// golden light) a little before it breaks up into 3D, so its 20 s show
/// the flight rather than its long flat start; everything else from 0.
pub fn clock_start(look: Look) -> f32 {
    match look {
        Look::Flight | Look::Golden => crate::flight::FIRST_FLAT - 2.0,
        _ => 0.0,
    }
}

/// The looks in order: the dialogs' list, less the showcase itself and the
/// 3D looks (the flight's own 3D shows them already).
pub fn stages() -> impl Iterator<Item = (Film, Look)> {
    VARIATIONS
        .iter()
        .copied()
        .filter(|&(_, look)| !matches!(look, Look::Showcase | Look::Flight3d | Look::Golden3d))
}

/// Seconds of one round through every look.
pub fn round() -> f32 {
    stages().map(|(_, look)| length(look)).sum()
}

/// The ripple when 1's rain starts (`since` seconds ago), as it does at
/// the start of 1 (its opening logos): once the rain has come in (the
/// change or the fall-in from black, [`CHANGE`]), it rises through the
/// picture over `title::WAVE`; how far, 0 to 1, or `None`.
pub fn ripple_after(since: f32) -> Option<f32> {
    let s = (since - CHANGE) / crate::title::WAVE;
    (0.0..1.0).contains(&s).then_some(s)
}

/// One look to draw, on its own clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// Which film's rain.
    pub film: Film,
    /// How it is shown.
    pub look: Look,
    /// Seconds on its own clock.
    pub time: f32,
    /// How much of it shows over the layer before it (the first: 1).
    pub alpha: f32,
    /// Seconds into the title, while it shows over this layer (the
    /// showcase's start; see `title.rs`).
    pub title: Option<f32>,
    /// The ripple (as through 1's opening logos, see `title::wave_at`)
    /// rising through this layer: how far, 0 to 1. Under the title at the
    /// start, and each time a round comes back to the first look.
    pub ripple: Option<f32>,
}

/// What to draw at `t` seconds into the showcase: one layer, or during a
/// change two, the second over the first at its alpha.
pub fn layers(t: f32) -> Vec<Layer> {
    let stages: Vec<(Film, Look)> = stages().collect();
    let t = t.max(0.0);
    let rounds = (t / round()).floor();
    let mut local = t - rounds * round();
    let mut k = 0;
    while k + 1 < stages.len() && local >= length(stages[k].1) {
        local -= length(stages[k].1);
        k += 1;
    }
    let (film, look) = stages[k];
    let new = Layer {
        film,
        look,
        time: clock_start(look) + local,
        alpha: 1.0,
        title: None,
        ripple: None,
    };
    // The very first look starts on its own, the title over it, the ripple
    // rising through both while it holds.
    if k == 0 && rounds == 0.0 {
        let title = (t < crate::title::DURATION).then_some(t);
        let ripple = crate::title::wave_at(t);
        return vec![Layer {
            title,
            ripple,
            ..new
        }];
    }
    if local >= CHANGE {
        // Back at the first look (1's rain) on a later round: the ripple
        // again, once the change into it is done.
        let ripple = if k == 0 { ripple_after(local) } else { None };
        return vec![Layer { ripple, ..new }];
    }
    let (old_film, old_look) = stages[(k + stages.len() - 1) % stages.len()];
    let old = Layer {
        film: old_film,
        look: old_look,
        time: clock_start(old_look) + length(old_look) + local,
        alpha: 1.0,
        title: None,
        ripple: None,
    };
    // The new look rains in over the old; its alpha is the change's
    // progress.
    vec![
        old,
        Layer {
            alpha: local / CHANGE,
            ..new
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ripple_rises_at_the_start_and_on_each_return_to_the_first_look() {
        let first = stages().next().unwrap();
        let mut runs = Vec::new();
        let mut was = false;
        let mut i = 0;
        while (i as f32) * 0.05 < 3.0 * round() {
            let t = i as f32 * 0.05;
            let ls = layers(t);
            let rippling: Vec<&Layer> = ls.iter().filter(|l| l.ripple.is_some()).collect();
            // Only ever in one layer, the first look's, alone on screen.
            assert!(rippling.len() <= 1);
            if let Some(l) = rippling.first() {
                assert_eq!((l.film, l.look), first, "{t}");
                assert_eq!(ls.len(), 1, "{t}");
            }
            let now = !rippling.is_empty();
            if now && !was {
                runs.push(t);
            }
            was = now;
            i += 1;
        }
        // Once under the title, then once a round after the change back in.
        assert_eq!(runs.len(), 3, "{runs:?}");
        assert!((runs[0] - crate::title::APPEAR).abs() < 0.06);
        for (n, t) in runs[1..].iter().enumerate() {
            let expect = (n + 1) as f32 * round() + CHANGE;
            assert!((t - expect).abs() < 0.06, "{t} vs {expect}");
        }
    }

    #[test]
    fn every_look_once_a_round_starting_and_ending_on_the_first() {
        let stages: Vec<_> = stages().collect();
        assert_eq!(stages.len(), VARIATIONS.len() - 6);
        assert_eq!(stages[0], (Film::One, Look::Rain));
        assert!(
            stages
                .iter()
                .all(|&(_, l)| !matches!(l, Look::Showcase | Look::Flight3d | Look::Golden3d))
        );
        // A round: each look's change, then 20 s of it.
        assert_eq!(round(), (CHANGE + LENGTH) * stages.len() as f32);
        // The start: the first look alone, on a fresh clock.
        assert_eq!(
            layers(0.0),
            vec![Layer {
                film: Film::One,
                look: Look::Rain,
                time: 0.0,
                alpha: 1.0,
                title: Some(0.0),
                // It starts once the title has appeared.
                ripple: None,
            }]
        );
        // After a round, the last look changes back into the first.
        let back = layers(round() + 0.5);
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].film, back[0].look), *stages.last().unwrap());
        assert_eq!((back[1].film, back[1].look), (Film::One, Look::Rain));
    }

    #[test]
    fn a_change_rains_the_new_look_in_over_the_old() {
        // Into the second look (1's operator screen) at the first one's end.
        let at = length(Look::Rain);
        let start = layers(at + 0.01);
        assert_eq!((start[0].look, start[1].look), (Look::Rain, Look::Operator));
        assert!(start[1].alpha < 0.01);
        let half = layers(at + CHANGE / 2.0);
        assert!((half[1].alpha - 0.5).abs() < 1e-4);
        let done = layers(at + CHANGE + 0.01);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].look, Look::Operator);
        // The new look's clock starts with its change and runs on; the old
        // one's runs on through it.
        assert!((done[0].time - CHANGE).abs() < 0.02);
        assert!((half[0].time - (at + CHANGE / 2.0)).abs() < 0.02);
    }

    #[test]
    fn layers_change_smoothly() {
        // No layer's alpha jumps between frames at 30 fps, over a round.
        let mut last = layers(0.0);
        for i in 1..(round() * 30.0) as u32 {
            let now = layers(i as f32 / 30.0);
            if now.len() == last.len()
                && now
                    .iter()
                    .zip(&last)
                    .all(|(a, b)| (a.film, a.look) == (b.film, b.look))
            {
                for (a, b) in now.iter().zip(&last) {
                    assert!((a.alpha - b.alpha).abs() < 0.05, "{i}: {last:?} -> {now:?}");
                }
            }
            last = now;
        }
    }
}
