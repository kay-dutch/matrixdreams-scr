//! Matrix Dreams as a macOS screen saver: a `ScreenSaverView` subclass that
//! legacyScreenSaver loads from `MatrixDreams.saver`. Adapted from Drivey's
//! saver view, itself from NoSignal's (MIT; portions copyright (c) 2026
//! kay-dutch).
//!
//! macOS creates one view per screen in the same process. They share one
//! wgpu device, one clock and one seed, and each knows where its screen
//! sits on the desktop, so every view shows its part of the one rain that
//! covers all the screens (see `matrix_dreams_core::world`), as the app does.
//! A screen switched off in the settings stays black; the preview in
//! System Settings is a world of its own. Frames go to the screen as
//! IOSurfaces on the view's layer (`surface.rs`), or as bitmaps drawn in
//! `drawRect:` when that fails. Logs go to stderr, to the unified log and
//! to `$HOME/Library/Logs/MatrixDreams/saver.log` in the host's sandbox
//! container.

#![cfg(target_os = "macos")]

mod surface;
// The app's: whom the trace look's intro greets, and when.
#[path = "../../matrix-dreams-scr/src/viewer.rs"]
mod viewer;

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Result;
use matrix_dreams_core::effects::FREQUENCIES;
use matrix_dreams_core::film::{
    Film, Look, Preset, SPEEDS, VARIATIONS, variation_has_3d_effects, variation_index,
    variation_name,
};
use matrix_dreams_core::machine::Machine;
use matrix_dreams_core::pace::{self, SMOOTHNESSES};
use matrix_dreams_core::world::{Rect, World};
use matrix_dreams_core::{Settings, fade_in};
use matrix_dreams_gpu::{DUMP_FORMAT, Frame, Gpu, Offscreen, Renderer};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    sel,
};
use objc2_app_kit::{
    NSBackingStoreType, NSBitmapImageRep, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSDeviceRGBColorSpace, NSFont, NSPanel, NSPopUpButton, NSScreen,
    NSTextAlignment, NSTextField, NSView, NSWindow, NSWindowOcclusionState, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSDistributedNotificationCenter, NSNotification, NSNumber, NSObject,
    NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString,
    NSTimeInterval, NSURL,
};
use objc2_quartz_core::{CACurrentMediaTime, CADisplayLink, CAFrameRateRange};
use objc2_screen_saver::ScreenSaverView;

/// One instance and device for every view in the process.
static INSTANCE: OnceLock<wgpu::Instance> = OnceLock::new();
static GPU: Mutex<Option<Arc<Gpu>>> = Mutex::new(None);

fn instance() -> &'static wgpu::Instance {
    INSTANCE.get_or_init(|| {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
    })
}

/// The shared device.
fn gpu() -> Result<Arc<Gpu>> {
    let mut guard = GPU
        .lock()
        .map_err(|_| anyhow::anyhow!("GPU lock poisoned"))?;
    if let Some(gpu) = &*guard {
        return Ok(Arc::clone(gpu));
    }
    let gpu = Arc::new(Gpu::new(instance(), None, wgpu::Backends::empty())?);
    *guard = Some(Arc::clone(&gpu));
    Ok(gpu)
}

/// The screens left to right, as the settings count them.
fn screens_left_to_right(mtm: MainThreadMarker) -> Vec<Retained<NSScreen>> {
    let mut screens: Vec<Retained<NSScreen>> = NSScreen::screens(mtm).iter().collect();
    screens.sort_by(|a, b| {
        let (fa, fb) = (a.frame(), b.frame());
        fa.origin
            .x
            .total_cmp(&fb.origin.x)
            .then(fa.origin.y.total_cmp(&fb.origin.y))
    });
    screens
}

/// Where a view's screen sits: the world of every screen that runs the
/// rain and this one's index in it, or `None` when it is switched off.
fn placement(view: &NSView, mtm: MainThreadMarker) -> Option<(World, usize)> {
    let screen = view.window().and_then(|w| w.screen())?;
    let origin = screen.frame().origin;
    let settings = Settings::load();
    let all = screens_left_to_right(mtm);
    let on = settings.screens_on(all.len());
    let screens: Vec<Retained<NSScreen>> = all
        .into_iter()
        .enumerate()
        .filter(|(i, _)| on[*i])
        .map(|(_, s)| s)
        .collect();
    let mine = screens.iter().position(|s| s.frame().origin == origin)?;
    // AppKit counts up from the bottom of the primary screen; the world
    // counts down from its top.
    let top = NSScreen::screens(mtm)
        .iter()
        .next()
        .map_or(0.0, |s| s.frame().size.height);
    let rects: Vec<Rect> = screens
        .iter()
        .map(|s| {
            let f = s.frame();
            Rect::new(
                f.origin.x,
                top - f.origin.y - f.size.height,
                f.size.width,
                f.size.height,
            )
        })
        .collect();
    let reference = screens
        .iter()
        .position(|s| s.frame().origin.x == 0.0 && s.frame().origin.y == 0.0)
        .unwrap_or(0);
    Some((
        World {
            screens: rects,
            reference,
        },
        mine,
    ))
}

/// The rain every screen shows: the settings, the seed and the clock. The
/// preview gets one of its own.
struct Rain {
    /// The settings this rain was started with; a change starts it again.
    settings: Settings,
    preset: Preset,
    /// The showcase's looks' presets, built once (empty for one look).
    showcase: Vec<((Film, Look), Preset)>,
    seed: u32,
    started: Instant,
    /// When a view last drew from it (any view): a gap longer than
    /// `FRESH_AFTER` (the displays asleep) ends in a fresh start.
    last_frame: Instant,
    /// Views attached; at zero the next view starts a fresh rain.
    live: usize,
}

static RAIN: Mutex<Option<Arc<Mutex<Rain>>>> = Mutex::new(None);

impl Rain {
    fn new(is_preview: bool, settings: Settings) -> Rain {
        tracing::info!(
            film = settings.film.number(),
            look = ?settings.look,
            smoothness = ?settings.smoothness,
            speed = ?settings.speed,
            monitors = ?settings.monitors,
            is_preview,
            "starting the rain"
        );
        viewer::set();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u32);
        let showcase = if settings.look == Look::Showcase {
            matrix_dreams_core::showcase::stages()
                .map(|(film, look)| ((film, look), settings.preset_for(film, look).in_showcase()))
                .collect()
        } else {
            Vec::new()
        };
        Rain {
            preset: settings.preset(),
            showcase,
            settings,
            seed,
            started: Instant::now(),
            last_frame: Instant::now(),
            live: 0,
        }
    }

    /// The preset of one of the settings' layers: the showcase's from those
    /// built at the start, otherwise the chosen look's.
    fn layer_preset(&self, layer: &matrix_dreams_core::showcase::Layer) -> &Preset {
        self.showcase
            .iter()
            .find(|(key, _)| *key == (layer.film, layer.look))
            .map_or(&self.preset, |(_, p)| p)
    }

    /// Mark a frame drawn now; after a long gap, start again first: a new
    /// rain on a new clock, faded in (see `FRESH_AFTER`).
    fn drawing(&mut self) {
        let now = Instant::now();
        let gap = now.duration_since(self.last_frame);
        if gap >= matrix_dreams_core::FRESH_AFTER {
            self.seed = matrix_dreams_core::fresh_seed(self.seed);
            self.started = now;
            tracing::info!(paused_s = gap.as_secs(), "a fresh start after a long pause");
            viewer::set();
        }
        self.last_frame = now;
    }

    /// The shared rain, started if there is none alive or the settings
    /// changed since it started (System Settings keeps the saver process
    /// running while the Options sheet saves); or a private one for the
    /// preview.
    fn attach(is_preview: bool) -> Result<Arc<Mutex<Rain>>> {
        let settings = Settings::load();
        if is_preview {
            return Ok(Arc::new(Mutex::new(Rain::new(true, settings))));
        }
        let mut guard = RAIN
            .lock()
            .map_err(|_| anyhow::anyhow!("rain lock poisoned"))?;
        let reuse = matches!(
            &*guard,
            Some(r) if r.lock().is_ok_and(|r| r.live > 0 && r.settings == settings)
        );
        if !reuse {
            *guard = Some(Arc::new(Mutex::new(Rain::new(false, settings))));
        }
        let rain = Arc::clone(guard.as_ref().expect("just set"));
        if let Ok(mut r) = rain.lock() {
            r.live += 1;
        }
        Ok(rain)
    }
}

