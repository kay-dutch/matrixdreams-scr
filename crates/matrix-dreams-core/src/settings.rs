//! User settings, kept between runs in a small TOML file (the NoSignal
//! pattern: every field has a default, unknown keys are ignored, `version`
//! records the layout for migrations later).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::effects::Frequency;
use crate::film::{Film, Look, Preset, Speed};
use crate::pace::Smoothness;

/// The settings file's layout version.
pub const VERSION: u32 = 2;

/// Everything the settings dialog edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Layout version of the file.
    pub version: u32,
    /// Which film's rain: "1" to "4".
    pub film: Film,
    /// "rain", "trace" (1's trace program, now and then ending in SYSTEM
    /// FAILURE) or "flight" (the rain, now and then flying into 3D), and
    /// the other looks of [`Look`].
    pub look: Look,
    /// Effects now and then (squares, sweeps, interference), in
    /// the looks that have them.
    pub effects: bool,
    /// How often effects come.
    pub effect_frequency: Frequency,
    /// How smooth to draw: 30 frames a second, 60 in continuous motion
    /// when the machine can spare it, or 60 (see `pace`). Replaced `fps`
    /// in version 2; an old file's `fps` is ignored.
    pub smoothness: Smoothness,
    /// Our own 3D effects (not the films'): the flight's wall tearing open.
    /// Added after version 2 without a layout change: a file without it
    /// has them on.
    #[serde(default = "on")]
    pub effects_3d: bool,
    /// How fast the rain moves: as in the films, or calm (see `Speed`).
    /// Added after version 2 without a layout change: a file without it
    /// keeps the films' pace.
    pub speed: Speed,
    /// Which screens run it, counted left to right (then top to bottom)
    /// as the desktop lays them out; screens past the end of the list are
    /// on, and an empty list is every screen. At least one is on: all off
    /// is repaired to the first on.
    pub monitors: Vec<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: VERSION,
            film: Film::Two,
            look: Look::Flight,
            effects: true,
            effect_frequency: Frequency::Normal,
            smoothness: Smoothness::Fps30,
            speed: Speed::Film,
            effects_3d: true,
            monitors: Vec::new(),
        }
    }
}

fn on() -> bool {
    true
}

/// Which of `connected` screens (left to right) run it, for a `monitors`
/// list as in [`Settings::monitors`]: as ticked (screens past the list's
/// end on), but if none of them is (the ticked ones are not connected now,
/// say the laptop without its monitors), the first does, as Save does with
/// none ticked.
pub fn screens_on(monitors: &[bool], connected: usize) -> Vec<bool> {
    let mut on: Vec<bool> = (0..connected)
        .map(|i| monitors.get(i).copied().unwrap_or(true))
        .collect();
    if !on.iter().any(|&o| o)
        && let Some(first) = on.first_mut()
    {
        *first = true;
    }
    on
}

/// Why settings could not be saved.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SettingsError {
    /// No settings directory could be determined on this system.
    #[error("no settings directory on this system")]
    NoDirectory,
    /// The file or its directory could not be written.
    #[error("could not write {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The settings could not be encoded.
    #[error("could not encode settings: {0}")]
    Encode(#[from] toml::ser::Error),
}

impl Settings {
    /// Where the settings live: `~/Library/Application Support/MatrixDreams`
    /// on macOS, `%APPDATA%\MatrixDreams` on Windows,
    /// `$XDG_CONFIG_HOME/matrix-dreams` (or `~/.config/matrix-dreams`)
    /// elsewhere.
    pub fn path() -> Option<PathBuf> {
        Self::path_named("MatrixDreams", "matrix-dreams")
    }

