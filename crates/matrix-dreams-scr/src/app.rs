//! The windowed modes on winit 0.30: full screen on every monitor (the
//! saver), `--test N` small windows, one window, or the Windows preview.
//!
//! One GPU device, one clock and one seed serve every window. Each window
//! knows where its screen sits on the desktop (in logical points), and
//! that is all a screen needs to show its part of the one rain that
//! covers the whole desktop (see `matrix_dreams_core::world`).
//!
//! Adapted from drivey-scr's `App`, itself from NoSignal (MIT; portions
//! copyright (c) 2026 kay-dutch).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use matrix_dreams_core::Settings;
use matrix_dreams_core::film::{FILMS, Film, Look, Preset};
use matrix_dreams_core::machine::Machine;
use matrix_dreams_core::pace::{self, Smoothness};
use matrix_dreams_core::showcase;
use matrix_dreams_core::world::{Rect, World};
use matrix_dreams_gpu::{DUMP_FORMAT, Frame, Gpu, Renderer, render_to_rgba};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::monitor::MonitorHandle;
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId, WindowLevel};

use crate::cli::Mode;
use crate::{power, present, priority};

/// What to run and how.
#[derive(Debug, Clone)]
pub struct Options {
    /// Saver, test windows, one window or the Windows preview.
    pub mode: Mode,
    /// Which film's rain.
    pub film: Film,
    /// How the rain is shown.
    pub look: Look,
    /// The settings (for the effects; film and look above can change
    /// with keys).
    pub settings: Settings,
    /// Preset overrides from `--tune`.
    pub tune: Option<String>,
    /// The world's seed.
    pub seed: u32,
    /// Quit after this long.
    pub exit_after: Option<Duration>,
    /// Save PNGs of every window after this long.
    pub snapshot_after: Option<Duration>,
    /// Size of the single window.
    pub size: (u32, u32),
    /// How smooth to draw (see `matrix_dreams_core::pace`).
    pub smoothness: Smoothness,
    /// A fixed frame rate instead (`--fps`; 0 = every display refresh).
    pub fixed_fps: Option<u32>,
    /// Which screens run it, left to right (see `Settings::monitors`).
    pub monitors: Vec<bool>,
}

/// Where a window's screen sits in the world.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// A real monitor: its rectangle in logical points.
    Monitor(Rect),
    /// A test window, tiled three to a row with no gaps, as monitors of
    /// one desktop would be: its corner in the world, in physical pixels.
    Tile(u32, u32),
    /// The only screen.
    Alone,
}

/// One window with its surface.
struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    place: Place,
    /// Whether the last configure succeeded; an unconfigured surface is
    /// configured again before drawing, never drawn (wgpu panics).
    configured: bool,
    /// Whether the window system says the window cannot be seen.
    hidden: bool,
}

/// A graphics API refused a window's surface: try the next one.
#[derive(Debug)]
struct SurfaceRefused(wgpu::Backend);

impl std::fmt::Display for SurfaceRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the {:?} backend refused the window's surface", self.0)
    }
}

impl std::error::Error for SurfaceRefused {}

/// The winit application.
pub struct App {
    options: Options,
    instance: wgpu::Instance,
    gpu: Option<Gpu>,
    screens: Vec<Screen>,
    /// Index of the screen that sets the cell size (the primary display).
    reference: usize,
    preset: Preset,
    /// The showcase's looks' presets (with `--tune`), built once: a frame
    /// asks for one or two of them, on every screen.
    showcase_presets: Vec<((Film, Look), Preset)>,
    /// When the film last changed, for the fade-in.
    switched: Instant,
    started: Instant,
    /// Where the rain's clock counts from: the start, or the last fresh
    /// start after a long pause (see `fresh_start`).
    epoch: Instant,
    /// When nothing became visible (all windows hidden, the displays off),
    /// while it lasts.
    unseen_since: Option<Instant>,
    /// The rain's clock for the frames being drawn: snapped to the frame
    /// grid (see `advance`).
    clock: f64,
    /// The display's refreshes per second (the reference screen's).
    refresh_hz: f32,
    /// Shared with the pacing thread.
    pace: Arc<Pace>,
    machine: Machine,
    frames: u64,
    /// Of those, frames drawn because the system asked for a repaint.
    repaints: u64,
    cursor_origin: Option<(f64, f64)>,
    global_origin: Option<(f64, f64)>,
    /// The monitors the saver covers, as (x, y, width, height) in desktop
    /// pixels: the global mouse poll only counts movement on these, so a
    /// screen switched off in the settings stays usable (Windows).
    covered: Vec<(f64, f64, f64, f64)>,
    recoveries: u32,
    surface_errors: u64,
    excluded: wgpu::Backends,
    modifier_logged: bool,
    snapshots_taken: bool,
    error: Option<anyhow::Error>,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("options", &self.options)
            .field("screens", &self.screens.len())
            .finish()
    }
}

/// Whether `key` is a modifier on its own (Alt, AltGr, Ctrl, Shift, the
/// Windows or Command key, Fn): those do not end the saver. Utilities that
/// hook a modifier report it as pressed with nobody at the keyboard.
fn is_modifier(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(
            NamedKey::Alt
                | NamedKey::AltGraph
                | NamedKey::Control
                | NamedKey::Shift
                | NamedKey::Super
                | NamedKey::Meta
                | NamedKey::Hyper
                | NamedKey::Fn
                | NamedKey::FnLock
                | NamedKey::Symbol
        )
    )
}

