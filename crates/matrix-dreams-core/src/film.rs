//! The four films and how the rain looks in each, measured on frames of
//! the films where noted. Numbers come from Rezmason's
//! presets where the films agree with them (`operator` for 1, `classic`
//! for 2 and 3, `resurrections` for 4); the 1999 behaviours his presets
//! leave out (sparse heads, deletion strings, glyphs that switch together)
//! come from Carl Newton's frame study.

use serde::{Deserialize, Serialize};

use crate::color::{Palette, Rgb};

/// One of the films, numbered as the project numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Film {
    /// The Matrix (1999).
    #[serde(rename = "1")]
    One,
    /// The Matrix Reloaded (2003): the rain people remember.
    #[default]
    #[serde(rename = "2")]
    Two,
    /// The Matrix Revolutions (2003): the rain of 2.
    #[serde(rename = "3")]
    Three,
    /// The Matrix Resurrections (2021).
    #[serde(rename = "4")]
    Four,
}

/// The films in order.
pub const FILMS: [Film; 4] = [Film::One, Film::Two, Film::Three, Film::Four];

impl Film {
    /// The film's number, 1 to 4.
    pub fn number(self) -> u8 {
        match self {
            Film::One => 1,
            Film::Two => 2,
            Film::Three => 3,
            Film::Four => 4,
        }
    }

    /// The film numbered `n`.
    pub fn from_number(n: u8) -> Option<Film> {
        FILMS.get(usize::from(n).checked_sub(1)?).copied()
    }

    /// The year it came out.
    pub fn year(self) -> u16 {
        match self {
            Film::One => 1999,
            Film::Two | Film::Three => 2003,
            Film::Four => 2021,
        }
    }

    /// The film's title.
    pub fn title(self) -> &'static str {
        match self {
            Film::One => "The Matrix (1999)",
            Film::Two => "The Matrix Reloaded (2003)",
            Film::Three => "The Matrix Revolutions (2003)",
            Film::Four => "The Matrix Resurrections (2021)",
        }
    }

    /// How the rain looks in this film, in `look`.
    pub fn preset_in(self, look: Look) -> Preset {
        let preset = self.preset();
        let mut preset = match look {
            Look::Rain => preset,
            Look::Trace => preset.as_trace(crate::trace::FAILURE_CHANCE),
            Look::Flight => Preset {
                flight: true,
                ..preset
            },
            Look::Golden => preset.as_golden(),
            Look::Flight3d => Preset {
                flight: true,
                endless: true,
                fall_in: false,
                ..preset
            },
            Look::Golden3d => Preset {
                endless: true,
                fall_in: false,
                ..preset.as_golden()
            },
            Look::Corridor => preset.as_corridor(),
            // The showcase draws other looks (`showcase::layers`); where
            // one preset is asked for, the film's rain.
            Look::Showcase => preset,
        };
        // The rain renews now and then in the flat rain only (an effect:
        // see `effects::Kind::Renew`); 1999's stammer is film 1's rain's.
        preset.renew = look == Look::Rain;
        preset.stammer = self == Film::One && look == Look::Rain;
        // Our own 3D effects: the tear, in the flights that leave a wall.
        preset.tear = preset.flight && !preset.endless;
        // ... and the column wave, in the plain rain.
        preset.lift = look == Look::Rain;
        preset
    }

    /// How the rain looks in this film.
    pub fn preset(self) -> Preset {
        match self {
            Film::One => Preset::one(),
            Film::Two | Film::Three => Preset::two(self),
            Film::Four => Preset::four(),
        }
    }
}

/// How fast the rain moves (the "Speed" setting): as in the films, or
/// calmer, for long, relaxed watching (the most asked-for option in other
/// Matrix rain screensavers, against eye strain).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speed {
    /// The films' pace: the default.
    #[default]
    Film,
    /// Everything that falls or changes in the rain at [`Speed::factor`]
    /// of the films' pace.
    Calm,
}

/// The choices in dialog order.
pub const SPEEDS: [Speed; 2] = [Speed::Film, Speed::Calm];

impl Speed {
    /// The share of the films' pace: drops' fall, glyph changes, the
    /// trace's flicker.
    pub fn factor(self) -> f32 {
        match self {
            Speed::Film => 1.0,
            Speed::Calm => 0.6,
        }
    }

    /// What the settings dialogs call it.
    pub fn name(self) -> &'static str {
        match self {
            Speed::Film => "As in the films",
            Speed::Calm => "Calm",
        }
    }
}

/// How the rain is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Look {
    /// The rain itself, crisp, as in the films' title sequences.
    /// ("operator", a look of its own for a while, reads as this.)
    #[default]
    #[serde(alias = "operator")]
    Rain,
    /// 1's trace program: every screen traces a number, then another; now
    /// and then one ends in SYSTEM FAILURE, as at 1's end. ("trace-failure",
    /// a look of its own for a while, reads as this.)
    #[serde(alias = "trace-failure")]
    Trace,
    /// The rain breaking up into 3D, a flight through it, a new wall of
    /// rain, flat again (`flight.rs`).
    Flight,
    /// The flight, with the code as golden light, as Neo sees the
    /// machines in 3.
    Golden,
    /// In 3D all the time: the flight through the field of rain without
    /// its flat stages (`flight::endless`).
    #[serde(rename = "3d")]
    Flight3d,
    /// The golden light in 3D all the time.
    #[serde(rename = "golden-3d")]
    Golden3d,
    /// Neo-vision (1, 2:05): an endless corridor whose walls, floor and
    /// ceiling are code, walked slowly down.
    Corridor,
    /// Every look in turn, round and round (`showcase.rs`).
    Showcase,
}