/// Everything a running view holds.
struct State {
    rain: Arc<Mutex<Rain>>,
    shared: bool,
    gpu: Arc<Gpu>,
    /// The desktop and this view's screen in it.
    world: World,
    index: usize,
    output: Output,
    renderer: Renderer,
    frames: u64,
    /// The last frame, tightly packed RGBA8, for `drawRect:` (the bitmap
    /// output only).
    rgba: Vec<u8>,
    /// Whether `drawRect:` has shown the frame in `rgba`. When the host
    /// drives drawing itself, `drawRect:` renders the next frame on demand.
    drawn: bool,
    /// `MATRIX_DREAMS_SAVER_SNAPSHOT=file.png`: write a frame there after a
    /// second, for the test host.
    snapshot: Option<std::path::PathBuf>,
}

/// Where a view's frames go.
#[derive(Debug)]
enum Output {
    /// Straight to the screen as IOSurfaces on a layer.
    Layer(surface::SurfaceChain),
    /// Read back into `State::rgba` and drawn by `drawRect:`, the way it
    /// worked first; the fallback, and `MATRIX_DREAMS_SAVER_FRAMES=bitmap`.
    Bitmap(Offscreen),
}

impl Output {
    /// For `view`'s frames of `size` pixels: IOSurfaces unless they cannot
    /// be made or the bitmap path is asked for.
    fn new(gpu: &Gpu, view: &NSView, size: (u32, u32)) -> Output {
        let bitmap = std::env::var("MATRIX_DREAMS_SAVER_FRAMES").is_ok_and(|v| v == "bitmap");
        if !bitmap {
            match surface::SurfaceChain::new(gpu, view, size) {
                Ok(chain) => return Output::Layer(chain),
                Err(e) => tracing::warn!(
                    error = format_args!("{e:#}"),
                    "no IOSurface frames; drawing bitmaps instead"
                ),
            }
        }
        Output::Bitmap(Offscreen::new(gpu, size.0, size.1))
    }

    fn size(&self) -> (u32, u32) {
        match self {
            Output::Layer(chain) => chain.size(),
            Output::Bitmap(target) => target.size(),
        }
    }

    /// The texture format the renderer must draw in.
    fn format(&self) -> wgpu::TextureFormat {
        match self {
            Output::Layer(_) => surface::FORMAT,
            Output::Bitmap(_) => DUMP_FORMAT,
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        if self.shared
            && let Ok(mut r) = self.rain.lock()
        {
            r.live = r.live.saturating_sub(1);
        }
    }
}

impl State {
    fn new(
        view: &NSView,
        is_preview: bool,
        world: World,
        index: usize,
        size: (u32, u32),
    ) -> Result<State> {
        let rain = Rain::attach(is_preview)?;
        let gpu = gpu()?;
        let output = Output::new(&gpu, view, size);
        let (width, height) = output.size();
        let renderer = Renderer::new(&gpu, output.format(), width, height)?;
        tracing::info!(
            width,
            height,
            is_preview,
            screen = index,
            screens = world.screens.len(),
            rect = ?world.screens.get(index),
            "saver view ready"
        );
        Ok(State {
            rain,
            shared: !is_preview,
            gpu,
            world,
            index,
            output,
            renderer,
            frames: 0,
            rgba: Vec::new(),
            drawn: true,
            snapshot: std::env::var_os("MATRIX_DREAMS_SAVER_SNAPSHOT").map(Into::into),
        })
    }

    fn resize(&mut self, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 || size == self.output.size() {
            return;
        }
        match &mut self.output {
            Output::Layer(chain) => {
                if let Err(e) = chain.resize(&self.gpu, size) {
                    tracing::error!(
                        error = format_args!("{e:#}"),
                        "could not resize the surfaces"
                    );
                    return;
                }
            }
            Output::Bitmap(target) => *target = Offscreen::new(&self.gpu, size.0, size.1),
        }
        // The last frame is the old size: drawing it over the new geometry
        // would read past its end. Nothing to show until the next one.
        self.rgba.clear();
        self.drawn = true;
        self.renderer.resize(&self.gpu, size.0, size.1);
        tracing::info!(width = size.0, height = size.1, "resized");
    }

    /// Frames per second to aim for now (see `matrix_dreams_core::pace`).
    fn target_fps(&self, constrained: bool) -> f32 {
        let Ok(rain) = self.rain.lock() else {
            return pace::LIGHT_FPS;
        };
        // The showcase's rate follows the look on top.
        let t = rain.started.elapsed().as_secs_f32();
        let top = rain.settings.layers(t).pop();
        let (preset, t) = match &top {
            Some(l) if rain.settings.look == Look::Showcase => (rain.layer_preset(l), l.time),
            _ => (&rain.preset, t),
        };
        pace::target_fps(rain.settings.smoothness, preset, rain.seed, t, constrained)
    }

