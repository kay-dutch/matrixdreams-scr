//! The trace program of 1's opening, as if running on the screen (no
//! filmed camera push, no close-up): a still
//! grid of digits flickering in place, one column per digit of a phone
//! number, repeated in blocks across the screen; every few seconds one
//! position of the number locks (its column vanishes from every block and
//! its digit appears in the header, `(312) 555-0690`), until the number
//! stands complete. Then a new trace starts on a new number. Now and then
//! ([`FAILURE_CHANCE`]) a trace freezes partway and the SYSTEM FAILURE badge
//! comes up instead, as at the film's end.
//!
//! Measured on the film (0:58–0:59): the field does not scroll; between
//! frames 83 ms apart 43 %
//! of the cells hold another digit, 167 ms 55 %, so each digit changes about
//! eight times a second at its own moment. (The film's camera pushes in
//! about tenfold over the trace; we leave that out.)
//!
//! Every screen runs its own traces, out of step with the others (each
//! starts at its own point in its own timeline). The timeline is a pure
//! function of the seed, the screen and the time; [`Trace::at`] walks it
//! from the start, a few thousand steps after a day, cheap once a frame.

use crate::rain::{hash, unit};

/// Digits in a number: area code, exchange, line.
pub const DIGITS: usize = 10;

/// The film's number, 312-555-0690: the first trace on the primary screen.
pub const FILM_NUMBER: [u8; DIGITS] = [3, 1, 2, 5, 5, 5, 0, 6, 9, 0];

/// Seconds between locks: half the film's 2.6 s, so a number is traced in 13 s.
pub const LOCK_INTERVAL: f32 = 1.3;
/// Times a second each digit of the field changes.
pub const FLICKER: f32 = 8.0;
/// Seconds the complete number stands before it vanishes, at once, and the
/// next trace starts (a program clearing its screen: no fades): one more
/// beat of the locking rhythm.
pub const HOLD: f32 = LOCK_INTERVAL;
/// Share of traces that end in SYSTEM FAILURE instead of completing, for
/// the whole desktop: each of `n` screens uses `FAILURE_CHANCE / n`, so
/// the desk sees one about every 16 minutes however many monitors it has
/// (a trace lasts 14.5 s); a rare surprise in a screensaver that runs for
/// hours.
pub const FAILURE_CHANCE: f32 = 0.015;
/// Seconds the SYSTEM FAILURE badge stands.
pub const BADGE: f32 = 4.0;
/// Seconds the field takes to appear at the start of a trace (the program draws its field before it traces; column by
/// column, the same in every block; smooth, not in steps): a soft wipe
/// from the first column of every block to the last. The first lock comes
/// one beat later.
pub const REVEAL: f32 = 1.5;
/// Width of the wipe's soft edge, in columns: each column fades in while
/// the wipe crosses it, several at once.
pub const REVEAL_SOFT: f32 = 2.0;

/// Seconds of empty screen before the knock-knock's first line.
pub const KNOCK_LEAD: f32 = 1.0;
/// Seconds a finished knock-knock line stands before the screen clears.
pub const KNOCK_HOLD: f32 = 1.0;
/// Seconds per typed character of each knock-knock line (the last appears
/// whole). From a fan's timing of the scene: about 0.15 s for the first,
/// 0.117 s for "Follow the white rabbit."
const KNOCK_TYPE: [f32; 4] = [0.15, 0.13, 0.1167, 0.0];
/// The longest a greeting name may be: it must fit the knock-knock's line.
pub const NAME_MAX: usize = 12;
/// The block cursor's blink in 1's opening, measured on the film: a third
/// of a second on, a third off, on from the moment typing stops.
pub const BLINK: f32 = 2.0 / 3.0;
/// Seconds the cursor blinks alone before the first line: half the film's
/// 8½ blinks, the terminal's waits halved for a screensaver.
pub const CURSOR_LEAD: f32 = 8.5 * BLINK / 2.0;
/// Seconds per typed character in the opening (51 characters in about
/// 1.07 s, 22 in 0.5 s).
const OPEN_TYPE: f32 = 0.021;
/// Seconds each opening line stands, the cursor blinking after it: half
/// the film's 2.3 s and 1.57 s.
const OPEN_HOLD: [f32; 2] = [2.3 / 2.0, 1.57 / 2.0];
/// The film's call time, "2-19-98 13:24:18": month, day, year, hour,
/// minute, second.
pub const FILM_CALL: [u32; 6] = [2, 19, 1998, 13, 24, 18];