/// The looks in dialog order.
pub const LOOKS: [Look; 8] = [
    Look::Rain,
    Look::Trace,
    Look::Flight,
    Look::Flight3d,
    Look::Golden,
    Look::Golden3d,
    Look::Corridor,
    Look::Showcase,
];

impl Look {
    /// What the settings dialogs call it, after the film.
    pub fn name(self) -> &'static str {
        match self {
            Look::Rain => "Default",
            Look::Trace => "Trace",
            Look::Flight => "Flight into 3D",
            Look::Golden => "Golden light",
            Look::Flight3d => "3D",
            Look::Golden3d => "Golden light 3D",
            Look::Corridor => "Neo-vision corridor",
            Look::Showcase => "Showcase",
        }
    }
}

/// What the settings dialogs offer, in order (one list,
/// "1 (1999) – Trace" and so on): each film's rain, its flight into 3D and
/// its 3D without the flat stages, and
/// the looks a film has of its own (1's trace program and Neo-vision
/// corridor; 3's golden light of the Machine City). Other pairs still work
/// from the settings file or the command line.
pub const VARIATIONS: [(Film, Look); 17] = [
    // Every look in turn; its film is not used.
    (Film::One, Look::Showcase),
    (Film::One, Look::Rain),
    (Film::One, Look::Trace),
    (Film::One, Look::Flight),
    (Film::One, Look::Flight3d),
    (Film::One, Look::Corridor),
    (Film::Two, Look::Rain),
    (Film::Two, Look::Flight),
    (Film::Two, Look::Flight3d),
    (Film::Three, Look::Rain),
    (Film::Three, Look::Flight),
    (Film::Three, Look::Flight3d),
    (Film::Three, Look::Golden),
    (Film::Three, Look::Golden3d),
    (Film::Four, Look::Rain),
    (Film::Four, Look::Flight),
    (Film::Four, Look::Flight3d),
];

/// Whether the "3D effects" switch changes anything in a variation: the
/// flights that leave a wall, and the showcase, whose flight stages turn
/// the page too (the dialogs enable the checkbox by this).
pub fn variation_has_3d_effects(film: Film, look: Look) -> bool {
    look == Look::Showcase || film.preset_in(look).has_3d_effects()
}

/// What the settings dialogs call a variation: "1 (1999) – Trace".
pub fn variation_name(film: Film, look: Look) -> String {
    if look == Look::Showcase {
        return "Showcase \u{2013} every look in turn".to_string();
    }
    format!(
        "{} ({}) \u{2013} {}",
        film.number(),
        film.year(),
        look.name()
    )
}

/// Where `film` in `look` is in [`VARIATIONS`]; a pair the list does not
/// offer shows as the film's own rain.
pub fn variation_index(film: Film, look: Look) -> usize {
    if look == Look::Showcase {
        return VARIATIONS
            .iter()
            .position(|&(_, l)| l == Look::Showcase)
            .unwrap_or(0);
    }
    let find = |look| VARIATIONS.iter().position(|&v| v == (film, look));
    find(look).or_else(|| find(Look::Rain)).unwrap_or(0)
}

/// A second rain behind the main one: smaller cells, dim, soft (2–4, whose
/// titles show farther columns out of focus behind the near ones).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Depth {
    /// Cell size relative to the main rain's.
    pub scale: f32,
    /// Brightness relative to the main rain's.
    pub dim: f32,
}

/// A glyph atlas: a grid of multi-channel signed distance fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlyphSet {
    /// The trilogy's 57 glyphs (`assets/rezmason/matrixcode_msdf.png`),
    /// stored in the order of the films' glyph cycle.
    Trilogy,
    /// Resurrections' 135 glyphs (`resurrections_msdf.png`).
    Resurrections,
    /// Printable ASCII in Courier Prime (`courier-prime/ascii_sdf.png`),
    /// for the trace program and terminal text; cell `i` is `32 + i`.
    Ascii,
}

impl GlyphSet {
    /// Columns and rows of the atlas grid.
    pub fn grid(self) -> (u32, u32) {
        match self {
            GlyphSet::Trilogy => (8, 8),
            GlyphSet::Resurrections => (13, 12),
            GlyphSet::Ascii => (10, 10),
        }
    }

    /// How many cells hold glyphs that are used.
    pub fn count(self) -> u32 {
        match self {
            GlyphSet::Trilogy => 57,
            GlyphSet::Resurrections => 135,
            GlyphSet::Ascii => 95,
        }
    }

    /// The distance range the atlas was generated with, in atlas pixels.
    pub fn px_range(self) -> f32 {
        4.0
    }
}

/// How the glyph in a cell changes over time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    /// Each cell steps through the fixed glyph cycle (2 and 3's titles),
    /// `rate` steps per second, each at its own phase.
    Cycle {
        /// Steps per second per cell.
        rate: f32,
    },
    /// Each cell picks a random glyph `rate` times per second, at its own
    /// phase (Rezmason's current behaviour; 4).
    Random {
        /// Changes per second per cell.
        rate: f32,
    },
    /// 1999: glyphs change only on a global tick, all at once. Most cells
    /// hold for many ticks; a few busy ones change on every tick. On the
    /// frame of a change the old and the new glyph show half and half.
    Synchronized {
        /// Ticks per second (Newton: a change every 3 film frames, 8/s).
        tick_hz: f32,
        /// Share of cells that change on every tick.
        busy_share: f32,
        /// Ticks a busy cell stays busy before the draw is made again.
        busy_ticks: u32,
        /// Ticks a calm cell holds its glyph.
        calm_ticks: u32,
        /// Seconds the old and new glyph show together (one film frame).
        blend: f32,
    },
}