    /// Render the frame that will be shown `ahead` seconds from now:
    /// onto the screen, or into `rgba` for `drawRect:`. With a `period`
    /// (a timer's), the clock is snapped to that grid so motion steps
    /// evenly. Returns whether there is one.
    fn frame(&mut self, ahead: f64, period: f64) -> bool {
        let Ok(mut rain) = self.rain.lock() else {
            return false;
        };
        rain.drawing();
        let Some(rect) = self.world.screens.get(self.index).copied() else {
            return false;
        };
        let (width, _) = self.output.size();
        let since = rain.started.elapsed() + Duration::from_secs_f64(ahead.max(0.0));
        let frame = Frame {
            time: pace::snap(since.as_secs_f64(), period) as f32,
            seed: rain.seed,
            origin: [rect.x, rect.y],
            scale: f64::from(width) / rect.w.max(1.0),
            grid: self.world.grid(&rain.preset),
            fade: fade_in(since),
            fall: matrix_dreams_core::fall_in(since),
            screen: self.index as u32,
            primary: self.index == self.world.reference,
            screens: self.world.screens.len() as u32,
            eye: self.world.eye().0,
            z0: self.world.eye().1,
            main: self.world.main_centre(),
            title: None,
            ripple: None,
            desk: {
                let b = self.world.bounds();
                [b.x, b.y, b.w, b.h]
            },
        };
        // The chosen look, or the showcase's layers, each on its own clock.
        let layers: Vec<(Preset, Frame, f32)> = rain
            .settings
            .layers(frame.time)
            .into_iter()
            .map(|l| {
                let preset = rain.layer_preset(&l).clone();
                let frame = Frame {
                    time: l.time,
                    title: l.title,
                    ripple: l.ripple,
                    grid: self.world.grid(&preset),
                    ..frame
                };
                (preset, frame, l.alpha)
            })
            .collect();
        drop(rain);
        let rendered = match &mut self.output {
            Output::Layer(chain) => self
                .renderer
                .render_layers(&self.gpu, &layers, chain.target())
                .and_then(|()| chain.present(&self.gpu)),
            Output::Bitmap(target) => {
                target.render_layers_into(&self.gpu, &mut self.renderer, &layers, &mut self.rgba)
            }
        };
        if let Err(e) = rendered {
            tracing::error!(error = format_args!("{e:#}"), "frame failed");
            return false;
        }
        self.drawn = false;
        self.frames += 1;
        if self.frames == 1 {
            tracing::info!("first frame rendered");
        }
        if self.frames.is_multiple_of(600) {
            tracing::debug!(frames = self.frames, "running");
        }
        if self.frames == 30
            && let Some(path) = self.snapshot.take()
        {
            let (w, h) = self.output.size();
            let rgba = match &self.output {
                Output::Layer(chain) => chain.read_rgba(),
                Output::Bitmap(_) => self.rgba.clone(),
            };
            match matrix_dreams_gpu::write_png(&path, &rgba, w, h) {
                Ok(()) => tracing::info!(path = %path.display(), "saved snapshot"),
                Err(e) => tracing::error!(error = format_args!("{e:#}"), "could not save snapshot"),
            }
        }
        true
    }
}

struct Ivars {
    state: RefCell<Option<State>>,
    is_preview: Cell<bool>,
    /// Whether the renderer may be started: cleared after a failure and on
    /// a screen switched off in the settings, which stays black.
    enabled: Cell<bool>,
    /// Whether the host stopped this view (`stopAnimation`) since it last
    /// started it; such a view does not start itself again.
    host_stopped: Cell<bool>,
    /// Whether `drawRect:` started the animation itself (for System
    /// Settings' preview) rather than the host.
    self_started: Cell<bool>,
    /// `animateOneFrame` calls, to check on System Settings now and then.
    ticks: Cell<u64>,
    /// The display link pacing the frames (macOS 14 and later): in step
    /// with the screen, at the rate asked for (see `displayLinkFired:`).
    link: RefCell<Option<Retained<CADisplayLink>>>,
    /// The frame rate the link was last asked for.
    rate: Cell<f32>,
    machine: RefCell<Machine>,
    /// The settings file's modification time when the rain started, and
    /// when it was last looked at (see `restart_if_settings_changed`).
    settings_stamp: Cell<Option<std::time::SystemTime>>,
    settings_checked: Cell<Option<Instant>>,
}

define_class!(
    // SAFETY:
    // - ScreenSaverView's subclassing requirement is to override
    //   initWithFrame:isPreview:, which we do.
    // - MatrixDreamsView does not implement Drop (its ivars do the cleanup).
    #[unsafe(super(ScreenSaverView, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MatrixDreamsView"]
    #[ivars = Ivars]
    struct MatrixDreamsView;

    unsafe impl NSObjectProtocol for MatrixDreamsView {}

    impl MatrixDreamsView {
        #[unsafe(method_id(initWithFrame:isPreview:))]
        fn init_with_frame_is_preview(this: Allocated<Self>, frame: NSRect, is_preview: bool) -> Option<Retained<Self>> {
            let this = this.set_ivars(Ivars {
                state: RefCell::new(None),
                is_preview: Cell::new(is_preview),
                enabled: Cell::new(true),
                host_stopped: Cell::new(false),
                self_started: Cell::new(false),
                ticks: Cell::new(0),
                link: RefCell::new(None),
                rate: Cell::new(0.0),
                machine: RefCell::new(Machine::new()),
                settings_stamp: Cell::new(None),
                settings_checked: Cell::new(None),
            });
            // SAFETY: calling the superclass's designated initializer.
            let this: Option<Retained<Self>> = unsafe { msg_send![super(this), initWithFrame: frame, isPreview: is_preview] };
            this.map(|this| {
                let mtm = MainThreadMarker::from(&*this);
                watch_lifecycle(mtm);
                // Where there is no display link (before macOS 14), the
                // host's timer paces the frames: light unless asked for
                // smooth.
                // Auto stays at 30 there (it cannot follow the motion).
                let fps = Settings::load().smoothness.fixed_fps().unwrap_or(pace::LIGHT_FPS);
                // SAFETY: plain setter on a fully initialised view.
                unsafe { this.setAnimationTimeInterval(1.0 / f64::from(fps) as NSTimeInterval) };
                tracing::info!(
                    is_preview,
                    width = frame.size.width,
                    height = frame.size.height,
                    "view created"
                );
                this
            })
        }

        #[unsafe(method(hasConfigureSheet))]
        fn has_configure_sheet(&self) -> bool {
            true
        }

        #[unsafe(method_id(configureSheet))]
        fn configure_sheet(&self) -> Option<Retained<NSWindow>> {
            let mtm = MainThreadMarker::from(self);
            // A fresh sheet on every click: a window kept from an earlier
            // click can come back frozen once the host has wedged. One
            // Options sheet at a time: an earlier one still up here saves
            // and closes first, and any other host is told to do the same.
            let stale = SHEET.with(|cell| {
                cell.borrow().as_ref().is_some_and(|old| old.save_if_open("a newer sheet here"))
            });
            announce_options();
            let sheet = SettingsSheet::new(Settings::load(), mtm);
            let window = sheet.window();
            // The host may release this view as soon as it has the window,
            // and the sheet's controls hold their target weakly, so the
            // controller lives in `SHEET`, not in the view.
            let previous = SHEET.with(|cell| cell.borrow_mut().replace(sheet));
            drop(previous);
            SERVED_OPTIONS.store(true, std::sync::atomic::Ordering::Relaxed);
            tracing::info!(stale, window = window.windowNumber(), "settings sheet requested");
            SHEET.with(|cell| {
                if let Some(sheet) = cell.borrow().as_ref() {
                    sheet.check_shown_later();
                }
            });
            Some(window)
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }

        #[unsafe(method(startAnimation))]
        fn start_animation(&self) {
            // SAFETY: calling the superclass implementation.
            let _: () = unsafe { msg_send![super(self), startAnimation] };
            self.ivars().host_stopped.set(false);
            self.ivars().self_started.set(false);
            self.ivars().enabled.set(true);
            tracing::info!(in_window = self.window().is_some(), "startAnimation");
            self.ensure_state();
            self.start_display_link();
        }

        #[unsafe(method(stopAnimation))]
        fn stop_animation(&self) {
            // SAFETY: calling the superclass implementation.
            let _: () = unsafe { msg_send![super(self), stopAnimation] };
            self.ivars().host_stopped.set(true);
            self.stop_display_link();
            // Let the rain go; a later startAnimation starts or joins one
            // again. The host does not always destroy views it stops.
            let had = self.ivars().state.borrow_mut().take().is_some();
            tracing::info!(had_rain = had, "stopAnimation");
        }

        #[unsafe(method(removeFromSuperview))]
        fn remove_from_superview(&self) {
            // The host sometimes removes a view without ever stopping it.
            self.stop_display_link();
            let had = self.ivars().state.borrow_mut().take().is_some();
            tracing::info!(had_rain = had, "removeFromSuperview");
            // SAFETY: calling the superclass implementation.
            let _: () = unsafe { msg_send![super(self), removeFromSuperview] };
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            // SAFETY: calling the superclass implementation.
            let _: () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            // Out of every window: the host has dropped the view, perhaps
            // without stopping or removing it. The display link holds the
            // view (and the view the link) until stopped, so stop it here,
            // and let the rain go: a view that stays around must not keep
            // the shared rain alive for the next one to join.
            if self.window().is_none() {
                self.stop_display_link();
                let had = self.ivars().state.borrow_mut().take().is_some();
                tracing::info!(had_rain = had, "out of the window");
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: calling the superclass implementation.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            let pixels = self.backing_size();
            // try_: AppKit may call in while a frame holds the state.
            if let Ok(mut state) = self.ivars().state.try_borrow_mut()
                && let Some(state) = state.as_mut()
            {
                state.resize(pixels);
            }
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn view_did_change_backing_properties(&self) {
            // SAFETY: calling the superclass implementation.
            let _: () = unsafe { msg_send![super(self), viewDidChangeBackingProperties] };
            let pixels = self.backing_size();
            // try_: AppKit may call in while a frame holds the state.
            if let Ok(mut state) = self.ivars().state.try_borrow_mut()
                && let Some(state) = state.as_mut()
            {
                state.resize(pixels);
            }
        }

        #[unsafe(method(animateOneFrame))]
        fn animate_one_frame(&self) {
            let ticks = self.ivars().ticks.get() + 1;
            self.ivars().ticks.set(ticks);
            // An animation started for System Settings' preview ends with
            // System Settings (checked every two seconds).
            // About every two seconds, at whatever interval the host calls.
            // SAFETY: plain getter on a fully initialised view.
            let interval = unsafe { self.animationTimeInterval() };
            let every = (2.0 / interval.max(0.001)).round().max(1.0) as u64;
            if self.ivars().self_started.get() && ticks.is_multiple_of(every) && !system_settings_running() {
                tracing::info!("System Settings closed: stopping the preview's animation");
                // SAFETY: plain call on a fully initialised view, on the main
                // thread; no borrow of the view's state is held here.
                unsafe { self.stopAnimation() };
                return;
            }
            self.restart_if_settings_changed();
            self.ensure_state();
            // With a display link, it draws; the host's calls only keep
            // house. A view that had no rain when started gets its link now.
            self.start_display_link();
            if self.ivars().link.borrow().is_some() {
                return;
            }
            // Frames on the layer are on screen already; only bitmaps need
            // `drawRect:`.
            let redraw = self.ivars().state.borrow_mut().as_mut().is_some_and(|state| {
                state.frame(0.0, interval) && matches!(state.output, Output::Bitmap(_))
            });
            if redraw {
                self.setNeedsDisplay(true);
            }
        }

        /// A frame is due on this view's screen: draw the one shown at the
        /// link's target time, then ask for the rate the moment wants.
        #[unsafe(method(displayLinkFired:))]
        fn display_link_fired(&self, link: &CADisplayLink) {
            let ahead = link.targetTimestamp() - CACurrentMediaTime();
            let constrained = self.ivars().machine.borrow_mut().constrained();
            let (redraw, fps) = {
                let mut guard = self.ivars().state.borrow_mut();
                let Some(state) = guard.as_mut() else { return };
                // The target times are the screen's own: no snapping.
                let drawn = state.frame(ahead, 0.0);
                (
                    drawn && matches!(state.output, Output::Bitmap(_)),
                    state.target_fps(constrained),
                )
            };
            if fps != self.ivars().rate.get() {
                tracing::info!(fps, "frame rate");
                link.setPreferredFrameRateRange(frame_rate_range(fps));
                self.ivars().rate.set(fps);
            }
            if redraw {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            // The System Settings preview is often served by a host that only
            // draws the view and never starts it; a view on screen that the
            // host has not stopped starts its own animation, only while
            // System Settings is open (found in NoSignal).
            // SAFETY: plain query on a fully initialised view.
            let animating = unsafe { self.isAnimating() };
            if !animating
                && !self.ivars().host_stopped.get()
                && bounds.size.width >= 1.0
                && bounds.size.height >= 1.0
                && self.window().is_some_and(|w| w.isVisible())
                && system_settings_running()
            {
                tracing::info!("drawn but never started: starting the animation for System Settings");
                self.ivars().self_started.set(true);
                // SAFETY: plain call on a fully initialised view, on the main
                // thread; no borrow of the view's state is held here.
                unsafe { self.startAnimation() };
            }
            self.restart_if_settings_changed();
            // A view the host stopped stays without a rain (black) until it
            // is started again, rather than building one for one draw.
            if !self.ivars().host_stopped.get() {
                self.ensure_state();
            }
            // try_: a draw AppKit asks for while a frame holds the state
            // (presenting commits a CATransaction) is skipped.
            let Ok(mut guard) = self.ivars().state.try_borrow_mut() else {
                return;
            };
            // Nothing new since the last draw: the host is driving the
            // drawing, so render the next frame here and now.
            if let Some(state) = guard.as_mut()
                && state.drawn
            {
                state.frame(0.0, 0.0);
            }
            // Only a frame of exactly the current size (a resize clears it).
            let Some(state) = guard.as_mut().filter(|s| {
                let (w, h) = s.output.size();
                !s.rgba.is_empty() && s.rgba.len() == w as usize * h as usize * 4
            }) else {
                NSColor::blackColor().setFill();
                objc2_app_kit::NSRectFill(bounds);
                return;
            };
            state.drawn = true;
            let (w, h) = state.output.size();
            let rgba = &mut state.rgba;
            let mut planes: [*mut u8; 5] = [
                rgba.as_mut_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ];
            // SAFETY: the plane points at `w * h * 4` initialised bytes that
            // stay alive (borrowed from `state`) for the whole draw, and the
            // geometry arguments describe exactly that buffer.
            let rep = unsafe {
                NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                    NSBitmapImageRep::alloc(),
                    planes.as_mut_ptr(),
                    w as isize,
                    h as isize,
                    8,
                    4,
                    true,
                    false,
                    NSDeviceRGBColorSpace,
                    (w * 4) as isize,
                    32,
                )
            };
            if let Some(rep) = rep {
                rep.drawInRect(bounds);
            }
        }
    }
);

impl MatrixDreamsView {
    /// The size rendered, in device pixels.
    fn backing_size(&self) -> (u32, u32) {
        let size = self.convertSizeToBacking(self.bounds().size);
        (
            size.width.round().max(1.0) as u32,
            size.height.round().max(1.0) as u32,
        )
    }

    /// Pace the frames with a display link on this view (macOS 14 and
    /// later): called in step with its screen, it asks for 30 or 60 frames
    /// a second and the system keeps every frame on screen equally long
    /// (on a 120 Hz display it may even lower the refresh). The host's
    /// timer then only keeps house. Earlier systems keep the host's timer.
    fn start_display_link(&self) {
        if self.ivars().link.borrow().is_some() || self.ivars().state.borrow().is_none() {
            return;
        }
        if !self.respondsToSelector(sel!(displayLinkWithTarget:selector:)) {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::info!(
                    "no display link (before macOS 14): the host's timer paces the frames"
                );
            }
            return;
        }
        // SAFETY: the target is this view and the selector one it
        // implements (`displayLinkFired:`, taking the link); the link holds
        // the view until `stop_display_link` invalidates it.
        let link = unsafe { self.displayLinkWithTarget_selector(self, sel!(displayLinkFired:)) };
        link.setPreferredFrameRateRange(frame_rate_range(pace::LIGHT_FPS));
        // SAFETY: the main run loop and its common modes, on the main
        // thread.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
        self.ivars().rate.set(pace::LIGHT_FPS);
        *self.ivars().link.borrow_mut() = Some(link);
        // SAFETY: plain setter on a fully initialised view.
        unsafe { self.setAnimationTimeInterval(HOUSEKEEPING) };
        tracing::info!("frames paced by the display link");
    }

    fn stop_display_link(&self) {
        if let Some(link) = self.ivars().link.borrow_mut().take() {
            link.invalidate();
        }
    }

    /// Start again with the new settings when the settings file changed
    /// (looked at once a second): Options runs in another process.
    fn restart_if_settings_changed(&self) {
        let iv = self.ivars();
        if iv.state.borrow().is_none() {
            return;
        }
        let now = Instant::now();
        if iv
            .settings_checked
            .get()
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(1))
        {
            return;
        }
        iv.settings_checked.set(Some(now));
        if settings_stamp() == iv.settings_stamp.get() {
            return;
        }
        tracing::info!("the settings changed: starting again with the new ones");
        iv.state.borrow_mut().take();
        iv.enabled.set(true);
        self.ensure_state();
    }

    /// Create the GPU state on first use, once the view has an area and a
    /// screen: a view with none is a "ghost" System Settings makes just to
    /// ask for the Options sheet, and starts nothing. A screen switched off
    /// in the settings stays black.
    fn ensure_state(&self) {
        let bounds = self.bounds().size;
        if !self.ivars().enabled.get()
            || self.ivars().state.borrow().is_some()
            || bounds.width < 1.0
            || bounds.height < 1.0
        {
            return;
        }
        let is_preview = self.ivars().is_preview.get();
        let placed = if is_preview {
            Some((World::single(bounds.width, bounds.height), 0))
        } else {
            placement(self, MainThreadMarker::from(self))
        };
        let Some((world, index)) = placed else {
            if self.window().and_then(|w| w.screen()).is_some() {
                tracing::info!("this screen is switched off: staying black");
                self.ivars().enabled.set(false);
            }
            return;
        };
        self.ivars().settings_stamp.set(settings_stamp());
        match State::new(self, is_preview, world, index, self.backing_size()) {
            Ok(state) => *self.ivars().state.borrow_mut() = Some(state),
            Err(e) => {
                tracing::error!(
                    error = format_args!("{e:#}"),
                    "could not start the renderer"
                );
                // Do not retry every frame.
                self.ivars().enabled.set(false);
            }
        }
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; Lifecycle does not
    // implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MatrixDreamsLifecycle"]
    struct Lifecycle;

    unsafe impl NSObjectProtocol for Lifecycle {}

    impl Lifecycle {
        #[unsafe(method(screenSaverWillStop:))]
        fn screen_saver_will_stop(&self, _note: &NSNotification) {
            leave_host("com.apple.screensaver.willstop");
        }

        #[unsafe(method(systemWillSleep:))]
        fn system_will_sleep(&self, _note: &NSNotification) {
            leave_host("will sleep");
        }

        #[unsafe(method(optionsOpened:))]
        fn options_opened(&self, note: &NSNotification) {
            // Another host's sheet: ours, if it is still up, saves and goes.
            let from = note.object().and_then(|o| o.downcast::<NSString>().ok());
            if from.is_some_and(|pid| pid.to_string() == std::process::id().to_string()) {
                return;
            }
            SHEET.with(|cell| {
                if let Some(sheet) = cell.borrow().as_ref() {
                    sheet.save_if_open("a sheet in another host");
                }
            });
        }
    }
);

thread_local! {
    /// The process's one lifecycle observer, registered by the first view.
    static LIFECYCLE: std::cell::OnceCell<Retained<Lifecycle>> = const { std::cell::OnceCell::new() };
}

/// Quit the host process when the screen saver stops or the Mac goes to
/// sleep.  legacyScreenSaver does not reliably tear a saver down after a
/// run: views it stops are often never destroyed, and the process lingers
/// wedged, so Preview works once and nothing more (Aerial's
/// ScreenSaverMinimal and liquid-glass-screensaver both document it; this
/// is liquid-glass's fix, by way of NoSignal).  The host is disposable:
/// macOS starts a fresh one for the next run, preview or Options.
///
/// Except a host that has served the Options sheet: System Settings keeps
/// its connection to that one, and when it went away under it ("Legacy
/// screen saver did terminate", ViewBridge error 17) Options showed
/// nothing again until System Settings and legacyScreenSaver were
/// restarted.
///
/// And no host at all while System Settings is open: it may be connected to
/// any of them, the one drawing its preview too (NoSignal saw the next
/// Options go to a fresh host and never show after that one quit), and the
/// hosts cannot be told apart.  So only a run started by idle time, with
/// System Settings closed, ends with its host.
fn leave_host(why: &str) {
    if SERVED_OPTIONS.load(std::sync::atomic::Ordering::Relaxed) {
        tracing::info!(why, "staying: this host serves the Options sheet");
        return;
    }
    if system_settings_running() {
        tracing::info!(
            why,
            "staying: System Settings is open and may use this host"
        );
        return;
    }
    tracing::info!(why, "leaving the screen saver host process");
    std::process::exit(0);
}

/// Whether System Settings (still `com.apple.systempreferences`) is running.
fn system_settings_running() -> bool {
    objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str("com.apple.systempreferences"),
    )
    .count()
        > 0
}

/// The distributed notification a new Options sheet sends, with this
/// process's id as its object (sandboxed hosts may send a string, nothing
/// more), so that other Matrix Dreams hosts save and close theirs.
const OPTIONS_OPENED: &str = "com.kay-dutch.matrixdreams.options-opened";

/// Tell the other Matrix Dreams hosts that this one now shows the Options sheet.
fn announce_options() {
    let pid = NSString::from_str(&std::process::id().to_string());
    // SAFETY: a notification name and a string object, as the distributed
    // centre requires; no user info.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter()
            .postNotificationName_object_userInfo_deliverImmediately(
                &NSString::from_str(OPTIONS_OPENED),
                Some(&pid),
                None,
                true,
            );
    }
}