/// How far the pointer must move to end the saver, in logical pixels.
const MOVE_THRESHOLD: f64 = 30.0;

/// Whether the pointer has moved more than `threshold` physical pixels.
fn moved_far(origin: (f64, f64), pos: (f64, f64), threshold: f64) -> bool {
    let (dx, dy) = (pos.0 - origin.0, pos.1 - origin.1);
    dx * dx + dy * dy > threshold * threshold
}

/// Input in the first moments after the windows appear is the host's,
/// not the user's.
const INPUT_GRACE: Duration = Duration::from_millis(1000);

/// Size of a `--test` window in physical pixels when the screen's size is
/// unknown.
const TILE: (u32, u32) = (480, 300);

/// Room around the `--test` windows in physical pixels: the left and top
/// margins, and the gaps between windows across and down (their title
/// bars).
const TILE_MARGIN: (u32, u32) = (40, 60);
const TILE_GAP: (u32, u32) = (20, 60);

/// Size of each of `n` `--test` windows in physical pixels: 16:10, as
/// large as three to a row fit on a screen of `screen` physical pixels.
fn tile_size(screen: Option<PhysicalSize<u32>>, n: usize) -> (u32, u32) {
    let Some(screen) = screen else {
        return TILE;
    };
    let cols = n.clamp(1, 3) as u32;
    let rows = n.div_ceil(3).max(1) as u32;
    let w = screen
        .width
        .saturating_sub(2 * TILE_MARGIN.0 + (cols - 1) * TILE_GAP.0)
        / cols;
    let h = screen
        .height
        .saturating_sub(2 * TILE_MARGIN.1 + (rows - 1) * TILE_GAP.1)
        / rows;
    let (w, h) = (w.min(h * 16 / 10), h.min(w * 10 / 16));
    if w < TILE.0 { TILE } else { (w, h) }
}

impl App {
    fn exits_on_input(&self) -> bool {
        self.options.mode == Mode::Saver
    }

    fn index_of(&self, id: WindowId) -> Option<usize> {
        self.screens.iter().position(|s| s.window.id() == id)
    }

    /// Screen `i`'s rectangle in the world, in logical points.
    fn rect(&self, i: usize) -> Rect {
        let screen = &self.screens[i];
        let scale = screen.window.scale_factor();
        let (w, h) = (
            f64::from(screen.config.width) / scale,
            f64::from(screen.config.height) / scale,
        );
        match screen.place {
            Place::Monitor(rect) => Rect::new(rect.x, rect.y, w, h),
            Place::Tile(x, y) => Rect::new(f64::from(x) / scale, f64::from(y) / scale, w, h),
            Place::Alone => Rect::new(0.0, 0.0, w, h),
        }
    }

    /// Every screen, as one world.
    fn world(&self) -> World {
        World {
            screens: (0..self.screens.len()).map(|i| self.rect(i)).collect(),
            reference: self.reference,
        }
    }