/// Everything that decides how one film's rain looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    /// Which film.
    pub film: Film,
    /// Which glyph atlas.
    pub glyphs: GlyphSet,
    /// How many glyphs, from the start of the atlas, are the common ones.
    pub glyph_common: u32,
    /// Share of picks that range over the whole set instead.
    pub glyph_rare: f32,
    /// Columns across the reference screen's width.
    pub columns: f32,
    /// Cell height over width (1999's glyphs are taller).
    pub glyph_aspect: f32,
    /// Share of the atlas cell cropped away around the glyph.
    pub edge_crop: f32,
    /// Stroke weight: how far the glyph edge moves in, in atlas pixels (of
    /// 64 per cell); positive is thinner.
    pub stroke: f32,
    /// Rezmason's `fallSpeed`: drops fall `100 × fall_speed × [speed_min,
    /// 1]` cells per second, the factor fixed per column. Measured on the
    /// films' opening rain (the leading edges of trails tracked frame to
    /// frame): 1 falls 21–25 cells a second, nearly all alike (one cell per
    /// film frame); 2 and 3 about 19–34; 4 about 14–27.
    pub fall_speed: f32,
    /// The slowest column's share of `fall_speed` (Rezmason: 0.5).
    pub speed_min: f32,
    /// Rezmason's `raindropLength`: the average spacing of drops in a
    /// column, in hundreds of cells.
    pub drop_length: f32,
    /// Brightness = wave × contrast + this.
    pub base_brightness: f32,
    /// See `base_brightness`.
    pub base_contrast: f32,
    /// When set, every lit cell but the head has this flat brightness
    /// (1999 has no gradient along the trail).
    pub flat: Option<f32>,
    /// Share of drops whose bottom cell is a white head (1999: 1 in 5).
    pub head_share: f32,
    /// Share of drops that are dark ("deletion strings" in 1999).
    pub gap_share: f32,
    /// How glyphs change.
    pub change: Change,
    /// Brightness to colour.
    pub palette: Palette,
    /// The head's colour, before `head_intensity`.
    pub head_color: Rgb,
    /// Multiplier on the head's colour (clamped per channel after).
    pub head_intensity: f32,
    /// Bloom of heads, relative to other glyphs: in the films a head
    /// carries a soft green halo about a glyph wide around its white core.
    /// The extra goes through the palette (green); 1 is Rezmason's.
    pub head_glow: f32,
    /// The first bloom level's size, as a share of the screen's.
    pub bloom_size: f32,
    /// Bloom levels computed (3 to 5: the composite always reads the first
    /// three). The widest two only where they show:
    /// measured, they change nothing in 2 and 3's rain and
    /// flight (two passes each frame saved), and a lot where everything
    /// glows (trace, golden, corridor).
    pub bloom_levels: u32,
    /// How much bloom is added.
    pub bloom_strength: f32,
    /// Bloom of trail glyphs, relative to heads. 0: in the films only the
    /// heads glow; 1 is Rezmason's.
    pub trail_glow: f32,
    /// Brightness below which nothing blooms.
    pub high_pass: f32,
    /// Per-pixel noise against banding.
    pub dither: f32,
    /// A dim rain behind the main one.
    pub depth: Option<Depth>,
    /// Fly into 3D now and then (see `flight.rs`).
    pub flight: bool,
    /// With `flight`: in 3D all the time (`flight::endless`), never flat.
    pub endless: bool,
    /// Draw the code as golden light (see [`Preset::as_golden`]).
    pub golden: bool,
    /// Show the corridor of code (Neo-vision) instead of the rain.
    pub corridor: bool,
    /// The woman who now and then walks the corridor (`figure.rs`).
    pub figure: bool,
    /// Effects now and then (ripples, sweeps, interference; `effects.rs`).
    pub effects: bool,
    /// Seconds per effect slot (see `effects::Frequency::slot`).
    pub effect_every: f32,
    /// Only this kind of effect, in every slot (0 = any, as scheduled);
    /// for trying them (`--tune effect=1` … `4`).
    pub effect_only: u32,
    /// Show the trace program instead of the rain; the share of traces
    /// that end in SYSTEM FAILURE across the desktop (each screen gets its
    /// part).
    pub trace: Option<f32>,
    /// Before the first trace, the intro (the knock-knock, then the trace
    /// program's terminal: see `trace::Intro`): in the trace look with
    /// effects on.
    pub intro: bool,
    /// At the start, the rain falls in from black (`crate::FALL_IN`)
    /// rather than fading in: the looks that open on the flat rain.
    pub fall_in: bool,
    /// The trace's digits: changes per second of each (`trace::FLICKER`
    /// at the films' speed).
    pub flicker: f32,
    /// Whether the rain renews now and then, as one of the effects
    /// (`effects::Kind::Renew`): the flat look, Rain.
    pub renew: bool,
    /// 1999's stammer (`rain::STAMMER_SLOT`): film 1's Rain, always (its
    /// character, not an effect).
    pub stammer: bool,
    /// The flight's wall tears open from one place (`rain.wgsl`'s tear)
    /// rather than breaking up everywhere at once: the flights with walls,
    /// with the "3D effects" setting on.
    pub tear: bool,
    /// The column wave now and then (`lift`): the plain rain looks, with
    /// the "3D effects" setting on; not in the showcase.
    pub lift: bool,
    /// Seconds the "3D effects" take to cross the desk: the column wave and
    /// the flight's page turn (`lift::QUICK`, or `lift::DURATION` at the
    /// "Calm" speed).
    pub effects_3d_time: f32,
    /// How much the flight's spreading dissolve speeds up as it runs
    /// (`flight::tear_reach`; 0: an even pace).
    pub tear_accel: f32,
    /// Seconds the flight's spreading dissolve takes (`flight::TEAR_QUICK`,
    /// or `lift::DURATION` at the "Calm" speed).
    pub tear_time: f32,
}