/// Whether this process has handed System Settings an Options sheet.
static SERVED_OPTIONS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Register the process-wide observer for the saver stopping and for sleep
/// (once; on the main thread).
fn watch_lifecycle(mtm: MainThreadMarker) {
    LIFECYCLE.with(|cell| {
        cell.get_or_init(|| {
            let this = Lifecycle::alloc(mtm).set_ivars(());
            // SAFETY: NSObject's plain init.
            let this: Retained<Lifecycle> = unsafe { msg_send![super(this), init] };
            // SAFETY: the observer is kept alive in `LIFECYCLE` for the life
            // of the process, and the selectors are methods of its class
            // taking one NSNotification.
            unsafe {
                NSDistributedNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(screenSaverWillStop:),
                    Some(&NSString::from_str("com.apple.screensaver.willstop")),
                    None,
                );
                NSWorkspace::sharedWorkspace()
                    .notificationCenter()
                    .addObserver_selector_name_object(
                        &this,
                        sel!(systemWillSleep:),
                        Some(objc2_app_kit::NSWorkspaceWillSleepNotification),
                        None,
                    );
                NSDistributedNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &this,
                    sel!(optionsOpened:),
                    Some(&NSString::from_str(OPTIONS_OPENED)),
                    None,
                );
            }
            tracing::info!("watching for the saver stopping and for sleep");
            this
        });
    });
}