    /// Window attributes and places for the mode, and the reference
    /// screen's index among them.
    fn window_plan(&self, event_loop: &ActiveEventLoop) -> (Vec<(WindowAttributes, Place)>, usize) {
        match &self.options.mode {
            Mode::Saver => {
                let mut monitors: Vec<MonitorHandle> = event_loop.available_monitors().collect();
                monitors.sort_by_key(|m| (m.position().x, m.position().y));
                if monitors.is_empty() {
                    monitors.extend(event_loop.primary_monitor());
                }
                let primary = event_loop.primary_monitor().map(|p| p.position());
                let mut reference = 0;
                let on = matrix_dreams_core::settings::screens_on(
                    &self.options.monitors,
                    monitors.len(),
                );
                let plan: Vec<_> = monitors
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| on[*i])
                    .enumerate()
                    .map(|(k, (_, m))| {
                        if Some(m.position()) == primary {
                            reference = k;
                        }
                        let scale = m.scale_factor();
                        let rect = Rect::new(
                            f64::from(m.position().x) / scale,
                            f64::from(m.position().y) / scale,
                            f64::from(m.size().width) / scale,
                            f64::from(m.size().height) / scale,
                        );
                        let attrs = Window::default_attributes()
                            .with_title("Matrix Dreams")
                            .with_decorations(false)
                            .with_visible(false)
                            .with_position(m.position())
                            .with_inner_size(m.size())
                            .with_window_level(WindowLevel::AlwaysOnTop);
                        // On macOS the window goes into "simple" fullscreen
                        // after creation instead (no Spaces animation).
                        let attrs = if cfg!(target_os = "macos") {
                            attrs
                        } else {
                            attrs.with_fullscreen(Some(Fullscreen::Borderless(Some(m.clone()))))
                        };
                        (attrs, Place::Monitor(rect))
                    })
                    .collect();
                tracing::info!(
                    screens = monitors.len(),
                    covered = plan.len(),
                    reference,
                    "screens"
                );
                (plan, reference)
            }
            Mode::Test(n) => {
                let (w, h) = tile_size(event_loop.primary_monitor().map(|m| m.size()), *n);
                let on = matrix_dreams_core::settings::screens_on(&self.options.monitors, *n);
                let plan = (0..*n)
                    .filter(|i| on[*i])
                    .map(|i| {
                        let attrs = Window::default_attributes()
                            .with_visible(false)
                            .with_title(format!("Matrix Dreams monitor {}", i + 1))
                            .with_resizable(false)
                            .with_inner_size(PhysicalSize::new(w, h))
                            .with_position(PhysicalPosition::new(
                                (TILE_MARGIN.0 + (i as u32 % 3) * (w + TILE_GAP.0)) as i32,
                                (TILE_MARGIN.1 + (i as u32 / 3) * (h + TILE_GAP.1)) as i32,
                            ));
                        (attrs, Place::Tile((i as u32 % 3) * w, (i as u32 / 3) * h))
                    })
                    .collect();
                (plan, n / 2)
            }
            Mode::Window => (
                vec![(
                    Window::default_attributes()
                        .with_visible(false)
                        .with_title("Matrix Dreams")
                        .with_inner_size(PhysicalSize::new(
                            self.options.size.0,
                            self.options.size.1,
                        )),
                    Place::Alone,
                )],
                0,
            ),
            Mode::Preview(_) => (
                vec![(
                    Window::default_attributes()
                        .with_title("Matrix Dreams preview")
                        .with_decorations(false)
                        .with_visible(false),
                    Place::Alone,
                )],
                0,
            ),
            Mode::Dump { .. } | Mode::Record { .. } | Mode::Bench(_) | Mode::Configure { .. } => {
                (Vec::new(), 0)
            }
        }
    }

    fn create_windows(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let (plan, reference) = self.window_plan(event_loop);
        self.reference = reference.min(plan.len().saturating_sub(1));
        let mut windows = Vec::with_capacity(plan.len());
        for (attrs, place) in plan {
            if self.exits_on_input()
                && let (Some(pos), Some(size)) = (attrs.position, attrs.inner_size)
            {
                let pos = pos.to_physical::<f64>(1.0);
                let size = size.to_physical::<f64>(1.0);
                self.covered.push((pos.x, pos.y, size.width, size.height));
            }
            let window = Arc::new(event_loop.create_window(attrs).context("creating window")?);
            present::black_background(&window);
            if let Mode::Preview(parent) = self.options.mode {
                present::embed_in_parent(&window, parent);
            }
            if self.exits_on_input() {
                window.set_cursor_visible(false);
            }
            windows.push((window, place));
        }
        self.attach_all(windows)?;
        if let Some(hz) = self
            .screens
            .get(self.reference)
            .and_then(|s| s.window.current_monitor())
            .and_then(|m| m.refresh_rate_millihertz())
        {
            self.refresh_hz = pace::exact_refresh(hz as f32 / 1000.0);
        }
        if self.options.fixed_fps.is_none() {
            self.pace.set_period(self.refresh_hz);
        }
        tracing::info!(world = ?self.world(), film = self.preset.film.number(), refresh_hz = self.refresh_hz, "world");
        self.reveal(event_loop);
        Ok(())
    }

    /// Show the windows, which stayed hidden while the GPU opened, and draw
    /// the first frame straight away.
    fn reveal(&mut self, event_loop: &ActiveEventLoop) {
        let preview = matches!(self.options.mode, Mode::Preview(_));
        for screen in &self.screens {
            if !preview {
                screen.window.set_visible(true);
            }
            if self.exits_on_input() {
                present::simple_fullscreen(&screen.window);
            }
            if !preview {
                screen.window.focus_window();
            }
        }
        for i in 0..self.screens.len() {
            self.redraw(event_loop, i);
        }
        for screen in &self.screens {
            screen.window.request_redraw();
        }
    }

    /// Open the GPU and give every window a surface and a renderer. When a
    /// graphics API refuses a window's surface, start over without it.
    fn attach_all(&mut self, windows: Vec<(Arc<Window>, Place)>) -> Result<()> {
        loop {
            self.screens.clear();
            self.gpu = None;
            let attached = windows
                .iter()
                .enumerate()
                .try_for_each(|(i, (window, place))| {
                    self.add_screen(Arc::clone(window), *place, i)
                });
            match attached {
                Ok(()) => return Ok(()),
                Err(e) => match e.downcast_ref::<SurfaceRefused>() {
                    Some(SurfaceRefused(backend)) => {
                        tracing::warn!(?backend, "trying the next graphics API");
                        self.excluded |= wgpu::Backends::from(*backend);
                    }
                    None => return Err(e),
                },
            }
        }
    }

    fn add_screen(&mut self, window: Arc<Window>, place: Place, i: usize) -> Result<()> {
        let surface = self
            .instance
            .create_surface(Arc::clone(&window))
            .context("creating the surface")?;
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::new(&self.instance, Some(&surface), self.excluded)?);
        }
        let gpu = self.gpu.as_ref().context("no GPU")?;
        let size = window.inner_size();
        let caps = surface.get_capabilities(&gpu.adapter);
        // Like WebGL: shader values go to the screen unchanged, so prefer a
        // format without the sRGB tag.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .context("surface has no formats")?;
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .context("surface is not supported by the adapter")?;
        config.format = format;
        config.view_formats = vec![];
        config.present_mode = wgpu::PresentMode::AutoVsync;
        if let Err(e) = gpu.configure_surface(&surface, &config) {
            tracing::error!(window = i + 1, backend = ?gpu.backend(), error = format_args!("{e:#}"), "surface refused");
            return Err(SurfaceRefused(gpu.backend()).into());
        }
        tracing::info!(
            window = i + 1,
            ?place,
            ?format,
            width = config.width,
            height = config.height,
            scale = window.scale_factor(),
            "surface"
        );
        let renderer = Renderer::new(gpu, format, config.width, config.height)?;
        self.screens.push(Screen {
            window,
            surface,
            config,
            renderer,
            place,
            configured: true,
            hidden: false,
        });
        Ok(())
    }

    /// After the driver lost the device: open the GPU again and give every
    /// window a new surface and renderer. The clock carries on.
    fn recover_gpu(&mut self) -> Result<()> {
        tracing::warn!(recoveries = self.recoveries, "rebuilding the GPU state");
        let windows: Vec<(Arc<Window>, Place)> = self
            .screens
            .drain(..)
            .map(|s| (s.window, s.place))
            .collect();
        self.attach_all(windows)?;
        tracing::info!("GPU state rebuilt");
        Ok(())
    }

    /// Show `film` from now on, fading it in.
    fn set_film(&mut self, film: Film) {
        if film != self.preset.film {
            tracing::info!(film = film.number(), title = film.title(), "film");
            self.preset = preset(
                film,
                self.options.look,
                &self.options.settings,
                self.options.tune.as_deref(),
            );
            self.switched = Instant::now();
        }
    }

    /// Switch looks: `f` the flight, `d` 3D (with the golden light, its 3D
    /// and back), `g` the golden light, `c` the corridor, `w` the showcase
    /// (each again: back to the rain), `t` the trace, `r` the rain.
    fn toggle_look(&mut self, key: char) {
        self.options.look = match (key, self.options.look) {
            ('t', _) => Look::Trace,
            ('f', Look::Flight) => Look::Rain,
            ('f', _) => Look::Flight,
            ('g', Look::Golden) => Look::Rain,
            ('g', _) => Look::Golden,
            ('d', Look::Golden) => Look::Golden3d,
            ('d', Look::Golden3d) => Look::Golden,
            ('d', Look::Flight3d) => Look::Rain,
            ('d', _) => Look::Flight3d,
            ('c', Look::Corridor) => Look::Rain,
            ('c', _) => Look::Corridor,
            ('w', Look::Showcase) => Look::Rain,
            ('w', _) => Look::Showcase,
            _ => Look::Rain,
        };
        self.switched = Instant::now();
        tracing::info!(look = ?self.options.look, "look");
        self.preset = preset(
            self.preset.film,
            self.options.look,
            &self.options.settings,
            self.options.tune.as_deref(),
        );
    }

    fn next_film(&mut self) {
        let i = FILMS
            .iter()
            .position(|&f| f == self.preset.film)
            .unwrap_or(0);
        self.set_film(FILMS[(i + 1) % FILMS.len()]);
    }

    /// The frame screen `i` shows now.
    /// After a long pause (`FRESH_AFTER`), start again as at the start: a
    /// new rain on a new clock, faded in, the showcase from its title.
    fn fresh_start(&mut self, paused: Duration) {
        self.options.seed = matrix_dreams_core::fresh_seed(self.options.seed);
        self.epoch = Instant::now();
        self.clock = 0.0;
        self.switched = Instant::now();
        tracing::info!(
            paused_s = paused.as_secs(),
            seed = self.options.seed,
            "a fresh start after a long pause"
        );
    }

    /// Set the rain's clock for the frames about to be drawn, and the
    /// pacing thread's rate for the next: the rate from the smoothness
    /// (`matrix_dreams_core::pace`), a whole number of display refreshes a
    /// frame, the clock snapped to that grid so motion steps evenly.
    fn advance(&mut self) {
        let elapsed = self.epoch.elapsed().as_secs_f64();
        let snapped = match self.options.fixed_fps {
            Some(0) => elapsed,
            Some(fps) => pace::snap(elapsed, 1.0 / f64::from(fps)),
            None => {
                // The showcase's rate follows the look on top.
                let top = (self.options.look == Look::Showcase)
                    .then(|| showcase::layers(elapsed as f32).pop())
                    .flatten()
                    .and_then(|l| {
                        let p = showcase_preset(&self.showcase_presets, l.film, l.look)?;
                        Some((p, l.time))
                    });
                let (look_preset, look_time) = top.unwrap_or((&self.preset, elapsed as f32));
                let fps = pace::target_fps(
                    self.options.smoothness,
                    look_preset,
                    self.options.seed,
                    look_time,
                    self.machine.constrained(),
                );
                let refreshes = pace::refreshes_per_frame(self.refresh_hz, fps);
                if self.pace.refreshes() != refreshes {
                    tracing::info!(
                        refreshes,
                        fps = format_args!("{:.1}", self.refresh_hz / refreshes as f32),
                        "frame rate"
                    );
                    self.pace.set_refreshes(refreshes);
                }
                pace::snap(elapsed, f64::from(refreshes) / f64::from(self.refresh_hz))
            }
        };
        self.clock = self.clock.max(snapped);
    }

    /// The showcase's layers for screen `i` now: each look's preset, its
    /// frame on its own clock, and how much of it shows.
    fn showcase_layers(&self, i: usize, world: &World) -> Vec<(Preset, Frame, f32)> {
        let base = self.frame(i, world);
        showcase::layers(base.time)
            .into_iter()
            .map(|l| {
                let p = showcase_preset(&self.showcase_presets, l.film, l.look)
                    .cloned()
                    .unwrap_or_else(|| {
                        preset(
                            l.film,
                            l.look,
                            &self.options.settings,
                            self.options.tune.as_deref(),
                        )
                        .in_showcase()
                    });
                let frame = Frame {
                    time: l.time,
                    title: l.title,
                    ripple: l.ripple,
                    grid: world.grid(&p),
                    ..base
                };
                (p, frame, l.alpha)
            })
            .collect()
    }

    fn frame(&self, i: usize, world: &World) -> Frame {
        let rect = world.screens[i];
        Frame {
            time: self.clock as f32,
            seed: self.options.seed,
            origin: [rect.x, rect.y],
            scale: self.screens[i].window.scale_factor(),
            grid: world.grid(&self.preset),
            fade: matrix_dreams_core::fade_in(self.switched.elapsed()),
            fall: matrix_dreams_core::fall_in(self.switched.elapsed()),
            screen: i as u32,
            primary: i == self.reference,
            screens: world.screens.len() as u32,
            eye: world.eye().0,
            z0: world.eye().1,
            main: world.main_centre(),
            title: None,
            // 1's rain ripples once it has fallen in, after a start or a
            // switch to it, as the saver's does (`Settings::layers`).
            ripple: if (self.preset.film, self.options.look) == (Film::One, Look::Rain) {
                showcase::ripple_after(self.switched.elapsed().as_secs_f32())
            } else {
                None
            },
            desk: {
                let b = world.bounds();
                [b.x, b.y, b.w, b.h]
            },
        }
    }

    /// Poll the desktop-wide pointer position: true once it has moved a
    /// few pixels from where it was after start-up.
    fn mouse_moved_globally(&mut self) -> bool {
        let Some(pos) = present::global_mouse_position() else {
            return false;
        };
        if self.started.elapsed() < INPUT_GRACE {
            self.global_origin = Some(pos);
            return false;
        }
        if cfg!(windows)
            && !self.covered.is_empty()
            && !self
                .covered
                .iter()
                .any(|&(x, y, w, h)| pos.0 >= x && pos.0 < x + w && pos.1 >= y && pos.1 < y + h)
        {
            self.global_origin = Some(pos);
            return false;
        }
        match self.global_origin {
            None => {
                self.global_origin = Some(pos);
                false
            }
            Some(origin) => {
                let threshold = self.move_threshold();
                let far = moved_far(origin, pos, threshold);
                if far {
                    tracing::info!(
                        detector = "cursor poll",
                        dx = pos.0 - origin.0,
                        dy = pos.1 - origin.1,
                        threshold,
                        "pointer moved"
                    );
                }
                far
            }
        }
    }

    fn move_threshold(&self) -> f64 {
        let scale = self
            .screens
            .first()
            .map_or(1.0, |s| s.window.scale_factor());
        MOVE_THRESHOLD * scale
    }

    /// The checks made once a frame (not once a screen): the time limit,
    /// the host's preview window, the mouse. True when it is exiting.
    fn exit_checks(&mut self, event_loop: &ActiveEventLoop) -> bool {
        if let Some(limit) = self.options.exit_after
            && self.started.elapsed() >= limit
        {
            let fps = self.frames as f64
                / self.screens.len().max(1) as f64
                / self.started.elapsed().as_secs_f64();
            tracing::info!(
                frames = self.frames,
                repaints = self.repaints,
                fps = format_args!("{fps:.1}"),
                "time is up, exiting"
            );
            event_loop.exit();
            return true;
        }
        if let Mode::Preview(parent) = self.options.mode
            && !present::parent_alive(parent)
        {
            tracing::info!("the host's preview window is gone, exiting");
            event_loop.exit();
            return true;
        }
        if self.exits_on_input() && self.mouse_moved_globally() {
            tracing::info!("mouse moved, exiting");
            event_loop.exit();
            return true;
        }
        false
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop, i: usize) {
        if self.gpu.as_ref().is_some_and(Gpu::is_lost) {
            const MAX_RECOVERIES: u32 = 3;
            let result = if self.recoveries < MAX_RECOVERIES {
                self.recoveries += 1;
                self.recover_gpu()
            } else {
                Err(anyhow::anyhow!(
                    "the GPU device was lost {MAX_RECOVERIES} times"
                ))
            };
            if let Err(e) = result {
                tracing::error!(
                    error = format_args!("{e:#}"),
                    "giving up on the GPU, exiting"
                );
                event_loop.exit();
            }
            return;
        }
        if i >= self.screens.len() {
            return;
        }
        let world = self.world();
        let frame = self.frame(i, &world);
        let layers = (self.options.look == Look::Showcase).then(|| self.showcase_layers(i, &world));
        let Some(gpu) = &self.gpu else { return };
        let screen = &mut self.screens[i];
        if !screen.configured {
            if let Err(e) = gpu.configure_surface(&screen.surface, &screen.config) {
                tracing::debug!(
                    window = i + 1,
                    error = format_args!("{e:#}"),
                    "still unconfigured"
                );
                return;
            }
            screen.configured = true;
        }
        let texture = match screen.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated => {
                screen.configured = gpu
                    .configure_surface(&screen.surface, &screen.config)
                    .is_ok();
                screen.window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                tracing::warn!(window = i + 1, "surface lost, creating it again");
                match self.instance.create_surface(Arc::clone(&screen.window)) {
                    Ok(surface) => {
                        screen.configured = gpu.configure_surface(&surface, &screen.config).is_ok();
                        screen.surface = surface;
                    }
                    Err(e) => tracing::error!(error = %e, "could not create the surface again"),
                }
                screen.window.request_redraw();
                return;
            }
            // Hidden or not ready: wait for the next tick of the frame
            // timer. Asking again at once spun a core at millions of
            // requests a second while the window was hidden.
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return;
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                self.surface_errors += 1;
                if self.surface_errors <= 10 || self.surface_errors.is_multiple_of(1000) {
                    tracing::error!(
                        window = i + 1,
                        count = self.surface_errors,
                        "surface validation error, frame skipped"
                    );
                }
                return;
            }
        };
        let target = texture.texture.create_view(&Default::default());
        match &layers {
            Some(layers) => {
                if let Err(e) = screen.renderer.render_layers(gpu, layers, &target) {
                    tracing::error!(error = format_args!("{e:#}"), "showcase frame failed");
                }
            }
            None => screen.renderer.render(gpu, &self.preset, &frame, &target),
        }
        screen.window.pre_present_notify();
        gpu.queue.present(texture);
        if self.options.fixed_fps == Some(0) {
            screen.window.request_redraw();
        }
        self.frames += 1;
        if self.frames.is_multiple_of(600) {
            let fps = self.frames as f64
                / self.screens.len().max(1) as f64
                / self.started.elapsed().as_secs_f64();
            tracing::debug!(
                frames = self.frames,
                fps = format_args!("{fps:.1}"),
                "running"
            );
        }
        if let Some(after) = self.options.snapshot_after
            && !self.snapshots_taken
            && self.started.elapsed() >= after
        {
            self.snapshots_taken = true;
            self.snapshot();
        }
    }

    /// Save what every window currently shows to `matrix-dreams-<n>.png`.
    fn snapshot(&self) {
        let Some(gpu) = &self.gpu else { return };
        let world = self.world();
        for (i, screen) in self.screens.iter().enumerate() {
            let (w, h) = (screen.config.width, screen.config.height);
            let path = format!("matrix-dreams-{}.png", i + 1);
            let frame = self.frame(i, &world);
            let result = Renderer::new(gpu, DUMP_FORMAT, w, h)
                .and_then(|mut r| render_to_rgba(gpu, &mut r, &self.preset, &frame))
                .and_then(|rgba| {
                    matrix_dreams_gpu::write_png(std::path::Path::new(&path), &rgba, w, h)
                });
            match result {
                Ok(()) => tracing::info!(path, rect = ?world.screens[i], "saved snapshot"),
                Err(e) => tracing::error!(
                    path,
                    error = format_args!("{e:#}"),
                    "could not save snapshot"
                ),
            }
        }
    }
}