impl Preset {
    /// 1, The Matrix (1999), the opening rain. Measured on a frame of the
    /// opening (0:33): cells about
    /// 42 × 38 px in a 1920-wide frame (about 45 columns, near square),
    /// trail strokes (45, 192, 74), heads mint-white (161, 243, 195) with a
    /// halo about a glyph wide, background (1, 8, 2); by eye against the
    /// film, thinner strokes and head glow 2 match best; only heads glow,
    /// so the trail sits at its measured colour. Motion after
    /// Newton:
    /// flat brightness, heads on 1 drop in 5, dark drops, glyphs switching
    /// together. Speeds and lengths still Rezmason's `operator` values,
    /// to be measured.
    fn one() -> Preset {
        let rgb = |r: f32, g: f32, b: f32| [r / 255.0, g / 255.0, b / 255.0];
        Preset {
            film: Film::One,
            glyphs: GlyphSet::Trilogy,
            glyph_common: 57,
            glyph_rare: 0.0,
            // The film frames about 45 columns, a camera's crop; on a
            // modern screen 75 looks right.
            columns: 75.0,
            glyph_aspect: 0.9,
            edge_crop: 0.1,
            stroke: 1.0,
            fall_speed: 0.245,
            speed_min: 0.86,
            drop_length: 1.5,
            base_brightness: -0.5,
            base_contrast: 1.1,
            // Exactly the measured trail colour (the palette stop).
            flat: Some(0.55),
            head_share: 0.2,
            gap_share: 0.15,
            change: Change::Synchronized {
                tick_hz: 8.0,
                busy_share: 0.08,
                busy_ticks: 24,
                calm_ticks: 80,
                blend: 1.0 / 24.0,
            },
            palette: Palette::from_rgb(&[
                (0.0, rgb(1.0, 8.0, 2.0)),
                (0.55, rgb(45.0, 192.0, 74.0)),
                (1.0, rgb(200.0, 255.0, 215.0)),
            ]),
            // The head's displayed value is about 0.6 (1.1 × 1 − 0.5), so
            // colour × intensity × 0.6 lands on the measured core.
            head_color: rgb(161.0, 243.0, 195.0),
            head_intensity: 1.0 / 0.6 * 255.0 / 243.0,
            head_glow: 2.0,
            bloom_size: 0.6,
            bloom_levels: 5,
            bloom_strength: 0.75,
            trail_glow: 0.0,
            high_pass: 0.0,
            dither: 0.05,
            depth: None,
            trace: None,
            intro: false,
            fall_in: true,
            flicker: crate::trace::FLICKER,
            renew: false,
            stammer: false,
            tear: false,
            lift: false,
            effects_3d_time: crate::lift::QUICK,
            tear_accel: crate::flight::TEAR_ACCEL,
            tear_time: crate::flight::TEAR_QUICK,
            flight: false,
            endless: false,
            golden: false,
            corridor: false,
            figure: true,
            effects: true,
            effect_every: crate::effects::SLOT,
            effect_only: 0,
        }
    }

    /// 2 and 3, Reloaded and Revolutions: Rezmason's `classic`, with the
    /// titles' fixed glyph cycle.
    fn two(film: Film) -> Preset {
        Preset {
            film,
            glyphs: GlyphSet::Trilogy,
            glyph_common: 57,
            glyph_rare: 0.0,
            columns: 80.0,
            glyph_aspect: 1.0,
            edge_crop: 0.0,
            stroke: 0.0,
            fall_speed: 0.34,
            speed_min: 0.57,
            drop_length: 0.75,
            base_brightness: -0.5,
            base_contrast: 1.1,
            flat: None,
            head_share: 1.0,
            gap_share: 0.0,
            // cycleSpeed 0.03 per frame at 60 fps.
            change: Change::Cycle { rate: 1.8 },
            // Measured on Reloaded's titles (0:37): background (2, 5, 2), dim trail
            // (9, 84, 15), bright trail (60, 194, 68), heads mint-white
            // (190, 253, 202). Rezmason's yellow-greens were off. The
            // trail's brightness runs 0 (top) to 0.6 (just above the head).
            palette: Palette::from_rgb(&[
                (0.0, [2.0 / 255.0, 5.0 / 255.0, 2.0 / 255.0]),
                (0.18, [9.0 / 255.0, 84.0 / 255.0, 15.0 / 255.0]),
                (0.45, [60.0 / 255.0, 194.0 / 255.0, 68.0 / 255.0]),
                (1.0, [150.0 / 255.0, 245.0 / 255.0, 165.0 / 255.0]),
            ]),
            // A head's value is about 0.6: colour × intensity × 0.6 lands on
            // the measured mint-white.
            // Revolutions' heads are greener (157, 247, 159; its titles,
            // 0:36); its trails match.
            head_color: match film {
                Film::Three => [157.0 / 255.0, 247.0 / 255.0, 159.0 / 255.0],
                _ => [190.0 / 255.0, 253.0 / 255.0, 202.0 / 255.0],
            },
            // Less than 1 / 0.6: the halo adds the rest.
            head_intensity: 1.0,
            head_glow: 2.0,
            bloom_size: 0.4,
            bloom_levels: 3,
            bloom_strength: 0.7,
            trail_glow: 0.0,
            high_pass: 0.1,
            dither: 0.05,
            depth: Some(Depth {
                scale: 0.6,
                dim: 0.6,
            }),
            trace: None,
            intro: false,
            fall_in: true,
            flicker: crate::trace::FLICKER,
            renew: false,
            stammer: false,
            tear: false,
            lift: false,
            effects_3d_time: crate::lift::QUICK,
            tear_accel: crate::flight::TEAR_ACCEL,
            tear_time: crate::flight::TEAR_QUICK,
            flight: false,
            endless: false,
            golden: false,
            corridor: false,
            figure: true,
            effects: true,
            effect_every: crate::effects::SLOT,
            effect_only: 0,
        }
    }

