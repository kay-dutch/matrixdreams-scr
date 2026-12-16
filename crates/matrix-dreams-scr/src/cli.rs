//! Command line, including the Windows screensaver conventions.
//! Adapted from drivey-scr / NoSignal (MIT; portions copyright (c) 2026
//! kay-dutch).

use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, ValueEnum};
use matrix_dreams_core::Settings;
use matrix_dreams_core::film::{Film, Look, Speed};
use matrix_dreams_core::pace::Smoothness;

/// How the rain is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LookArg {
    /// The rain itself, crisp.
    // "operator", a look of its own for a while, may still be saved in the
    // screensaver's arguments (`present::saved_args`): it reads as this.
    #[value(alias = "operator")]
    Rain,
    /// 1's trace program: each screen traces a number, then another; now
    /// and then SYSTEM FAILURE.
    Trace,
    /// The rain, now and then breaking up into 3D for a flight through it.
    Flight,
    /// The flight, with the code as golden light (3's Neo-vision).
    Golden,
    /// In 3D all the time: the flight without its flat stages.
    #[value(name = "3d")]
    Flight3d,
    /// The golden light in 3D all the time.
    #[value(name = "golden-3d")]
    Golden3d,
    /// Neo-vision (1): an endless corridor of code, walked slowly down.
    Corridor,
    /// Every look in turn, round and round.
    Showcase,
}

impl From<LookArg> for Look {
    fn from(l: LookArg) -> Look {
        match l {
            LookArg::Rain => Look::Rain,
            LookArg::Trace => Look::Trace,
            LookArg::Flight => Look::Flight,
            LookArg::Golden => Look::Golden,
            LookArg::Flight3d => Look::Flight3d,
            LookArg::Golden3d => Look::Golden3d,
            LookArg::Corridor => Look::Corridor,
            LookArg::Showcase => Look::Showcase,
        }
    }
}

/// How smooth to draw (see `matrix_dreams_core::pace`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SmoothnessArg {
    /// 10 frames a second.
    #[value(name = "10")]
    Ten,
    /// 15 frames a second.
    #[value(name = "15")]
    Fifteen,
    /// 30 frames a second (the default).
    #[value(name = "30")]
    Thirty,
    /// 60 in continuous motion when the machine is free, else 30.
    Auto,
    /// 60 frames a second.
    #[value(name = "60")]
    Sixty,
}

impl From<SmoothnessArg> for Smoothness {
    fn from(s: SmoothnessArg) -> Smoothness {
        match s {
            SmoothnessArg::Ten => Smoothness::Fps10,
            SmoothnessArg::Fifteen => Smoothness::Fps15,
            SmoothnessArg::Thirty => Smoothness::Fps30,
            SmoothnessArg::Auto => Smoothness::Auto,
            SmoothnessArg::Sixty => Smoothness::Fps60,
        }
    }
}

/// How fast the rain moves (see `matrix_dreams_core::film::Speed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SpeedArg {
    /// As in the films (the default).
    Film,
    /// Calmer: the rain at 0.6 of the films' pace.
    Calm,
}

impl From<SpeedArg> for Speed {
    fn from(s: SpeedArg) -> Speed {
        match s {
            SpeedArg::Film => Speed::Film,
            SpeedArg::Calm => Speed::Calm,
        }
    }
}

/// How the program was asked to run.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    /// Full screen on every monitor, exit on any input.
    Saver,
    /// `n` small windows, one simulated monitor each, for development.
    Test(usize),
    /// One resizable window.
    Window,
    /// Render one frame to a PNG without opening a window.
    Dump {
        /// Output file.
        path: PathBuf,
    },
    /// Render `--seconds` of frames as raw BGRA to a file or stdout (`-`),
    /// for `scripts/bgra2mp4.swift`.
    Record {
        /// Output file, or `-` for stdout.
        path: PathBuf,
    },
    /// Render frames offscreen as fast as the GPU allows and report the
    /// time per frame.
    Bench(u32),
    /// Windows screensaver preview inside the control panel's window.
    Preview(isize),
    /// The settings (a dialog on Windows later; for now, the file).
    Configure {
        /// The window handle from `/c:hwnd`.
        parent: Option<isize>,
    },
}