/// `film`'s preset with the settings' effects and the `--tune` overrides
/// (checked in `main`).
fn preset(film: Film, look: Look, settings: &Settings, tune: Option<&str>) -> Preset {
    let mut preset = settings.preset_for(film, look);
    if let Some(tune) = tune
        && let Err(e) = preset.tune(tune)
    {
        tracing::warn!(error = %e, "ignoring --tune");
    }
    preset
}

/// The showcase's preset for `film` in `look`, from those built at start.
fn showcase_preset(presets: &[((Film, Look), Preset)], film: Film, look: Look) -> Option<&Preset> {
    presets
        .iter()
        .find(|(key, _)| *key == (film, look))
        .map(|(_, p)| p)
}

/// A frame is due (sent by the pacing thread).
#[derive(Debug, Clone, Copy)]
struct Tick;

/// What the pacing thread shares with the app: the display's refresh
/// period and how many refreshes a frame lasts (see `App::advance`).
#[derive(Debug)]
struct Pace {
    period_us: AtomicU32,
    refreshes: AtomicU32,
    /// Nothing is drawn (nobody can see it): only look in now and then.
    paused: std::sync::atomic::AtomicBool,
    /// A tick is sent and not yet handled: the next waits for it, so
    /// ticks never queue up while the app is busy (starting, a stall) and
    /// then run as a burst of frames.
    pending: std::sync::atomic::AtomicBool,
}