    /// 4, Resurrections: Rezmason's `resurrections`.
    fn four() -> Preset {
        Preset {
            film: Film::Four,
            glyphs: GlyphSet::Resurrections,
            // Cells 0–67: digits, symbols, katakana, the "commentary"
            // marks; 68–134 the new script-inspired glyphs, rare on screen
            // (film 4's opening).
            glyph_common: 68,
            glyph_rare: 0.06,
            columns: 70.0,
            glyph_aspect: 1.0,
            edge_crop: 0.1,
            // The film's glyphs are bolder.
            stroke: -1.0,
            fall_speed: 0.275,
            speed_min: 0.5,
            drop_length: 0.75,
            // Longer, bolder trails: the film lights 26 % of the frame (we
            // lit 9 % with Rezmason's -0.7), half the columns at any time.
            base_brightness: -0.4,
            base_contrast: 1.17,
            flat: None,
            head_share: 1.0,
            gap_share: 0.0,
            change: Change::Random { rate: 1.8 },
            // Measured on Resurrections' opening (0:36, native 24 fps): a very saturated
            // green, not the bluer one Rezmason chose: background (0, 2, 0),
            // dim trail (5, 87, 5), trail (16, 178, 25), heads green-white
            // (180, 254, 170). The trail's values run 0 to about 0.77 here.
            palette: Palette::from_rgb(&[
                (0.0, [0.0, 2.0 / 255.0, 0.0]),
                (0.18, [5.0 / 255.0, 87.0 / 255.0, 5.0 / 255.0]),
                (0.5, [16.0 / 255.0, 178.0 / 255.0, 25.0 / 255.0]),
                (1.0, [130.0 / 255.0, 250.0 / 255.0, 140.0 / 255.0]),
            ]),
            head_color: [180.0 / 255.0, 254.0 / 255.0, 170.0 / 255.0],
            // A head's value is about 0.77; the halo adds the rest.
            head_intensity: 0.75,
            head_glow: 2.0,
            bloom_size: 0.4,
            bloom_levels: 5,
            bloom_strength: 0.7,
            trail_glow: 0.0,
            high_pass: 0.0,
            dither: 0.05,
            depth: Some(Depth {
                scale: 0.6,
                dim: 0.5,
            }),
            trace: None,
            intro: false,
            fall_in: true,
            flicker: crate::trace::FLICKER,
            renew: false,
            stammer: false,
            tear: false,
            lift: false,
            effects_3d_time: crate::lift::QUICK,
            tear_accel: crate::flight::TEAR_ACCEL,
            tear_time: crate::flight::TEAR_QUICK,
            flight: false,
            endless: false,
            golden: false,
            corridor: false,
            figure: true,
            effects: true,
            effect_every: crate::effects::SLOT,
            effect_only: 0,
        }
    }
}

impl Preset {
    /// As the showcase draws it: each look in its pure form, without
    /// effects and without the corridor's woman (they belong to the looks
    /// chosen on their own).
    pub fn in_showcase(mut self) -> Preset {
        self.effects = false;
        self.lift = false;
        self.figure = false;
        self.intro = false;
        self.fall_in = false;
        self
    }

    /// Whether the "3D effects" switch changes anything in this look.
    pub fn has_3d_effects(&self) -> bool {
        self.tear || self.lift
    }

    /// With the "3D effects" setting (our own, not the films': the
    /// flight's tear): off, the wall breaks up everywhere at once.
    pub fn with_3d(mut self, on: bool) -> Preset {
        self.tear &= on;
        self.lift &= on;
        self
    }

    /// Whether the Effects switch changes anything in this look: timed
    /// effects (squares, sweep, interference) or the trace's intro.
    pub fn has_effects(&self) -> bool {
        self.effects || self.intro
    }

    /// With the settings' effects: none when they are off (a look without
    /// effects stays without), else at `frequency`.
    pub fn with_effects(mut self, on: bool, frequency: crate::effects::Frequency) -> Preset {
        self.effects &= on;
        self.intro &= on;
        self.effect_every = frequency.slot();
        self
    }

    /// At `speed`: the drops' fall, the glyph changes and the trace's
    /// flicker scaled by its factor. The camera's flights, the effects and
    /// the trace's intro keep their timing.
    pub fn at_speed(mut self, speed: Speed) -> Preset {
        let k = speed.factor();
        // Our own 3D effects cross briskly as in the films, at their
        // calmer pace when calm.
        self.effects_3d_time = match speed {
            Speed::Film => crate::lift::QUICK,
            Speed::Calm => crate::lift::DURATION,
        };
        self.tear_time = match speed {
            Speed::Film => crate::flight::TEAR_QUICK,
            Speed::Calm => crate::lift::DURATION,
        };
        self.fall_speed *= k;
        self.flicker *= k;
        self.change = match self.change {
            Change::Cycle { rate } => Change::Cycle { rate: rate * k },
            Change::Random { rate } => Change::Random { rate: rate * k },
            Change::Synchronized {
                tick_hz,
                busy_share,
                busy_ticks,
                calm_ticks,
                blend,
            } => Change::Synchronized {
                tick_hz: tick_hz * k,
                busy_share,
                busy_ticks,
                calm_ticks,
                blend,
            },
        };
        self
    }
}