/// How a line of the intro looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Neo's screen (the knock-knock): pale mint, no cursor.
    Neo,
    /// The trace program's terminal: green, a block cursor after the text.
    Terminal,
}

/// The intro's screen at a moment: the line, how many of its characters
/// are typed (0: none yet), its look, and whether the cursor is lit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntroScreen {
    /// The whole line (empty: a cleared screen).
    pub line: String,
    /// Characters typed so far; the cursor stands after them.
    pub shown: usize,
    /// Neo's screen or the terminal.
    pub style: Style,
    /// The block cursor lit (always off on Neo's screen).
    pub cursor: bool,
}

#[derive(Clone, Debug)]
struct Step {
    line: String,
    per: f32,
    hold: f32,
    style: Style,
}

/// What the trace look shows before its first trace (with effects on), on
/// the primary screen, the others empty. First the knock-knock, the
/// messages on Neo's screen, with `name` for "Neo" (see
/// [`greeting_name`]): each on a cleared screen, typed (the last appears
/// at once), held for [`KNOCK_HOLD`], cleared at once; no cursor. Then 1's
/// opening on the trace program's terminal: the cursor blinking alone,
/// "Call trans opt: received. 2-19-98 13:24:18 REC:Log>" (the call's
/// time: see [`call_stamp`]), "Trace program: running", each typed fast,
/// the cursor solid while typing and blinking while the line stands.
#[derive(Clone, Debug)]
pub struct Intro {
    steps: Vec<Step>,
}

impl Intro {
    /// The intro greeting `name`, the call received at `call` (as
    /// [`FILM_CALL`]).
    pub fn new(name: &str, call: [u32; 6]) -> Intro {
        let knock = [
            format!("Wake up, {name}..."),
            "The Matrix has you...".to_string(),
            "Follow the white rabbit.".to_string(),
            format!("Knock, knock, {name}."),
        ];
        let step = |line: String, per, hold, style| Step {
            line,
            per,
            hold,
            style,
        };
        let mut steps = vec![step(String::new(), 0.0, KNOCK_LEAD, Style::Neo)];
        steps.extend(
            knock
                .into_iter()
                .zip(KNOCK_TYPE)
                .map(|(line, per)| step(line, per, KNOCK_HOLD, Style::Neo)),
        );
        steps.push(step(String::new(), 0.0, CURSOR_LEAD, Style::Terminal));
        steps.push(step(
            format!("Call trans opt: received. {} REC:Log>", call_stamp(call)),
            OPEN_TYPE,
            OPEN_HOLD[0],
            Style::Terminal,
        ));
        steps.push(step(
            "Trace program: running".to_string(),
            OPEN_TYPE,
            OPEN_HOLD[1],
            Style::Terminal,
        ));
        Intro { steps }
    }

    /// Seconds the intro lasts: the first trace starts then.
    pub fn duration(&self) -> f32 {
        self.steps
            .iter()
            .map(|s| s.line.chars().count() as f32 * s.per + s.hold)
            .sum()
    }

    /// The screen at `t` seconds, or `None` once the intro is over.
    pub fn at(&self, t: f32) -> Option<IntroScreen> {
        let mut local = t.max(0.0);
        for s in &self.steps {
            let n = s.line.chars().count();
            let typing = n as f32 * s.per;
            if local < typing + s.hold {
                let shown = if local < typing {
                    (local / s.per) as usize + 1
                } else {
                    n
                }
                .min(n);
                let blink = ((local - typing).max(0.0) / BLINK).fract() < 0.5;
                return Some(IntroScreen {
                    line: s.line.clone(),
                    shown,
                    style: s.style,
                    cursor: s.style == Style::Terminal && (local < typing || blink),
                });
            }
            local -= typing + s.hold;
        }
        None
    }
}