/// The settings file's modification time, if there is one.
fn settings_stamp() -> Option<std::time::SystemTime> {
    std::fs::metadata(Settings::path()?).ok()?.modified().ok()
}

thread_local! {
    /// The latest settings sheet's controller, kept until the next Options
    /// click replaces it.  Only the main thread touches it.
    static SHEET: RefCell<Option<Retained<SettingsSheet>>> = const { RefCell::new(None) };
}

/// The controls of the settings sheet.
struct SheetIvars {
    window: Retained<NSWindow>,
    /// Film and look, one list (`VARIATIONS`).
    variation: Retained<NSPopUpButton>,
    effects: Retained<NSButton>,
    frequency: Retained<NSPopUpButton>,
    smoothness: Retained<NSPopUpButton>,
    speed: Retained<NSPopUpButton>,
    effects_3d: Retained<NSButton>,
    /// One per screen, left to right. They tick and untick freely, in any
    /// order; with none ticked, Save saves the first on
    /// (`Settings::normalized`, in `write_settings`).
    screens: Vec<Retained<NSButton>>,
    /// The panel the controls moved to when System Settings did not show
    /// the sheet (see `SettingsSheet::check_shown`).
    panel: RefCell<Option<Retained<NSPanel>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; SettingsSheet does
    // not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MatrixDreamsSettingsSheet"]
    #[ivars = SheetIvars]
    struct SettingsSheet;

    unsafe impl NSObjectProtocol for SettingsSheet {}

    impl SettingsSheet {
        #[unsafe(method(save:))]
        fn save(&self, _sender: Option<&AnyObject>) {
            self.write_settings();
            self.close();
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            self.close();
        }

        /// A timed look at whether System Settings shows the sheet; `stage`
        /// is the delay as text.
        #[unsafe(method(checkShown:))]
        fn check_shown_selector(&self, stage: &NSString) {
            self.check_shown(&stage.to_string());
        }