impl Preset {
    /// The trace program instead of the rain, after 1's opening and end:
    /// upright typewriter digits (the
    /// film's are Courier-like; Courier Prime, OFL), a bluer green than the
    /// rain (hue about 140°: mid (76, 163, 105), bright mint-white), bright
    /// digits glowing like heads, about 9 % of cells bright, some double
    /// exposures. `columns` counts trace cells (digit plus spacing).
    pub fn as_trace(mut self, failure_chance: f32) -> Preset {
        // Everything glows here: the widest bloom shows.
        self.bloom_levels = 5;
        let rgb = |r: f32, g: f32, b: f32| [r / 255.0, g / 255.0, b / 255.0];
        self.glyphs = GlyphSet::Ascii;
        self.effects = false;
        self.glyph_common = GlyphSet::Ascii.count();
        self.glyph_rare = 0.0;
        self.trace = Some(failure_chance);
        self.intro = true;
        self.fall_in = false;
        // The header's "(" and seven blocks of twelve (the last block's gap
        // is the right margin): six to eight bands in a still view.
        self.columns = 85.0;
        self.glyph_aspect = 1.0;
        self.edge_crop = 0.0;
        // The film's digits are thin Courier strokes; glow thickens them.
        self.stroke = 0.3;
        // Measured on frames of the film: strokes
        // (44, 180, 75)–(63, 173, 96), brightest (78, 250, 128)–(132, 255,
        // 179), a halo about (5, 35, 10), background (2, 4, 3).
        self.palette = Palette::from_rgb(&[
            (0.0, rgb(2.0, 4.0, 3.0)),
            (0.55, rgb(50.0, 178.0, 82.0)),
            (0.85, rgb(95.0, 250.0, 145.0)),
            (1.0, rgb(140.0, 255.0, 185.0)),
        ]);
        // Bright digits mint, readable, glowing (whiter blew them out).
        self.head_color = rgb(130.0, 225.0, 165.0);
        self.head_intensity = 1.0 / 0.6;
        self.head_glow = 2.0;
        // Unlike the rain, every trace digit carries a soft halo.
        self.trail_glow = 0.5;
        self.bloom_size = 0.6;
        self.bloom_strength = 0.75;
        self.high_pass = 0.0;
        self.depth = None;
        self
    }
}

impl Preset {
    /// Where the flight is at `t` seconds: the flight into 3D with its flat
    /// stages, or with `endless` the one that never lands.
    pub fn flight_at(&self, t: f32) -> crate::flight::FlightState {
        if self.endless {
            crate::flight::endless(t)
        } else {
            crate::flight::at(t, self.tear_time)
        }
    }

    /// The code as golden light, flying (3's Neo-vision of the machines and
    /// the Machine City: vertical streams of light, sparkles, a warm glow,
    /// white-gold cores; no readable glyphs). Colours measured on the
    /// golden title sequence (0:53): bright (250, 247, 168),
    /// mid (180, 136, 43), dark (79, 39, 4).
    pub fn as_golden(mut self) -> Preset {
        // Everything glows here: the widest bloom shows.
        self.bloom_levels = 5;
        let rgb = |r: f32, g: f32, b: f32| [r / 255.0, g / 255.0, b / 255.0];
        self.flight = true;
        self.golden = true;
        self.palette = Palette::from_rgb(&[
            (0.0, rgb(0.0, 0.0, 0.0)),
            (0.12, rgb(79.0, 39.0, 4.0)),
            (0.45, rgb(180.0, 136.0, 43.0)),
            (0.8, rgb(250.0, 247.0, 168.0)),
            (1.0, rgb(255.0, 255.0, 235.0)),
        ]);
        self.head_color = rgb(255.0, 250.0, 200.0);
        self.head_intensity = 1.6;
        self.head_glow = 3.0;
        // Everything glows: the light is the code.
        self.trail_glow = 1.0;
        self.bloom_strength = 1.0;
        self.bloom_size = 0.5;
        self.high_pass = 0.0;
        self.depth = None;
        self
    }
}

impl Preset {
    /// Neo-vision's corridor (1, 2:05:36–2:05:42): the walls densely covered
    /// in code, every column lit, the code itself glowing, long trails, no
    /// gaps; the film's own colours and glyphs otherwise.
    pub fn as_corridor(mut self) -> Preset {
        // Everything glows here: the widest bloom shows.
        self.bloom_levels = 5;
        self.corridor = true;
        self.fall_in = false;
        self.effects = false;
        self.depth = None;
        self.flat = None;
        self.gap_share = 0.0;
        self.head_share = 1.0;
        self.base_brightness = -0.15;
        self.drop_length = self.drop_length.max(1.2);
        self.trail_glow = 0.6;
        self.bloom_strength = 0.9;
        self.high_pass = 0.0;
        self
    }
}

/// Why a `--tune` override could not be applied.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TuneError {
    /// Not `key=value`.
    #[error("expected key=value, got {0:?}")]
    Syntax(String),
    /// No such number in a preset.
    #[error("no preset value named {0:?} (try: {1})")]
    Key(String, &'static str),
    /// The value is not a number.
    #[error("{0} wants a number, got {1:?}")]
    Value(String, String),
}

/// The preset values `--tune` can set.
const TUNABLE: &str = "columns, glyph_aspect, edge_crop, stroke, fall_speed, speed_min, drop_length, \
                       base_brightness, base_contrast, flat, head_share, gap_share, \
                       head_intensity, head_glow, bloom_size, bloom_levels, bloom_strength, trail_glow, high_pass, dither, \
                       head_r, head_g, head_b, failure, depth_scale, depth_dim, \
                       effects (0/1), effect_every (s), effect (1 squares, 3 sweep, 4 interference, 5 renew, 6 wave), intro (0/1), \
                       wave (0/1: the column wave, one after another), \
                       tear_accel (0 to 0.95: how much the flight's dissolve speeds up), \
                       tear_time (s: how long the flight's dissolve takes)";