/// Matrix Dreams: the code rain of the Matrix films as a screensaver.
#[derive(Debug, Parser)]
#[command(name = "matrix-dreams-scr", version, about, long_about = None)]
pub struct Cli {
    /// Run full screen on every monitor and exit on any key or mouse
    /// movement (this is what a screensaver host does; also the default).
    #[arg(short = 's', long)]
    pub saver: bool,

    /// Open N small windows, one per simulated monitor, side by side as
    /// one desktop, to try the multi-monitor behaviour on a single screen.
    #[arg(short = 't', long, value_name = "N")]
    pub test: Option<usize>,

    /// Open one resizable window.
    #[arg(short = 'w', long)]
    pub window: bool,

    /// Render one frame to this PNG file instead of opening a window.
    #[arg(long, value_name = "FILE")]
    pub dump: Option<PathBuf>,

    /// Render `--seconds` of frames at `--fps` (default 30) from the
    /// start, offscreen, as raw 32-bit BGRA to this file or `-` (stdout),
    /// for scripts/bgra2mp4.swift.
    #[arg(long, value_name = "FILE")]
    pub record: Option<PathBuf>,

    /// Render this many frames offscreen at `--size`, back to back from
    /// `--seconds` on the clock, and log the time per frame (the GPU's
    /// cost when busy; with MATRIX_DREAMS_GPU_TIMING=1 also per pass).
    #[arg(long, value_name = "FRAMES")]
    pub bench: Option<u32>,

    /// Show the settings file and its contents.
    #[arg(long)]
    pub configure: bool,

    /// Save the settings given on this command line so every later run
    /// uses them, and exit.
    #[arg(long)]
    pub save: bool,

    /// Which film's rain: 1 The Matrix, 2 Reloaded, 3 Revolutions, 4
    /// Resurrections (saved setting, default 2).
    #[arg(long, value_name = "1-4", value_parser = parse_film)]
    pub film: Option<Film>,

    /// How the rain is shown (saved setting, default flight).
    #[arg(long, value_enum)]
    pub look: Option<LookArg>,

    /// Frame rate: 10, 15, 30, auto or 60 (saved setting, default 30).
    #[arg(long, value_enum)]
    pub smoothness: Option<SmoothnessArg>,

    /// Our own 3D effects, on or off: the flight's wall tearing open
    /// (saved setting, default on).
    #[arg(long = "effects-3d", value_name = "on|off", value_parser = parse_switch)]
    pub effects_3d: Option<bool>,

    /// How fast the rain moves: film (as in the films) or calm (saved
    /// setting, default film).
    #[arg(long, value_enum)]
    pub speed: Option<SpeedArg>,

    /// A fixed frame rate instead of the smoothness, for trying things
    /// (0 = every display refresh); with --record the video's rate
    /// (default 30). Not saved.
    #[arg(long, value_name = "FPS")]
    pub fps: Option<u32>,

    /// Which screens run it, left to right, e.g. `on,off,on` (saved
    /// setting; screens past the end of the list are on, and at least one
    /// is always on).
    #[arg(long, value_name = "on,off,...", value_delimiter = ',', value_parser = parse_switch)]
    pub monitors: Option<Vec<bool>>,

    /// Override preset values for tuning by eye, e.g.
    /// `head_glow=3,columns=50` (applies to every film shown).
    #[arg(long, value_name = "KEY=VALUE,...")]
    pub tune: Option<String>,

    /// Window or dump size in pixels, WIDTHxHEIGHT.
    #[arg(long, default_value = "1280x720", value_parser = parse_size)]
    pub size: (u32, u32),

    /// With --dump: a desktop of several screens instead of one, each
    /// WIDTHxHEIGHT+X+Y in points (e.g. 1280x720+0+0,1280x720+0+720 for one
    /// above the other), drawn where they sit in one picture. The first
    /// is the primary one, which sets the glyph size.
    #[arg(long, value_delimiter = ',', value_parser = parse_screen)]
    pub screens: Option<Vec<(f64, f64, f64, f64)>>,

    /// With --dump: pixels per point, as on a Retina display (2).
    #[arg(long, default_value_t = 1.0, value_name = "SCALE")]
    pub scale: f64,