        /// While the controls are in the panel: close it once System
        /// Settings has gone.
        #[unsafe(method(watchPanel:))]
        fn watch_panel(&self, _sender: Option<&AnyObject>) {
            if self.ivars().panel.borrow().is_none() {
                return;
            }
            if system_settings_running() {
                self.perform_later(sel!(watchPanel:), None, 0.5);
            } else {
                tracing::info!("System Settings closed: closing the Options panel");
                self.close();
            }
        }

        #[unsafe(method(variationChanged:))]
        fn variation_changed(&self, _sender: Option<&AnyObject>) {
            self.update_effects();
        }

        #[unsafe(method(patreon:))]
        fn patreon(&self, _sender: Option<&AnyObject>) {
            if let Some(url) = NSURL::URLWithString(&NSString::from_str(PATREON_URL)) {
                let opened = NSWorkspace::sharedWorkspace().openURL(&url);
                tracing::info!(url = PATREON_URL, opened, "support link");
            }
        }
    }
);

/// The host's timer interval when a display link draws: housekeeping only.
const HOUSEKEEPING: NSTimeInterval = 0.25;

/// A display link's range for exactly `fps` frames a second.
fn frame_rate_range(fps: f32) -> CAFrameRateRange {
    CAFrameRateRange {
        minimum: fps,
        maximum: fps,
        preferred: fps,
    }
}

/// Where the support link goes.
const PATREON_URL: &str = "https://patreon.com/k_dutch";