    fn path_named(name: &str, unix_name: &str) -> Option<PathBuf> {
        let dir = if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|h| {
                PathBuf::from(h)
                    .join("Library/Application Support")
                    .join(name)
            })
        } else if cfg!(windows) {
            std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(name))
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .map(|c| c.join(unix_name))
        }?;
        Some(dir.join("settings.toml"))
    }

    /// Load the saved settings, or the defaults when there is no file. A
    /// file that cannot be read or parsed is logged and treated as absent.
    pub fn load() -> Self {
        match Self::path() {
            Some(path) if path.exists() => Self::load_from(&path),
            _ => Self::default(),
        }
    }

    /// Load from a specific file (see [`Settings::load`]).
    pub fn load_from(path: &std::path::Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).unwrap_or_else(|e| {
                tracing::warn!(path = %path.display(), error = %e, "settings file is not valid; using defaults");
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "could not read settings; using defaults");
                Self::default()
            }
        }
    }

    /// Parse the TOML text of a settings file. The result is normalised
    /// (see [`Settings::normalized`]).
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str::<Self>(text).map(Self::normalized)
    }

    /// A copy with impossible choices repaired, at the current layout
    /// version (version 1's `fps` needs nothing: it is ignored).
    pub fn normalized(mut self) -> Self {
        self.version = VERSION;
        if !self.monitors.is_empty() && !self.monitors.iter().any(|&on| on) {
            // Every screen off would be no screen saver at all.
            self.monitors[0] = true;
        }
        self
    }

    /// How the chosen film and look are shown, with the effects settings.
    pub fn preset(&self) -> Preset {
        self.preset_for(self.film, self.look)
    }

    /// `film` in `look` with these settings' effects (for keys that switch
    /// film or look while running).
    pub fn preset_for(&self, film: Film, look: Look) -> Preset {
        film.preset_in(look)
            .with_effects(self.effects, self.effect_frequency)
            .with_3d(self.effects_3d)
            .at_speed(self.speed)
    }

    /// What to draw `t` seconds after the start: the chosen look on the
    /// start's clock, or the showcase's layers (see `showcase::layers`).
    /// 1's rain ripples once it has fallen in, wherever it starts
    /// (`showcase::ripple_after`).
    pub fn layers(&self, t: f32) -> Vec<crate::showcase::Layer> {
        if self.look == Look::Showcase {
            crate::showcase::layers(t)
        } else {
            vec![crate::showcase::Layer {
                film: self.film,
                look: self.look,
                time: t,
                alpha: 1.0,
                title: None,
                ripple: if (self.film, self.look) == (Film::One, Look::Rain) {
                    crate::showcase::ripple_after(t)
                } else {
                    None
                },
            }]
        }
    }

    /// The preset for one of [`Settings::layers`]: in the showcase, the
    /// look in its pure form (`Preset::in_showcase`).
    pub fn layer_preset(&self, layer: &crate::showcase::Layer) -> Preset {
        let preset = self.preset_for(layer.film, layer.look);
        if self.look == Look::Showcase {
            preset.in_showcase()
        } else {
            preset
        }
    }

    /// Whether screen `index` (left to right) runs it.
    pub fn monitor_on(&self, index: usize) -> bool {
        self.monitors.get(index).copied().unwrap_or(true)
    }

    /// Which of `connected` screens (left to right) run it: see
    /// [`screens_on`].
    pub fn screens_on(&self, connected: usize) -> Vec<bool> {
        screens_on(&self.monitors, connected)
    }

    /// Encode as TOML, with a comment explaining the keys (for editing
    /// the file by hand where there is no dialog).
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        let body = toml::to_string_pretty(self)?;
        Ok(format!(
            "# Matrix Dreams settings. Keys:\n\
             #   film      \"1\" The Matrix, \"2\" Reloaded, \"3\" Revolutions, \"4\" Resurrections\n\
             #   look      \"rain\", \"trace\" (1's trace program),\n\
             #             \"flight\" (the rain, flying into 3D)\n\
             #             \"golden\" (the flight as golden light) or \"corridor\"\n\
             #             (Neo-vision: a corridor of code)\n\
             #   effects   true or false: squares, sweeps, interference\n\
             #   effect_frequency  \"rare\", \"normal\" or \"often\"\n\
             #   smoothness  frame rate: \"10\", \"15\", \"30\" (default), \"60\", or \"auto\"\n\
             #             (60 in 3D motion when idle, on mains power and cool; else 30)\n\
             #   monitors  [true, false, ...] per screen left to right (missing = on)\n\n{body}"
        ))
    }

    /// Write the settings file, creating its directory. What is written is
    /// normalised (see [`Settings::normalized`]).
    pub fn save(&self) -> Result<(), SettingsError> {
        let path = Self::path().ok_or(SettingsError::NoDirectory)?;
        self.save_to(&path)
    }

    /// Write to a specific file (see [`Settings::save`]).
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), SettingsError> {
        let io = |source| SettingsError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        std::fs::write(path, self.clone().normalized().to_toml()?).map_err(io)?;
        tracing::info!(path = %path.display(), "settings saved");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::film::FILMS;

    #[test]
    fn lenient_parsing_and_normalisation() {
        // A file from before the 3D effects has them on; off stays off.
        assert!(Settings::parse("film = \"2\"").unwrap().effects_3d);
        assert!(!Settings::parse("effects_3d = false").unwrap().effects_3d);
        // The operator look, retired, reads as the rain: the rest of the
        // file still counts.
        let s = Settings::parse("film = \"1\"\nlook = \"operator\"\neffects = false").unwrap();
        assert_eq!((s.film, s.look, s.effects), (Film::One, Look::Rain, false));
        assert_eq!(
            Settings::parse("look = \"trace-failure\"").unwrap().look,
            Look::Trace
        );
        let s = Settings::parse("film = \"4\"\nfps = 999\nmonitors = [false, false]\nextra = 1")
            .unwrap();
        assert_eq!(s.film, Film::Four);
        assert_eq!(s.version, VERSION);
        // Version 1's `fps` is gone: the default frame rate instead.
        assert_eq!(s.smoothness, Smoothness::Fps30);
        assert_eq!(
            Settings::parse("smoothness = \"10\"").unwrap().smoothness,
            Smoothness::Fps10
        );
        assert_eq!(
            Settings::parse("smoothness = \"auto\"").unwrap().smoothness,
            Smoothness::Auto
        );
        assert_eq!(s.monitors, vec![true, false]);
        assert!(s.monitor_on(0) && !s.monitor_on(1) && s.monitor_on(5));
        assert!(Settings::parse("film = \"7\"").is_err());
        let s = Settings::parse("effects = false\neffect_frequency = \"often\"").unwrap();
        assert!(!s.effects && s.effect_frequency == Frequency::Often);
        assert!(!s.preset().effects);
        assert_eq!(Settings::parse("").unwrap(), Settings::default());
    }

    #[test]
    fn a_ticked_screen_not_connected_leaves_the_first_running() {
        let s = Settings {
            monitors: vec![false, true, true],
            ..Settings::default()
        };
        // All three connected: as ticked.
        assert_eq!(s.screens_on(3), vec![false, true, true]);
        // Only the first connected: it runs rather than nothing.
        assert_eq!(s.screens_on(1), vec![true]);
        // More connected than the list: the new ones are on.
        assert_eq!(s.screens_on(4), vec![false, true, true, true]);
        assert!(s.screens_on(0).is_empty());
    }

    #[test]
    fn saving_with_every_screen_off_saves_the_first_on() {
        // The dialogs let any screen be ticked or unticked, then save: with
        // none ticked, the first is saved on, the others as they were.
        let off = Settings {
            monitors: vec![false, false, false],
            ..Settings::default()
        };
        assert_eq!(off.clone().normalized().monitors, vec![true, false, false]);
        let some = Settings {
            monitors: vec![false, true, false],
            ..Settings::default()
        };
        assert_eq!(some.clone().normalized().monitors, vec![false, true, false]);
        let dir =
            std::env::temp_dir().join(format!("matrix-dreams-settings-off-{}", std::process::id()));
        let path = dir.join("settings.toml");
        off.save_to(&path).unwrap();
        assert_eq!(
            Settings::load_from(&path).monitors,
            vec![true, false, false]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn films_one_rain_ripples_once_it_has_fallen_in() {
        let one = Settings {
            film: Film::One,
            look: Look::Rain,
            ..Settings::default()
        };
        let ripple = |s: &Settings, t: f32| s.layers(t)[0].ripple;
        assert_eq!(ripple(&one, crate::showcase::CHANGE - 0.1), None);
        assert_eq!(ripple(&one, crate::showcase::CHANGE), Some(0.0));
        assert!(ripple(&one, crate::showcase::CHANGE + 2.0).is_some());
        assert_eq!(
            ripple(&one, crate::showcase::CHANGE + crate::title::WAVE),
            None
        );
        // Not the other looks or films.
        for (film, look) in [(Film::Two, Look::Rain), (Film::One, Look::Trace)] {
            let other = Settings {
                film,
                look,
                ..Settings::default()
            };
            assert!((0..200).all(|i| ripple(&other, i as f32 * 0.1).is_none()));
        }
    }

    #[test]
    fn every_default_is_a_decision_and_files_round_trip() {
        // Changing a default is a no-op for anyone with a saved file; this
        // test is here to make that choice deliberate.
        let d = Settings::default();
        assert_eq!(d.version, 2);
        assert_eq!(d.film, Film::Two);
        assert_eq!(d.look, Look::Flight);
        assert_eq!(d.smoothness, Smoothness::Fps30);
        assert_eq!(d.speed, Speed::Film);
        assert!(d.effects_3d);
        assert!(d.effects);
        assert_eq!(d.effect_frequency, Frequency::Normal);
        assert!(d.monitors.is_empty());
        let dir = std::env::temp_dir().join(format!(
            "matrix-dreams-settings-test-{}",
            std::process::id()
        ));
        let path = dir.join("settings.toml");
        for film in FILMS {
            let s = Settings {
                film,
                speed: Speed::Calm,
                monitors: vec![true, false, true],
                ..Settings::default()
            };
            s.save_to(&path).unwrap();
            assert_eq!(Settings::load_from(&path), s);
        }
        assert_eq!(
            Settings::load_from(&dir.join("missing.toml")),
            Settings::default()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