    /// Random seed for the rain (default: from the clock).
    #[arg(long)]
    pub seed: Option<u64>,

    /// With --dump: the time on the rain's clock, in seconds; with
    /// --record: how many seconds to record.
    #[arg(long, default_value_t = 20.0, value_name = "SECS")]
    pub seconds: f64,

    /// Quit after this many seconds (any windowed mode).
    #[arg(long, value_name = "SECS")]
    pub exit_after: Option<f64>,

    /// In window or test mode, save what each window shows after this
    /// many seconds to matrix-dreams-<n>.png in the current directory
    /// (pressing `s` does the same at any time).
    #[arg(long, value_name = "SECS")]
    pub snapshot_after: Option<f64>,
}

fn parse_film(s: &str) -> Result<Film, String> {
    s.trim()
        .parse::<u8>()
        .ok()
        .and_then(Film::from_number)
        .ok_or_else(|| format!("expected a film number 1 to 4, got {s:?}"))
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("expected WIDTHxHEIGHT, got {s}"))?;
    let w: u32 = w.trim().parse().map_err(|e| format!("bad width: {e}"))?;
    let h: u32 = h.trim().parse().map_err(|e| format!("bad height: {e}"))?;
    if w == 0 || h == 0 {
        return Err("size must be positive".into());
    }
    if w > 16_384 || h > 16_384 {
        return Err("size must be at most 16384x16384".into());
    }
    Ok((w, h))
}

/// `WIDTHxHEIGHT+X+Y` (X and Y may be negative: `+-500`) as
/// `(x, y, width, height)`.
fn parse_screen(s: &str) -> Result<(f64, f64, f64, f64), String> {
    let mut parts = s.trim().split('+');
    let (w, h) = parse_size(parts.next().unwrap_or_default())?;
    let mut at = || -> Result<f64, String> {
        parts
            .next()
            .ok_or_else(|| format!("expected WIDTHxHEIGHT+X+Y, got {s}"))?
            .trim()
            .parse::<f64>()
            .map_err(|e| format!("bad position in {s}: {e}"))
    };
    let (x, y) = (at()?, at()?);
    Ok((x, y, f64::from(w), f64::from(h)))
}

/// Clamp a seconds value from the command line to something `Duration`
/// accepts: finite, at least 0, at most a day.
fn secs(v: f64) -> Option<Duration> {
    v.is_finite()
        .then(|| Duration::from_secs_f64(v.clamp(0.0, 86_400.0)))
}

/// `on`/`off` (also `true`/`false`, `1`/`0`, `yes`/`no`).
fn parse_switch(s: &str) -> Result<bool, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        other => Err(format!("expected on or off, got {other:?}")),
    }
}

/// Windows passes `/s`, `/c[:hwnd]` or `/p hwnd` (also `/p:hwnd`) to a
/// `.scr`. Returns the mode if the arguments follow that convention.
pub fn windows_saver_args(args: &[String]) -> Option<Mode> {
    let first = args.first()?;
    if !first.starts_with('/') || first.len() < 2 {
        return None;
    }
    let body = &first[1..];
    let (flag, inline) = match body.split_once(':') {
        Some((f, v)) => (f, Some(v)),
        None => (body, None),
    };
    let value = inline.map(str::to_string).or_else(|| args.get(1).cloned());
    let parse_hwnd = |v: Option<String>| {
        v.and_then(|v| v.trim().parse::<isize>().ok())
            .filter(|h| *h != 0)
    };
    match flag.to_ascii_lowercase().as_str() {
        "s" => Some(Mode::Saver),
        "p" | "l" => parse_hwnd(value).map(Mode::Preview),
        "c" | "a" => Some(Mode::Configure {
            parent: parse_hwnd(inline.map(str::to_string)),
        }),
        _ => None,
    }
}

impl Cli {
    /// The saved settings with this command line's overrides applied.
    pub fn settings(&self, saved: Settings) -> Settings {
        let mut s = saved;
        if let Some(film) = self.film {
            s.film = film;
        }
        if let Some(look) = self.look {
            s.look = look.into();
        }
        if let Some(smoothness) = self.smoothness {
            s.smoothness = smoothness.into();
        }
        if let Some(speed) = self.speed {
            s.speed = speed.into();
        }
        if let Some(on) = self.effects_3d {
            s.effects_3d = on;
        }
        if let Some(monitors) = &self.monitors {
            s.monitors = monitors.clone();
        }
        s.normalized()
    }