impl SettingsSheet {
    /// Build the sheet showing `settings`.
    fn new(settings: Settings, mtm: MainThreadMarker) -> Retained<Self> {
        let (w, h) = (440.0, 410.0);
        // SAFETY: a plain titled panel; the style and backing values are
        // ordinary constants.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // A window made from Rust must not release itself on close: the
        // `Retained` here owns it.
        // SAFETY: turning the flag off is what makes holding the window in a
        // `Retained` sound; it is set before anything can close the window.
        unsafe { window.setReleasedWhenClosed(false) };
        let content = window.contentView().expect("a window has a content view");
        let label = |text: &str, x: f64, y: f64, width: f64| {
            let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
            l.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, 20.0)));
            content.addSubview(&l);
        };
        let popup = |x: f64, y: f64, width: f64, items: &[String], selected: isize| {
            let p = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(NSPoint::new(x, y), NSSize::new(width, 26.0)),
                false,
            );
            for item in items {
                p.addItemWithTitle(&NSString::from_str(item));
            }
            p.selectItemAtIndex(selected);
            content.addSubview(&p);
            p
        };

        let title = NSTextField::labelWithString(
            &NSString::from_str(&format!("Matrix Dreams v{}", env!("CARGO_PKG_VERSION"))),
            mtm,
        );
        title.setFont(Some(&NSFont::boldSystemFontOfSize(14.0)));
        title.setAlignment(NSTextAlignment::Center);
        title.setFrame(NSRect::new(
            NSPoint::new(20.0, h - 34.0),
            NSSize::new(w - 40.0, 22.0),
        ));
        content.addSubview(&title);

        let mut y = h - 76.0;
        label("Show", 20.0, y + 3.0, 140.0);
        let variation_items: Vec<String> = VARIATIONS
            .iter()
            .map(|&(film, look)| variation_name(film, look))
            .collect();
        let variation = popup(
            160.0,
            y,
            260.0,
            &variation_items,
            variation_index(settings.film, settings.look) as isize,
        );
        y -= 40.0;
        label("Effects", 20.0, y + 3.0, 140.0);
        // SAFETY: no target yet; it is set once `this` exists.
        let effects = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str("On"), None, None, mtm)
        };
        effects.setFrame(NSRect::new(NSPoint::new(160.0, y), NSSize::new(60.0, 26.0)));
        effects.setState(if settings.effects {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&effects);
        let frequency_items: Vec<String> =
            FREQUENCIES.iter().map(|f| f.name().to_string()).collect();
        let frequency = popup(
            230.0,
            y,
            190.0,
            &frequency_items,
            FREQUENCIES
                .iter()
                .position(|&f| f == settings.effect_frequency)
                .unwrap_or(1) as isize,
        );

        y -= 40.0;
        label("3D effects", 20.0, y + 3.0, 140.0);
        // SAFETY: no target needed: its state is read on Save.
        let effects_3d = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str("On"), None, None, mtm)
        };
        effects_3d.setFrame(NSRect::new(NSPoint::new(160.0, y), NSSize::new(60.0, 26.0)));
        effects_3d.setState(if settings.effects_3d {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&effects_3d);

        y -= 40.0;
        label("Frame rate", 20.0, y + 3.0, 140.0);
        let smoothness_items: Vec<String> =
            SMOOTHNESSES.iter().map(|s| s.name().to_string()).collect();
        let smoothness = popup(
            160.0,
            y,
            260.0,
            &smoothness_items,
            SMOOTHNESSES
                .iter()
                .position(|&s| s == settings.smoothness)
                .unwrap_or(2) as isize,
        );

        y -= 40.0;
        label("Speed", 20.0, y + 3.0, 140.0);
        let speed_items: Vec<String> = SPEEDS.iter().map(|s| s.name().to_string()).collect();
        let speed = popup(
            160.0,
            y,
            260.0,
            &speed_items,
            SPEEDS
                .iter()
                .position(|&s| s == settings.speed)
                .unwrap_or(0) as isize,
        );

        y -= 40.0;
        label("Screens", 20.0, y + 3.0, 140.0);
        // One checkbox per screen, left to right as the desktop has them,
        // the primary marked; four to a row.
        let all = screens_left_to_right(mtm);
        let primary = all
            .iter()
            .position(|s| s.frame().origin.x == 0.0 && s.frame().origin.y == 0.0)
            .unwrap_or(0);
        // Each box after the last by its own width: "1 (main)" at a fixed
        // spacing overlapped box 2.
        let mut next_x = 160.0;
        let screens: Vec<Retained<NSButton>> = (0..all.len().max(1))
            .map(|i| {
                let title = if i == primary {
                    format!("{} (main)", i + 1)
                } else {
                    (i + 1).to_string()
                };
                // SAFETY: no target yet; it is set once `this` exists.
                let b = unsafe {
                    NSButton::checkboxWithTitle_target_action(
                        &NSString::from_str(&title),
                        None,
                        None,
                        mtm,
                    )
                };
                let (col, row) = (i % 4, i / 4);
                if col == 0 {
                    next_x = 160.0;
                }
                let width = if i == primary { 90.0 } else { 50.0 };
                b.setFrame(NSRect::new(
                    NSPoint::new(next_x, y - row as f64 * 24.0),
                    NSSize::new(width, 26.0),
                ));
                next_x += width + 6.0;
                b.setState(if settings.monitor_on(i) {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
                content.addSubview(&b);
                b
            })
            .collect();

        let this = Self::alloc(mtm).set_ivars(SheetIvars {
            window,
            variation,
            effects,
            frequency,
            smoothness,
            speed,
            effects_3d,
            screens,
            panel: RefCell::new(None),
        });
        // SAFETY: NSObject's plain init.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // SAFETY: the target is `this`, kept alive in `SHEET` until the
        // next sheet replaces this one, after this sheet has ended.
        unsafe {
            let iv = this.ivars();
            iv.variation.setTarget(Some(&this));
            iv.variation.setAction(Some(sel!(variationChanged:)));
            iv.effects.setTarget(Some(&this));
            iv.effects.setAction(Some(sel!(variationChanged:)));
            iv.effects_3d.setTarget(Some(&this));
            iv.effects_3d.setAction(Some(sel!(variationChanged:)));
        }
        this.update_effects();

        let button = |title: &str, x: f64, action: objc2::runtime::Sel| {
            // SAFETY: the target is `this`, kept alive in `SHEET`.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(&this),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(NSRect::new(NSPoint::new(x, 36.0), NSSize::new(96.0, 32.0)));
            content.addSubview(&b);
            b
        };
        let cancel = button("Cancel", w - 220.0, sel!(cancel:));
        let save = button("Save", w - 116.0, sel!(save:));
        save.setKeyEquivalent(&NSString::from_str("\r"));
        cancel.setKeyEquivalent(&NSString::from_str("\u{1b}"));

        // A small link in the bottom right corner.
        // SAFETY: the target is `this`, kept alive like the buttons above.
        let link = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str("Support this project on Patreon"),
                Some(&this),
                Some(sel!(patreon:)),
                mtm,
            )
        };
        link.setBordered(false);
        link.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        link.setContentTintColor(Some(&NSColor::linkColor()));
        link.setAlignment(NSTextAlignment::Right);
        link.setFrame(NSRect::new(
            NSPoint::new(w - 260.0, 8.0),
            NSSize::new(244.0, 22.0),
        ));
        content.addSubview(&link);

        // Bottom left, small: what this is, and what it is not.
        let note = NSTextField::wrappingLabelWithString(
            &NSString::from_str(
                "Unofficial fan project built on open source. Not affiliated with the films or their studios.",
            ),
            mtm,
        );
        note.setFont(Some(&NSFont::systemFontOfSize(10.0)));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        note.setFrame(NSRect::new(
            NSPoint::new(20.0, 8.0),
            NSSize::new(190.0, 56.0),
        ));
        content.addSubview(&note);
        this
    }

    /// Write the settings as the controls stand.
    fn write_settings(&self) {
        let iv = self.ivars();
        let index = |popup: &NSPopUpButton| popup.indexOfSelectedItem().max(0) as usize;
        let saved = Settings::load();
        let (film, look) = VARIATIONS
            .get(index(&iv.variation))
            .copied()
            .unwrap_or(VARIATIONS[0]);
        let settings = Settings {
            film,
            look,
            effects: iv.effects.state() == NSControlStateValueOn,
            effect_frequency: FREQUENCIES
                .get(index(&iv.frequency))
                .copied()
                .unwrap_or_default(),
            smoothness: SMOOTHNESSES
                .get(index(&iv.smoothness))
                .copied()
                .unwrap_or_default(),
            speed: SPEEDS.get(index(&iv.speed)).copied().unwrap_or_default(),
            effects_3d: iv.effects_3d.state() == NSControlStateValueOn,
            monitors: iv
                .screens
                .iter()
                .map(|b| b.state() == NSControlStateValueOn)
                .collect(),
            ..saved
        }
        .normalized();
        if let Err(e) = settings.save() {
            tracing::error!(error = %e, "could not save settings");
        }
    }

    fn window(&self) -> Retained<NSWindow> {
        self.ivars().window.clone()
    }

    /// The effects switch only where the chosen variation has effects (the
    /// trace's are its intro; the corridor has none); the frequency only
    /// with timed effects, switched on.
    fn update_effects(&self) {
        let iv = self.ivars();
        let index = iv.variation.indexOfSelectedItem().max(0) as usize;
        let (film, look) = VARIATIONS.get(index).copied().unwrap_or(VARIATIONS[0]);
        let preset = film.preset_in(look);
        let (has, timed) = (preset.has_effects(), preset.effects);
        iv.effects.setEnabled(has);
        // The frequency sets the one schedule of every effect: the films'
        // with Effects on, the column wave with 3D effects on.
        let wave_on = preset.lift && iv.effects_3d.state() == NSControlStateValueOn;
        iv.frequency
            .setEnabled((timed && iv.effects.state() == NSControlStateValueOn) || wave_on);
        iv.effects_3d
            .setEnabled(variation_has_3d_effects(film, look));
    }

    /// If this sheet is still up, save what it shows and close it, giving
    /// way to `newer`; returns whether it was up.
    fn save_if_open(&self, newer: &str) -> bool {
        let window = self.window();
        let in_panel = self.ivars().panel.borrow().is_some();
        if !in_panel && window.sheetParent().is_none() && !window.isVisible() {
            return false;
        }
        tracing::info!(newer, "an Options sheet still up saves and closes");
        self.write_settings();
        self.close();
        true
    }

    /// Call `selector` on this sheet after `delay` seconds, in every run
    /// loop mode (the host may be in a modal one).
    fn perform_later(&self, selector: objc2::runtime::Sel, arg: Option<&AnyObject>, delay: f64) {
        let modes = NSArray::from_retained_slice(&[NSString::from_str("kCFRunLoopCommonModes")]);
        // SAFETY: `performSelector:withObject:afterDelay:inModes:` retains
        // the receiver and the argument until it fires; `selector` is a
        // method of this class taking one object.
        unsafe {
            let _: () = msg_send![
                self,
                performSelector: selector,
                withObject: arg,
                afterDelay: delay,
                inModes: &*modes
            ];
        }
    }

    /// Look at the sheet 0.1, 0.6 and 1.5 s after handing it over.
    fn check_shown_later(&self) {
        for stage in ["0.1", "0.6", "1.5"] {
            let delay: f64 = stage.parse().expect("a number");
            let arg = NSString::from_str(stage);
            self.perform_later(sel!(checkShown:), Some(&arg), delay);
        }
    }

    /// Whether System Settings shows the sheet; at 0.6 s, if it plainly
    /// does not, move the controls to a panel of our own.
    ///
    /// Apple's bug (macOS 26/27; found by NoSignal, after ascii-reef 1.0.6
    /// and ReMystery): after the screen saver list in System Settings is
    /// closed and opened again, or another saver picked, `configureSheet`
    /// is called and the sheet begun in this process, but it never reaches
    /// System Settings: ViewBridge holds it until the window it is attached
    /// to is joined to a view over there, which no longer happens.  The
    /// pending sheet also keeps the Options button dead until System
    /// Settings restarts.  Ending it frees the button; the panel keeps the
    /// settings reachable.  Shown means any of: the sheet's own window is
    /// on screen (a plain host, like the test harness); System Settings
    /// has an on-screen window of the sheet's size (how macOS 27 shows it,
    /// between 0.1 and 0.6 s after the click); the sheet reports itself
    /// visible (true by 0.6 s when shown, false while it hangs).
    /// `MATRIX_DREAMS_SHEET_FORCE_PANEL=1` moves it to the panel anyway.
    fn check_shown(&self, stage: &str) {
        if self.ivars().panel.borrow().is_some() {
            return;
        }
        let window = self.window();
        let Some(parent) = window.sheetParent() else {
            tracing::info!(
                stage,
                visible = window.isVisible(),
                "sheet check: not attached (ended or never begun)"
            );
            return;
        };
        let size = window.frame().size;
        let windows = on_screen_windows();
        let me = i64::from(std::process::id());
        let ours = windows
            .iter()
            .any(|w| w.number == window.windowNumber() as i64);
        let similar: Vec<String> = windows
            .iter()
            .filter(|w| {
                w.pid != me
                    && (w.width - size.width).abs() <= 40.0
                    && (w.height - size.height).abs() <= 60.0
            })
            .map(|w| {
                format!(
                    "{}[{}] {}x{} layer {}",
                    w.owner, w.pid, w.width, w.height, w.layer
                )
            })
            .collect();
        let occluded_visible = window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible);
        tracing::info!(
            stage,
            ours_on_screen = ours,
            ?similar,
            visible = window.isVisible(),
            occluded_visible,
            parent = parent.windowNumber(),
            "sheet check"
        );
        let forced = std::env::var_os("MATRIX_DREAMS_SHEET_FORCE_PANEL").is_some();
        let shown = ours || !similar.is_empty() || occluded_visible;
        if stage == "0.6" && (forced || !shown) {
            self.move_to_panel(&parent, &windows);
        }
    }

    /// End the pending sheet and show its controls in a floating panel over
    /// System Settings.
    fn move_to_panel(&self, parent: &NSWindow, windows: &[WindowInfo]) {
        let mtm = MainThreadMarker::from(self);
        let window = self.window();
        parent.endSheet(&window);
        window.orderOut(None);
        let Some(content) = window.contentView() else {
            return;
        };
        window.setContentView(None);
        let size = content.frame().size;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            NSWindowStyleMask::Titled | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: as for the sheet: the `Retained` owns the panel.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitle(&NSString::from_str("Matrix Dreams Options"));
        panel.setContentView(Some(&content));
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        // NSModalPanelWindowLevel: above System Settings' own windows.
        panel.setLevel(8);
        match system_settings_frame(windows, mtm) {
            Some(frame) => {
                let origin = NSPoint::new(
                    frame.origin.x + (frame.size.width - size.width) / 2.0,
                    frame.origin.y + (frame.size.height - size.height) / 2.0,
                );
                panel.setFrameOrigin(origin);
            }
            None => panel.center(),
        }
        panel.orderFrontRegardless();
        panel.makeKeyWindow();
        tracing::info!(
            panel = panel.windowNumber(),
            "System Settings did not show the sheet: ended it and opened the Options panel"
        );
        self.ivars().panel.replace(Some(panel));
        self.perform_later(sel!(watchPanel:), None, 0.5);
    }

    /// End the sheet the way the host began it, so its completion handler
    /// runs and System Settings can show the sheet again later (or close
    /// the panel the controls moved to).  The controller stays in `SHEET`
    /// until the next click replaces it.
    fn close(&self) {
        if let Some(panel) = self.ivars().panel.take() {
            panel.orderOut(None);
            tracing::info!("Options panel closed");
            return;
        }
        let window = self.ivars().window.clone();
        let parent = window.sheetParent();
        match &parent {
            Some(parent) => parent.endSheet(&window),
            None => window.orderOut(None),
        }
        tracing::info!(had_parent = parent.is_some(), "settings sheet closed");
    }
}