impl Preset {
    /// Apply overrides like `head_glow=3,columns=50` (for tuning by eye;
    /// `flat=0` turns the flat brightness off).
    pub fn tune(&mut self, spec: &str) -> Result<(), TuneError> {
        for pair in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (key, value) = pair
                .split_once('=')
                .ok_or_else(|| TuneError::Syntax(pair.to_string()))?;
            let (key, value) = (key.trim(), value.trim());
            let v: f32 = value
                .parse()
                .map_err(|_| TuneError::Value(key.to_string(), value.to_string()))?;
            let slot = match key {
                "columns" => &mut self.columns,
                "glyph_aspect" => &mut self.glyph_aspect,
                "edge_crop" => &mut self.edge_crop,
                "stroke" => &mut self.stroke,
                "fall_speed" => &mut self.fall_speed,
                "speed_min" => &mut self.speed_min,
                "drop_length" => &mut self.drop_length,
                "base_brightness" => &mut self.base_brightness,
                "base_contrast" => &mut self.base_contrast,
                "flat" => {
                    self.flat = (v > 0.0).then_some(v);
                    continue;
                }
                "head_share" => &mut self.head_share,
                "gap_share" => &mut self.gap_share,
                "head_intensity" => &mut self.head_intensity,
                "head_glow" => &mut self.head_glow,
                "bloom_size" => &mut self.bloom_size,
                "bloom_levels" => {
                    self.bloom_levels = (v.max(3.0) as u32).min(5);
                    continue;
                }
                "bloom_strength" => &mut self.bloom_strength,
                "trail_glow" => &mut self.trail_glow,
                "high_pass" => &mut self.high_pass,
                "dither" => &mut self.dither,
                "failure" => match self.trace.as_mut() {
                    Some(chance) => chance,
                    None => continue,
                },
                "depth_scale" | "depth_dim" => {
                    let depth = self.depth.get_or_insert(Depth {
                        scale: 0.6,
                        dim: 0.0,
                    });
                    match key {
                        "depth_scale" => &mut depth.scale,
                        _ => &mut depth.dim,
                    }
                }
                "effects" => {
                    self.effects = v > 0.0;
                    continue;
                }
                "effect_every" => &mut self.effect_every,
                "tear_time" => {
                    self.tear_time = v.max(0.5);
                    continue;
                }
                "tear_accel" => {
                    self.tear_accel = v.clamp(0.0, 0.95);
                    continue;
                }
                "intro" => {
                    self.intro = v > 0.0;
                    continue;
                }
                "wave" => {
                    // One wave after another (the effects' forced kind).
                    self.lift = v > 0.0;
                    self.effect_only = if v > 0.0 {
                        crate::effects::Kind::Wave as u32
                    } else {
                        0
                    };
                    continue;
                }
                "effect" => {
                    self.effects = true;
                    self.effect_only = v.max(0.0) as u32;
                    continue;
                }
                "head_r" => &mut self.head_color[0],
                "head_g" => &mut self.head_color[1],
                "head_b" => &mut self.head_color[2],
                _ => return Err(TuneError::Key(key.to_string(), TUNABLE)),
            };
            *slot = v;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variations() {
        assert_eq!(
            variation_name(Film::One, Look::Trace),
            "1 (1999) \u{2013} Trace"
        );
        assert_eq!(
            variation_name(Film::Four, Look::Rain),
            "4 (2021) \u{2013} Default"
        );
        // Every film has its rain, its flight and its 3D; no pair twice.
        for film in FILMS {
            for look in [Look::Rain, Look::Flight, Look::Flight3d] {
                assert_eq!(VARIATIONS[variation_index(film, look)], (film, look));
            }
        }
        let unique: std::collections::HashSet<_> = VARIATIONS.iter().collect();
        assert_eq!(unique.len(), VARIATIONS.len());
        // A pair the list leaves out shows as that film's rain.
        assert_eq!(
            VARIATIONS[variation_index(Film::Two, Look::Corridor)],
            (Film::Two, Look::Rain)
        );
    }

    #[test]
    fn widest_bloom_only_where_it_shows() {
        // Measured: nothing in 2 and 3's rain; visible in 1, 4 and the
        // looks where everything glows.
        assert_eq!(Film::Two.preset().bloom_levels, 3);
        assert_eq!(Film::Three.preset().bloom_levels, 3);
        assert_eq!(Film::One.preset().bloom_levels, 5);
        assert_eq!(Film::Four.preset().bloom_levels, 5);
        for look in [Look::Trace, Look::Golden, Look::Corridor] {
            assert_eq!(Film::Two.preset_in(look).bloom_levels, 5, "{look:?}");
        }
    }

    #[test]
    fn the_showcase_shows_each_look_plain() {
        let corridor = Film::One.preset_in(Look::Corridor).in_showcase();
        assert!(!corridor.effects && !corridor.figure && corridor.corridor);
        assert!(Film::One.preset_in(Look::Corridor).figure);
        assert!(!Film::Two.preset_in(Look::Rain).in_showcase().effects);
    }

    #[test]
    fn calm_slows_the_rain_and_nothing_else() {
        for film in [Film::One, Film::Two, Film::Three, Film::Four] {
            for look in [Look::Rain, Look::Flight, Look::Trace, Look::Corridor] {
                let base = film.preset_in(look);
                assert_eq!(base.clone().at_speed(Speed::Film), base);
                let calm = base.clone().at_speed(Speed::Calm);
                let k = Speed::Calm.factor();
                assert!((calm.fall_speed - base.fall_speed * k).abs() < 1e-6);
                assert!((calm.flicker - base.flicker * k).abs() < 1e-6);
                let rate = |p: &Preset| match p.change {
                    Change::Cycle { rate } | Change::Random { rate } => rate,
                    Change::Synchronized { tick_hz, .. } => tick_hz,
                };
                assert!((rate(&calm) - rate(&base) * k).abs() < 1e-6);
                // Everything else as it was: the flights, effects, intro.
                let restored = Preset {
                    fall_speed: base.fall_speed,
                    flicker: base.flicker,
                    change: base.change,
                    effects_3d_time: base.effects_3d_time,
                    tear_time: base.tear_time,
                    ..calm
                };
                assert_eq!(restored, base, "{film:?} {look:?}");
            }
        }
        assert!(Speed::Calm.factor() < 1.0 && Speed::Calm.factor() > 0.3);
        // The 3D effects: brisk as in the films, calmer when calm.
        let film = Film::Two.preset_in(Look::Rain);
        assert_eq!(
            film.clone().at_speed(Speed::Film).effects_3d_time,
            crate::lift::QUICK
        );
        assert_eq!(
            film.at_speed(Speed::Calm).effects_3d_time,
            crate::lift::DURATION
        );
        const { assert!(crate::lift::QUICK < crate::lift::DURATION) };
    }

    #[test]
    fn the_3d_effects_switch_holds_the_tear() {
        for film in [Film::One, Film::Two, Film::Three, Film::Four] {
            for look in [Look::Flight, Look::Golden] {
                let p = film.preset_in(look);
                assert!(p.tear && p.has_3d_effects(), "{film:?} {look:?}");
                assert!(!p.with_3d(false).tear);
            }
            assert!(variation_has_3d_effects(film, Look::Flight));
            assert!(variation_has_3d_effects(film, Look::Showcase));
            // The rain has the column wave (not in the showcase).
            let rain = film.preset_in(Look::Rain);
            assert!(rain.lift && rain.has_3d_effects() && !rain.tear);
            assert!(!rain.clone().with_3d(false).lift && !rain.in_showcase().lift);
            assert!(variation_has_3d_effects(film, Look::Rain));
            // No wall to tear, no flat rain: the endless 3D looks and the rest.
            for look in [Look::Flight3d, Look::Golden3d, Look::Trace, Look::Corridor] {
                assert!(!film.preset_in(look).has_3d_effects(), "{film:?} {look:?}");
            }
        }
    }

    #[test]
    fn the_effects_switch_holds_the_traces_intro() {
        let trace = Film::One.preset_in(Look::Trace);
        assert!(!trace.effects && trace.intro && trace.has_effects());
        let freq = crate::effects::Frequency::default();
        assert!(!trace.clone().with_effects(false, freq).intro);
        assert!(!Film::One.preset_in(Look::Corridor).has_effects());
        assert!(Film::Two.preset_in(Look::Rain).has_effects());
    }

    #[test]
    fn effects_follow_the_settings() {
        use crate::effects::Frequency;
        let p = Film::One.preset_in(Look::Rain);
        assert!(p.effects && p.effect_every == crate::effects::SLOT);
        let off = p.clone().with_effects(false, Frequency::Often);
        assert!(!off.effects);
        let often = p.with_effects(true, Frequency::Often);
        assert!(often.effects && often.effect_every == Frequency::Often.slot());
        // Looks without effects stay without.
        assert!(
            !Film::One
                .preset_in(Look::Trace)
                .with_effects(true, Frequency::Often)
                .effects
        );
    }

    #[test]
    fn tuning() {
        let mut p = Film::Two.preset();
        p.tune("head_glow=3, columns=50,flat=0.3").unwrap();
        assert_eq!((p.head_glow, p.columns, p.flat), (3.0, 50.0, Some(0.3)));
        p.tune("flat=0").unwrap();
        assert_eq!(p.flat, None);
        assert!(matches!(p.tune("nope=1"), Err(TuneError::Key(..))));
        assert!(matches!(p.tune("columns"), Err(TuneError::Syntax(_))));
        assert!(matches!(p.tune("columns=x"), Err(TuneError::Value(..))));
    }

    #[test]
    fn the_rain_is_the_films_own() {
        let rain = Film::One.preset_in(Look::Rain);
        // The film's rain, renewing now and then.
        assert!(rain.renew);
        assert_eq!(
            Preset {
                renew: false,
                stammer: false,
                lift: false,
                ..rain.clone()
            },
            Film::One.preset()
        );
        // Renewing in the flat rain only.
        assert!(!Film::One.preset_in(Look::Flight).renew);
        assert!(!Film::One.preset_in(Look::Trace).renew);
    }

    #[test]
    fn numbers_round_trip() {
        for film in FILMS {
            assert_eq!(Film::from_number(film.number()), Some(film));
            assert_eq!(film.preset().film, film);
        }
        assert_eq!(Film::from_number(0), None);
        assert_eq!(Film::from_number(5), None);
    }

    #[test]
    fn presets_follow_the_research() {
        let one = Film::One.preset();
        assert_eq!(one.glyph_aspect, 0.9);
        assert_eq!(one.head_share, 0.2);
        assert!(matches!(one.change, Change::Synchronized { .. }));
        // 2 and 3 share the rain but for 3's greener heads.
        let (two, three) = (Film::Two.preset(), Film::Three.preset());
        assert_ne!(two.head_color, three.head_color);
        assert_eq!(
            Preset {
                film: Film::Two,
                head_color: two.head_color,
                ..three
            },
            two
        );
        assert!(matches!(two.change, Change::Cycle { .. }));
        let four = Film::Four.preset();
        assert_eq!(four.glyphs.count(), 135);
        assert_eq!(four.columns, 70.0);
    }
}