/// The call's time as the terminal prints it: "2-19-98 13:24:18" (month
/// and day unpadded, two-digit year, 24-hour clock).
pub fn call_stamp([month, day, year, hour, minute, second]: [u32; 6]) -> String {
    format!(
        "{month}-{day}-{:02} {hour:02}:{minute:02}:{second:02}",
        year % 100
    )
}

/// The viewer's first name for the knock-knock, from the account's full
/// name (`full`: "Ada Lovelace", or "Lovelace, Ada" as company accounts often
/// have it), or "Neo": when there is none; when it holds anything but plain
/// letters (hyphen and apostrophe allowed), since the trace's font is ASCII
/// and a name with its accents dropped is misspelt; when it is a generic
/// account name ("User", "Admin", ...); or when it is longer than
/// [`NAME_MAX`]. The first letter is capitalised.
pub fn greeting_name(full: Option<&str>) -> String {
    const GENERIC: [&str; 9] = [
        "user",
        "admin",
        "administrator",
        "owner",
        "guest",
        "default",
        "test",
        "root",
        "pc",
    ];
    let neo = || "Neo".to_string();
    let Some(full) = full.map(str::trim).filter(|f| !f.is_empty()) else {
        return neo();
    };
    let given = full.split_once(',').map_or(full, |(_, first)| first.trim());
    let Some(first) = given.split_whitespace().next() else {
        return neo();
    };
    let plain = first.len() <= NAME_MAX
        && first.starts_with(|c: char| c.is_ascii_alphabetic())
        && first
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '\'');
    if !plain || GENERIC.iter().any(|g| first.eq_ignore_ascii_case(g)) {
        return neo();
    }
    let mut name = first.to_string();
    name[..1].make_ascii_uppercase();
    name
}

mod salt {
    pub const OFFSET: u32 = 101;
    pub const NUMBER: u32 = 102;
    pub const ORDER: u32 = 103;
    pub const FAIL: u32 = 104;
}

/// One screen's traces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trace {
    /// The world's seed.
    pub seed: u32,
    /// Which screen (its index in the world).
    pub screen: u32,
    /// Whether this is the primary screen (its first trace is the film's).
    pub primary: bool,
    /// Share of traces that end in SYSTEM FAILURE instead of completing
    /// (the primary screen's first, the film's number, always completes).
    pub failure_chance: f32,
}

/// A screen's trace at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceState {
    /// Which trace this is on the screen (0, 1, ...).
    pub index: u32,
    /// The number being traced.
    pub number: [u8; DIGITS],
    /// Bit `p` set: position `p` is locked.
    pub locked: u16,
    /// Seconds the field has run (stops when the trace freezes): the
    /// flicker's clock.
    pub time: f32,
    /// SYSTEM FAILURE badge opacity, 0 to 1.
    pub badge: f32,
    /// The wipe that draws the field, in columns from each block's left:
    /// column `p` shows `clamp((reveal - p) / REVEAL_SOFT, 0, 1)`; at least
    /// `DIGITS + REVEAL_SOFT` once the field is whole.
    pub reveal: f32,
}

/// One trace's plan: when it fails (if it does) and how long it lasts.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    /// Locks before the freeze, if the trace fails.
    fail_after: Option<u32>,
    /// Seconds from start to end.
    duration: f32,
}

impl Trace {
    fn h(&self, salt: u32, k: u32, x: u32) -> u32 {
        hash(self.seed, salt, self.screen, k, x)
    }