/// One on-screen window, as the window server describes it.
#[derive(Debug)]
struct WindowInfo {
    number: i64,
    pid: i64,
    layer: i64,
    owner: String,
    /// Top-left origin, global coordinates of the window server.
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    /// Returns a CFArray of CFDictionary, owned by the caller.
    fn CGWindowListCopyWindowInfo(
        option: u32,
        relative_to: u32,
    ) -> *mut NSArray<NSDictionary<NSString, AnyObject>>;
}

/// The windows on screen now (window bounds and owners need no permission;
/// titles would, and are not asked for).
fn on_screen_windows() -> Vec<WindowInfo> {
    const ON_SCREEN_ONLY: u32 = 1;
    const EXCLUDE_DESKTOP: u32 = 16;
    // SAFETY: a "Copy" function: the array is ours to release, which
    // `Retained::from_raw` takes over; CFArray and NSArray are toll-free
    // bridged, as are the dictionaries, strings and numbers inside.
    let Some(list) = (unsafe {
        Retained::from_raw(CGWindowListCopyWindowInfo(
            ON_SCREEN_ONLY | EXCLUDE_DESKTOP,
            0,
        ))
    }) else {
        return Vec::new();
    };
    let number = |d: &NSDictionary<NSString, AnyObject>, key: &str| -> f64 {
        d.objectForKey(&NSString::from_str(key))
            .and_then(|o| o.downcast::<NSNumber>().ok())
            .map_or(0.0, |n| n.doubleValue())
    };
    list.iter()
        .map(|d| {
            let bounds = d
                .objectForKey(&NSString::from_str("kCGWindowBounds"))
                .and_then(|o| o.downcast::<NSDictionary>().ok());
            // SAFETY: the bounds dictionary maps the strings X, Y, Width and
            // Height to numbers.
            let bounds: Option<Retained<NSDictionary<NSString, AnyObject>>> =
                bounds.map(|b| unsafe { Retained::cast_unchecked(b) });
            let edge = |key: &str| bounds.as_ref().map_or(0.0, |b| number(b, key));
            WindowInfo {
                number: number(&d, "kCGWindowNumber") as i64,
                pid: number(&d, "kCGWindowOwnerPID") as i64,
                layer: number(&d, "kCGWindowLayer") as i64,
                owner: d
                    .objectForKey(&NSString::from_str("kCGWindowOwnerName"))
                    .and_then(|o| o.downcast::<NSString>().ok())
                    .map_or_else(String::new, |s| s.to_string()),
                x: edge("X"),
                y: edge("Y"),
                width: edge("Width"),
                height: edge("Height"),
            }
        })
        .collect()
}

/// System Settings' main window, in AppKit screen coordinates.
fn system_settings_frame(windows: &[WindowInfo], mtm: MainThreadMarker) -> Option<NSRect> {
    let pids: Vec<i64> =
        objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str("com.apple.systempreferences"),
        )
        .iter()
        .map(|app| {
            // SAFETY: `processIdentifier` takes nothing and returns a pid_t.
            let pid: i32 = unsafe { msg_send![&*app, processIdentifier] };
            i64::from(pid)
        })
        .collect();
    let main = windows
        .iter()
        .filter(|w| w.layer == 0 && pids.contains(&w.pid))
        .max_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height)))?;
    // The window server counts down from the top of the first screen.
    let top = NSScreen::screens(mtm).iter().next()?.frame().size.height;
    Some(NSRect::new(
        NSPoint::new(main.x, top - main.y - main.height),
        NSSize::new(main.width, main.height),
    ))
}

unsafe extern "C" {
    /// `src/oslog.c`: one line to the unified log, public text.
    fn matrix_dreams_os_log(message: *const std::ffi::c_char);
}

/// Log lines go to stderr, to the unified log (read with `log show
/// --predicate 'subsystem == "com.kay-dutch.matrixdreams"'`) and, when it can be
/// opened, to `$HOME/Library/Logs/MatrixDreams/saver.log`, so that what happens
/// inside the screen-saver host can be read afterwards.
#[derive(Clone)]
struct Tee {
    file: Option<Arc<Mutex<std::fs::File>>>,
}

impl Tee {
    fn open() -> Tee {
        let file = std::env::var_os("HOME")
            .map(|h| std::path::PathBuf::from(h).join("Library/Logs/MatrixDreams"))
            .and_then(|dir| {
                std::fs::create_dir_all(&dir).ok()?;
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("saver.log"))
                    .ok()
            })
            .map(|f| Arc::new(Mutex::new(f)));
        Tee { file }
    }
}

impl std::io::Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        let line = String::from_utf8_lossy(buf);
        let line = line.trim_end();
        if !line.is_empty()
            && let Ok(c) = std::ffi::CString::new(line)
        {
            // SAFETY: a valid NUL-terminated string for the duration of the
            // call; the shim copies it into the log.
            unsafe { matrix_dreams_os_log(c.as_ptr()) };
        }
        if let Some(file) = &self.file
            && let Ok(mut f) = file.lock()
        {
            let _ = f.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(file) = &self.file
            && let Ok(mut f) = file.lock()
        {
            let _ = f.flush();
        }
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Tee {
    type Writer = Tee;

    fn make_writer(&'a self) -> Tee {
        self.clone()
    }
}

/// `define_class!` creates the Objective-C class lazily, on first use from
/// Rust.  legacyScreenSaver looks the principal class up by name as soon as
/// the bundle loads, so register it from a static initializer.
unsafe extern "C" fn register_class() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("MATRIX_DREAMS_LOG").unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new(
                    "info,wgpu=warn,wgpu_core=warn,wgpu_hal=warn,naga=warn",
                )
            }),
        )
        .with_writer(Tee::open())
        .with_target(false)
        .compact()
        .try_init();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        process = std::env::args().next().unwrap_or_default(),
        "MatrixDreams.saver loaded"
    );
    let _ = MatrixDreamsView::class();
}

#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static REGISTER_CLASS: unsafe extern "C" fn() = register_class;