impl Pace {
    fn new() -> Pace {
        Pace {
            period_us: AtomicU32::new(16_667),
            // Unset: the first frame decides (and logs) the rate.
            refreshes: AtomicU32::new(0),
            paused: std::sync::atomic::AtomicBool::new(false),
            pending: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    fn set_period(&self, refresh_hz: f32) {
        let us = (1.0e6 / f64::from(refresh_hz.max(1.0))).round() as u32;
        self.period_us.store(us, Ordering::Relaxed);
    }

    fn refreshes(&self) -> u32 {
        self.refreshes.load(Ordering::Relaxed)
    }

    fn set_refreshes(&self, n: u32) {
        self.refreshes.store(n.max(1), Ordering::Relaxed);
    }

    /// Wait until the next frame is due, `refreshes` display refreshes
    /// after the last (`last`, updated): a steady timer at a whole number
    /// of refreshes, the vsync'd present keeping it on the display's
    /// refreshes (as in Drivey; waiting on `DwmFlush` instead held 30 fps
    /// near 18 on Windows, the compositor composing only on change).
    fn wait(&self, last: &mut Instant) {
        if self.paused() {
            // Four looks a second while nothing is drawn.
            std::thread::sleep(Duration::from_millis(250));
            *last = Instant::now();
            return;
        }
        let period = Duration::from_micros(u64::from(self.period_us.load(Ordering::Relaxed)));
        let due = *last + period * self.refreshes().max(1);
        sleep_until(due);
        let now = Instant::now();
        // Far behind (a stall, a sleep): start the grid again from now.
        *last = if now.duration_since(due) > period * 4 {
            now
        } else {
            due
        };
    }
}

fn sleep_until(when: Instant) {
    let now = Instant::now();
    if when > now {
        std::thread::sleep(when - now);
    }
}

impl ApplicationHandler<Tick> for App {
    /// With a frame rate set, a thread ticks at that rate and every screen
    /// is drawn on each tick (winit's timed wake-ups were too coarse on
    /// macOS, as NoSignal and Drivey found).
    fn user_event(&mut self, event_loop: &ActiveEventLoop, _tick: Tick) {
        self.pace.pending.store(false, Ordering::Release);
        // Nobody can see it (every window hidden, or the displays off):
        // draw nothing, and let the pacing thread only look in now and then.
        let unseen = (!self.screens.is_empty() && self.screens.iter().all(|s| s.hidden))
            || power::displays_off();
        if unseen != self.pace.paused() {
            tracing::info!(unseen, "pausing while unseen");
            self.pace.set_paused(unseen);
            if unseen {
                self.unseen_since = Some(Instant::now());
            } else if let Some(since) = self.unseen_since.take()
                && since.elapsed() >= matrix_dreams_core::FRESH_AFTER
            {
                self.fresh_start(since.elapsed());
            }
        }
        if unseen {
            // Still honour the time limit (a closed preview window ends the
            // program through its `Destroyed` event).
            if self
                .options
                .exit_after
                .is_some_and(|limit| self.started.elapsed() >= limit)
            {
                event_loop.exit();
            }
            return;
        }
        if self.exit_checks(event_loop) {
            return;
        }
        self.advance();
        for i in 0..self.screens.len() {
            self.redraw(event_loop, i);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.screens.is_empty() {
            return;
        }
        if let Err(e) = self.create_windows(event_loop) {
            self.error = Some(e);
            event_loop.exit();
            return;
        }
        // The grace period starts once the windows exist; the rain's clock
        // started with the program, so it is already running.
        self.switched = Instant::now();
        if !self.exits_on_input() {
            tracing::info!(
                windows = self.screens.len(),
                "windows open; 1-4 pick the film, Space or n the next one, t trace, f flight, d 3D, g golden, c corridor, w showcase, r rain, s snapshot, Esc quits"
            );
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(i) = self.index_of(id) else { return };
        match event {
            WindowEvent::RedrawRequested => {
                self.repaints += 1;
                if self.exit_checks(event_loop) {
                    return;
                }
                if self.options.fixed_fps == Some(0) && i == 0 {
                    self.advance();
                }
                self.redraw(event_loop, i);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                tracing::info!(window = i + 1, scale_factor, "display scale changed");
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &self.gpu
                    && size.width > 0
                    && size.height > 0
                {
                    let screen = &mut self.screens[i];
                    screen.config.width = size.width;
                    screen.config.height = size.height;
                    screen.configured = match gpu.configure_surface(&screen.surface, &screen.config)
                    {
                        Ok(()) => true,
                        Err(e) => {
                            tracing::error!(
                                window = i + 1,
                                error = format_args!("{e:#}"),
                                "surface not configured after a resize"
                            );
                            false
                        }
                    };
                    screen.renderer.resize(gpu, size.width, size.height);
                    screen.window.request_redraw();
                }
            }
            WindowEvent::CloseRequested | WindowEvent::Destroyed => event_loop.exit(),
            WindowEvent::Occluded(hidden) => {
                tracing::info!(window = i + 1, hidden, "window occlusion changed");
                self.screens[i].hidden = hidden;
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        physical_key,
                        repeat,
                        state: ElementState::Pressed,
                        ..
                    },
                is_synthetic,
                ..
            } => {
                if self.exits_on_input() {
                    if is_synthetic || repeat || self.started.elapsed() < INPUT_GRACE {
                        tracing::debug!(is_synthetic, repeat, ?logical_key, "ignoring key");
                        return;
                    }
                    if is_modifier(&logical_key) {
                        if !self.modifier_logged {
                            self.modifier_logged = true;
                            tracing::info!(
                                ?logical_key,
                                ?physical_key,
                                "modifier key alone, ignored"
                            );
                        }
                        return;
                    }
                    tracing::info!(?logical_key, ?physical_key, "key pressed, exiting");
                    event_loop.exit();
                    return;
                }
                match logical_key {
                    Key::Named(NamedKey::Escape) => event_loop.exit(),
                    Key::Character(c) if c == "q" => event_loop.exit(),
                    Key::Character(c) if c == "s" => self.snapshot(),
                    Key::Character(c) if c == "n" => self.next_film(),
                    Key::Character(c) if c == "t" => self.toggle_look('t'),
                    Key::Character(c) if c == "r" => self.toggle_look('r'),
                    Key::Character(c) if c == "f" => self.toggle_look('f'),
                    Key::Character(c) if c == "g" => self.toggle_look('g'),
                    Key::Character(c) if c == "d" => self.toggle_look('d'),
                    Key::Character(c) if c == "c" => self.toggle_look('c'),
                    Key::Character(c) if c == "w" => self.toggle_look('w'),
                    Key::Character(c) => {
                        if let Some(film) = c.parse::<u8>().ok().and_then(Film::from_number) {
                            self.set_film(film);
                        }
                    }
                    Key::Named(NamedKey::Space | NamedKey::ArrowRight | NamedKey::Enter) => {
                        self.next_film();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => {
                if self.exits_on_input() && self.started.elapsed() >= INPUT_GRACE {
                    tracing::info!(?button, "mouse button, exiting");
                    event_loop.exit();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.exits_on_input() && self.started.elapsed() >= INPUT_GRACE {
                    tracing::info!(?delta, "mouse wheel, exiting");
                    event_loop.exit();
                }
            }
            WindowEvent::Touch(touch) => {
                if self.exits_on_input()
                    && touch.phase == winit::event::TouchPhase::Started
                    && self.started.elapsed() >= INPUT_GRACE
                {
                    tracing::info!("touch, exiting");
                    event_loop.exit();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if !self.exits_on_input() {
                    return;
                }
                let pos = (position.x, position.y);
                if self.started.elapsed() < INPUT_GRACE {
                    self.cursor_origin = Some(pos);
                    return;
                }
                match self.cursor_origin {
                    None => self.cursor_origin = Some(pos),
                    Some(origin) => {
                        let threshold = self.move_threshold();
                        if moved_far(origin, pos, threshold) {
                            tracing::info!(
                                detector = "window event",
                                threshold,
                                "mouse moved, exiting"
                            );
                            event_loop.exit();
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Open the windows and run until the mode's exit condition.
pub fn run(options: Options) -> Result<()> {
    priority::lower_process_priority();
    power::watch();
    priority::lower_thread_priority();
    let event_loop = EventLoop::<Tick>::with_user_event()
        .build()
        .context("creating the event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let pace = Arc::new(Pace::new());
    if let Some(fps) = options.fixed_fps.filter(|&fps| fps > 0) {
        // A fixed rate (`--fps`): one "refresh" of that length a frame.
        pace.set_period(fps as f32);
        pace.set_refreshes(1);
    }
    // At every display refresh (`--fps 0`) each frame asks for the next.
    if options.fixed_fps != Some(0) {
        let proxy = event_loop.create_proxy();
        let pace = Arc::clone(&pace);
        std::thread::Builder::new()
            .name("matrix-dreams-pace".into())
            .spawn(move || {
                let mut last = Instant::now();
                loop {
                    pace.wait(&mut last);
                    if !pace.pending.swap(true, Ordering::AcqRel) && proxy.send_event(Tick).is_err()
                    {
                        break;
                    }
                }
            })
            .context("starting the pacing thread")?;
    }
    let showcase_presets = showcase::stages()
        .map(|(film, look)| {
            let p = preset(film, look, &options.settings, options.tune.as_deref());
            ((film, look), p.in_showcase())
        })
        .collect();
    let mut app = App {
        preset: preset(
            options.film,
            options.look,
            &options.settings,
            options.tune.as_deref(),
        ),
        showcase_presets,
        options,
        instance: matrix_dreams_gpu::instance(),
        gpu: None,
        screens: Vec::new(),
        reference: 0,
        switched: Instant::now(),
        started: Instant::now(),
        epoch: Instant::now(),
        unseen_since: None,
        clock: 0.0,
        refresh_hz: 60.0,
        pace,
        machine: Machine::new(),
        frames: 0,
        repaints: 0,
        cursor_origin: None,
        global_origin: None,
        covered: Vec::new(),
        recoveries: 0,
        surface_errors: 0,
        excluded: wgpu::Backends::empty(),
        modifier_logged: false,
        snapshots_taken: false,
        error: None,
    };
    event_loop.run_app(&mut app).context("event loop")?;
    match app.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_alone_do_not_count() {
        for key in [
            NamedKey::Alt,
            NamedKey::AltGraph,
            NamedKey::Control,
            NamedKey::Shift,
            NamedKey::Super,
        ] {
            assert!(is_modifier(&Key::Named(key)), "{key:?}");
        }
        for key in [NamedKey::Escape, NamedKey::Space, NamedKey::Enter] {
            assert!(!is_modifier(&Key::Named(key)), "{key:?}");
        }
        assert!(!is_modifier(&Key::Character("a".into())));
    }

    #[test]
    fn threshold_is_a_radius() {
        assert!(!moved_far((0.0, 0.0), (20.0, 20.0), 30.0));
        assert!(moved_far((0.0, 0.0), (25.0, 25.0), 30.0));
    }

    #[test]
    fn test_windows_fill_the_screen_three_to_a_row() {
        let retina = Some(PhysicalSize::new(3024, 1964));
        assert_eq!(tile_size(retina, 3), (968, 605));
        assert_eq!(tile_size(retina, 6), (968, 605));
        // Three rows: their height sets the size.
        let (w, h) = tile_size(retina, 9);
        assert!(3 * h + 2 * TILE_MARGIN.1 + 2 * TILE_GAP.1 <= 1964 && w < 968);
        assert_eq!(tile_size(None, 3), TILE);
        assert_eq!(tile_size(Some(PhysicalSize::new(800, 600)), 3), TILE);
    }
}