    fn plan(&self, k: u32) -> Plan {
        let fails =
            !(self.primary && k == 0) && unit(self.h(salt::FAIL, k, 1)) < self.failure_chance;
        if fails {
            // 4 to 8 locks, then a second of frozen field, then the badge.
            let n = 4 + self.h(salt::FAIL, k, 0) % 5;
            Plan {
                fail_after: Some(n),
                duration: REVEAL + n as f32 * LOCK_INTERVAL + 1.0 + BADGE,
            }
        } else {
            Plan {
                fail_after: None,
                duration: REVEAL + DIGITS as f32 * LOCK_INTERVAL + HOLD,
            }
        }
    }

    /// Trace `k`'s number: an area code (first digit 2 to 9), the fictional
    /// exchange 555, a line in 0100–0199 (reserved for fiction, so no trace
    /// shows someone's real number). The primary screen's first trace is
    /// the film's.
    pub fn number(&self, k: u32) -> [u8; DIGITS] {
        if self.primary && k == 0 {
            return FILM_NUMBER;
        }
        let d = |i: u32, m: u32| (self.h(salt::NUMBER, k, i) % m) as u8;
        [
            2 + d(0, 8),
            d(1, 10),
            d(2, 10),
            5,
            5,
            5,
            0,
            1,
            d(8, 10),
            d(9, 10),
        ]
    }

    /// Trace `k`'s lock order: a shuffle of the positions (the film's is not
    /// left to right).
    pub fn order(&self, k: u32) -> [u8; DIGITS] {
        let mut order: [u8; DIGITS] = std::array::from_fn(|i| i as u8);
        for i in (1..DIGITS).rev() {
            let j = self.h(salt::ORDER, k, i as u32) as usize % (i + 1);
            order.swap(i, j);
        }
        order
    }

    /// Where in its timeline the screen starts: the primary screen at the
    /// beginning, the others partway through, so screens do not lock in
    /// step.
    fn offset(&self) -> f32 {
        if self.primary {
            0.0
        } else {
            unit(self.h(salt::OFFSET, 0, 0)) * self.plan(0).duration
        }
    }