    /// The mode the arguments ask for.
    pub fn mode(&self) -> Mode {
        if self.configure {
            return Mode::Configure { parent: None };
        }
        if let Some(path) = &self.record {
            return Mode::Record { path: path.clone() };
        }
        if let Some(frames) = self.bench {
            return Mode::Bench(frames.max(1));
        }
        if let Some(path) = &self.dump {
            return Mode::Dump { path: path.clone() };
        }
        if let Some(n) = self.test {
            return Mode::Test(n.max(1));
        }
        if self.window {
            return Mode::Window;
        }
        Mode::Saver
    }

    /// How long to run, if limited.
    pub fn exit_after(&self) -> Option<Duration> {
        self.exit_after.and_then(secs)
    }

    /// When to take the snapshot, if asked.
    pub fn snapshot_after(&self) -> Option<Duration> {
        self.snapshot_after.and_then(secs)
    }

    /// The seed, from the clock when not given.
    pub fn seed(&self) -> u32 {
        let seed = self.seed.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_millis() as u64)
        });
        (seed ^ (seed >> 32)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn windows_conventions() {
        assert_eq!(windows_saver_args(&args(&["/s"])), Some(Mode::Saver));
        assert_eq!(windows_saver_args(&args(&["/S"])), Some(Mode::Saver));
        assert_eq!(
            windows_saver_args(&args(&["/c"])),
            Some(Mode::Configure { parent: None })
        );
        assert_eq!(
            windows_saver_args(&args(&["/c:1234"])),
            Some(Mode::Configure { parent: Some(1234) })
        );
        assert_eq!(
            windows_saver_args(&args(&["/p", "4242"])),
            Some(Mode::Preview(4242))
        );
        assert_eq!(
            windows_saver_args(&args(&["/p:4242"])),
            Some(Mode::Preview(4242))
        );
        assert_eq!(windows_saver_args(&args(&["--test", "2"])), None);
        assert_eq!(windows_saver_args(&args(&["-s", "--seed", "1"])), None);
        assert_eq!(windows_saver_args(&args(&[])), None);
    }

    #[test]
    fn modes_films_and_settings() {
        let cli = Cli::parse_from(["matrix-dreams-scr", "--dump", "x.png", "--size", "320x240"]);
        assert_eq!(
            cli.mode(),
            Mode::Dump {
                path: "x.png".into()
            }
        );
        assert_eq!(cli.size, (320, 240));
        assert!(parse_size("640").is_err());
        assert_eq!(
            parse_screen("2560x1440+-500+-1440"),
            Ok((-500.0, -1440.0, 2560.0, 1440.0))
        );
        assert!(parse_screen("10x10+3").is_err());
        assert_eq!(Cli::parse_from(["matrix-dreams-scr"]).mode(), Mode::Saver);
        assert_eq!(
            Cli::parse_from(["matrix-dreams-scr", "--test", "0"]).mode(),
            Mode::Test(1)
        );
        let cli = Cli::parse_from(["matrix-dreams-scr", "--film", "4", "--monitors", "off,off"]);
        let s = cli.settings(Settings::default());
        assert_eq!(s.film, Film::Four);
        assert_eq!(s.monitors, vec![true, false]);
        assert!(Cli::try_parse_from(["matrix-dreams-scr", "--film", "5"]).is_err());
        assert_eq!(
            Cli::parse_from(["matrix-dreams-scr", "--seed", "4"]).seed(),
            4
        );
    }

    #[test]
    fn the_retired_operator_look_reads_as_the_rain() {
        // Saved screensaver arguments may still name it.
        let cli = Cli::parse_from(["matrix-dreams-scr", "--look", "operator"]);
        assert_eq!(cli.look, Some(LookArg::Rain));
        let s = cli.settings(Settings {
            film: Film::One,
            look: Look::Flight,
            ..Settings::default()
        });
        assert_eq!((s.film, s.look), (Film::One, Look::Rain));
        // Not offered any more.
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("corridor") && !help.contains("operator"));
    }
}