    /// The trace at time `t`.
    pub fn at(&self, t: f32) -> TraceState {
        let mut local = t.max(0.0) + self.offset();
        let mut k = 0;
        let mut plan = self.plan(k);
        while local >= plan.duration {
            local -= plan.duration;
            k += 1;
            plan = self.plan(k);
        }
        // The field appears first, wiped in column by column in every
        // block; the tracing starts once it is all there.
        let reveal = (local / REVEAL).min(1.0) * (DIGITS as f32 + REVEAL_SOFT);
        let running = local - REVEAL;
        let locks_due = (running / LOCK_INTERVAL).floor().max(0.0) as u32;
        let (locks, frozen_at) = match plan.fail_after {
            Some(n) => (locks_due.min(n), Some(n as f32 * LOCK_INTERVAL + 1.0)),
            None => (locks_due.min(DIGITS as u32), None),
        };
        let order = self.order(k);
        let locked = order[..locks as usize]
            .iter()
            .fold(0u16, |mask, &p| mask | 1 << p);
        // The field flickers from the moment it is drawn.
        let time = REVEAL + frozen_at.map_or(running, |f| running.min(f));
        let time = time.max(0.0);
        let badge = frozen_at.map_or(0.0, |f| ((running - f) / 0.15).clamp(0.0, 1.0));
        TraceState {
            index: k,
            number: self.number(k),
            locked,
            time,
            badge,
            reveal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(primary: bool, failure_chance: f32) -> Trace {
        Trace {
            seed: 9,
            screen: if primary { 0 } else { 3 },
            primary,
            failure_chance,
        }
    }

    #[test]
    fn the_greeting_is_a_plain_first_name_or_neo() {
        let g = |full: &str| greeting_name(Some(full));
        assert_eq!(g("Ada Lovelace"), "Ada");
        assert_eq!(g("ada"), "Ada");
        assert_eq!(g("Lovelace, Ada"), "Ada");
        assert_eq!(g("Mary-Jane Watson"), "Mary-Jane");
        assert_eq!(g("O'Brien"), "O'Brien");
        assert_eq!(greeting_name(None), "Neo");
        for neo in [
            "",
            "   ",
            "José García",
            "Zoë",
            "Алекс",
            "李",
            "User",
            "ADMIN",
            "Owner",
            "123",
            "-Ann",
            "Maximilianusss",
            "Lovelace,",
        ] {
            assert_eq!(g(neo), "Neo", "{neo:?}");
        }
    }

    #[test]
    fn the_intro_types_each_line_on_a_cleared_screen() {
        let intro = Intro::new("Ada", FILM_CALL);
        let blank = |style, cursor| IntroScreen {
            line: String::new(),
            shown: 0,
            style,
            cursor,
        };
        assert_eq!(intro.at(0.0), Some(blank(Style::Neo, false)));
        // Typed one character at a time; each line ends whole and held;
        // the last knock-knock line appears at once; then it is over.
        let mut last: Option<IntroScreen> = None;
        let mut seen = Vec::new();
        let end = intro.duration();
        let mut t = 0.0;
        while t < end {
            let now = intro.at(t).expect("still running");
            if let Some(last) = &last
                && last.line == now.line
            {
                assert!(now.shown >= last.shown, "typing never goes back");
            }
            if now.style == Style::Neo {
                assert!(!now.cursor, "no cursor on Neo's screen");
            } else if now.shown < now.line.len() {
                assert!(now.cursor, "the cursor is solid while typing");
            }
            if seen.last() != Some(&now.line) {
                seen.push(now.line.clone());
            }
            last = Some(now);
            t += 0.005;
        }
        let lines = [
            "",
            "Wake up, Ada...",
            "The Matrix has you...",
            "Follow the white rabbit.",
            "Knock, knock, Ada.",
            "",
            "Call trans opt: received. 2-19-98 13:24:18 REC:Log>",
            "Trace program: running",
        ];
        assert_eq!(seen, lines);
        let knock_end: f32 = KNOCK_LEAD
            + lines[1..5]
                .iter()
                .zip(KNOCK_TYPE)
                .map(|(l, per)| l.len() as f32 * per + KNOCK_HOLD)
                .sum::<f32>();
        let knock = intro.at(knock_end - 0.5).unwrap();
        assert_eq!(
            (knock.line.as_str(), knock.shown),
            (lines[4], lines[4].len())
        );
        // The cursor alone, blinking: on, then off a third of a second on.
        assert_eq!(
            intro.at(knock_end + 0.1),
            Some(blank(Style::Terminal, true))
        );
        assert_eq!(
            intro.at(knock_end + 0.45),
            Some(blank(Style::Terminal, false))
        );
        assert_eq!(intro.at(end + 0.01), None);
        assert!((18.0..21.0).contains(&end), "{end}");
    }

    #[test]
    fn the_call_time_prints_as_the_films() {
        assert_eq!(call_stamp(FILM_CALL), "2-19-98 13:24:18");
        assert_eq!(call_stamp([12, 3, 2026, 9, 5, 0]), "12-3-26 09:05:00");
    }

    #[test]
    fn the_primary_screen_starts_on_the_films_number() {
        let t = trace(true, 0.0);
        let s = t.at(0.0);
        assert_eq!((s.index, s.number, s.locked), (0, FILM_NUMBER, 0));
    }

    #[test]
    fn numbers_are_fictional() {
        let t = trace(false, 0.0);
        for k in 0..200 {
            let n = t.number(k);
            assert!((2..=9).contains(&n[0]));
            assert_eq!(&n[3..8], &[5, 5, 5, 0, 1]);
            assert!(n.iter().all(|&d| d < 10));
        }
        let mut order = t.order(4);
        order.sort_unstable();
        assert_eq!(order, std::array::from_fn(|i| i as u8));
    }

    #[test]
    fn the_field_wipes_in_before_the_tracing() {
        let t = trace(true, 0.0);
        let shown = |s: TraceState, p: f32| ((s.reveal - p) / REVEAL_SOFT).clamp(0.0, 1.0);
        let start = t.at(0.0);
        assert_eq!(shown(start, 0.0), 0.0);
        // Partway: the first columns in, the last not yet, some between.
        let mid = t.at(REVEAL / 2.0);
        assert_eq!(shown(mid, 0.0), 1.0);
        assert_eq!(shown(mid, 9.0), 0.0);
        assert!((0..10).any(|p| (0.05..0.95).contains(&shown(mid, p as f32))));
        // Smooth: no column jumps by more than a frame's share.
        for i in 0..45 {
            let (a, b) = (t.at(i as f32 / 30.0), t.at((i + 1) as f32 / 30.0));
            for p in 0..10 {
                let step = shown(b, p as f32) - shown(a, p as f32);
                assert!((0.0..0.25).contains(&step), "{step}");
            }
        }
        let done = t.at(REVEAL + 0.01);
        assert!((0..10).all(|p| shown(done, p as f32) == 1.0));
        // Nothing locks while they appear, nor for one beat after.
        assert_eq!(t.at(REVEAL + LOCK_INTERVAL - 0.01).locked, 0);
        assert_eq!(t.at(REVEAL + LOCK_INTERVAL + 0.01).locked.count_ones(), 1);
        // And again at the next trace.
        let next = t.plan(0).duration;
        assert!(t.at(next + 0.01).reveal < 0.2);
    }

    #[test]
    fn one_position_locks_at_a_time_then_a_new_trace() {
        let t = trace(true, 0.0);
        let mut last = 0;
        for step in 0..=((REVEAL + DIGITS as f32 * LOCK_INTERVAL + 0.2) / 0.1) as u32 {
            let s = t.at(step as f32 * 0.1);
            let n = s.locked.count_ones();
            assert!(n == last || n == last + 1, "{n} after {last}");
            last = n;
        }
        assert_eq!(last, DIGITS as u32);
        let duration = REVEAL + DIGITS as f32 * LOCK_INTERVAL + HOLD;
        let next = t.at(duration + 1.0);
        assert_eq!((next.index, next.locked), (1, 0));
        assert_ne!(next.number, FILM_NUMBER);
        // The field's clock runs while the trace does.
        assert!((t.at(6.0).time - t.at(5.0).time - 1.0).abs() < 1e-4);
    }

    #[test]
    fn failure_freezes_the_field_and_shows_the_badge() {
        let t = trace(false, 1.0);
        let plan = t.plan(0);
        let n = plan.fail_after.expect("fails");
        assert!((4..=8).contains(&n));
        // In the trace's own time (this screen starts partway in).
        let frozen = REVEAL + n as f32 * LOCK_INTERVAL + 1.0 - t.offset();
        let before = t.at(frozen - 0.5);
        assert_eq!(before.badge, 0.0);
        let (a, b) = (t.at(frozen + 0.5), t.at(frozen + 2.0));
        assert_eq!(a.time, b.time);
        assert_eq!(b.badge, 1.0);
        assert_eq!(b.locked.count_ones(), n);
        assert_eq!(t.at(plan.duration - t.offset() + 0.1).index, 1);
    }

    #[test]
    fn failure_is_rare_and_never_the_films_number() {
        let t = trace(false, FAILURE_CHANCE);
        let failed = (0..20_000)
            .filter(|&k| t.plan(k).fail_after.is_some())
            .count();
        let share = failed as f32 / 20_000.0;
        assert!((0.012..0.018).contains(&share), "{share}");
        assert!(trace(true, 1.0).plan(0).fail_after.is_none());
        assert!(trace(true, 1.0).plan(1).fail_after.is_some());
    }

    #[test]
    fn screens_are_out_of_step() {
        let a = Trace {
            screen: 1,
            ..trace(false, 0.0)
        };
        let b = Trace {
            screen: 2,
            ..trace(false, 0.0)
        };
        let differs = (0..50).any(|i| {
            let t = i as f32 * 0.7;
            a.at(t).locked.count_ones() != b.at(t).locked.count_ones()
        });
        assert!(differs);
    }
}
