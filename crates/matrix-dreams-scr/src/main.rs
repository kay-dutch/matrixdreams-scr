//! Matrix Dreams as a screensaver: windows, the GPU renderer, and the
//! screensaver shell.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod cli;
mod configure;
mod power;
mod present;
mod priority;
mod viewer;

use std::time::Instant;

use anyhow::{Context, Result};
use clap::Parser;
use matrix_dreams_core::Settings;
use matrix_dreams_core::world::{Rect, World};
use matrix_dreams_gpu::{DUMP_FORMAT, Frame, Gpu, Renderer};

use cli::{Cli, Mode};

/// Log lines go to stderr and to `matrix-dreams-scr.log` beside the settings
/// file (the Windows build has no console). Runs append; the file starts
/// over past 1 MB.
#[derive(Clone)]
struct Tee {
    file: Option<std::sync::Arc<std::sync::Mutex<std::fs::File>>>,
}

impl Tee {
    fn open() -> Tee {
        let file = Settings::path()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .and_then(|dir| {
                std::fs::create_dir_all(&dir).ok()?;
                let path = dir.join("matrix-dreams-scr.log");
                let too_big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20);
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(!too_big)
                    .truncate(too_big)
                    .write(true)
                    .open(path)
                    .ok()
            })
            .map(|f| std::sync::Arc::new(std::sync::Mutex::new(f)));
        Tee { file }
    }
}

impl std::io::Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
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

fn init_logging() {
    tracing_subscriber::fmt()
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
        .init();
    // A panic would otherwise vanish with the missing console.
    std::panic::set_hook(Box::new(|info| {
        tracing::error!(%info, "panic");
    }));
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        args = ?std::env::args().skip(1).collect::<Vec<_>>(),
        "matrix-dreams-scr starting"
    );
}

/// What to draw for `base` (its time from the start): the chosen look, or
/// the showcase's layers, each with its preset (and `--tune`), its own
/// clock and grid, and how much of it shows.
fn layers_at(
    settings: &Settings,
    tune: Option<&str>,
    world: &World,
    base: Frame,
) -> Vec<(matrix_dreams_core::film::Preset, Frame, f32)> {
    settings
        .layers(base.time)
        .into_iter()
        .map(|l| {
            let mut preset = settings.layer_preset(&l);
            if let Some(tune) = tune {
                // Checked at start-up.
                let _ = preset.tune(tune);
            }
            let frame = Frame {
                time: l.time,
                title: l.title,
                ripple: l.ripple,
                grid: world.grid(&preset),
                ..base
            };
            (preset, frame, l.alpha)
        })
        .collect()
}

/// `--bench`: `frames` frames of one screen of `--size`, offscreen, back
/// to back (the clock advancing 1/30 s a frame from `--seconds`), timed
/// on the wall clock once the GPU has finished them all.
fn bench(cli: &Cli, settings: &Settings, frames: u32) -> Result<()> {
    let world = desk(cli, 1.0);
    let mut preset = settings.preset();
    if let Some(tune) = &cli.tune {
        preset.tune(tune)?;
    }
    let rect = world.screens[0];
    let (w, h) = (rect.w.max(1.0) as u32, rect.h.max(1.0) as u32);
    let gpu = Gpu::headless()?;
    let mut renderer = Renderer::new(&gpu, DUMP_FORMAT, w, h)?;
    let target = matrix_dreams_gpu::Offscreen::new(&gpu, w, h);
    let frame_at = |i: u32| Frame {
        time: cli.seconds as f32 + i as f32 / 30.0,
        seed: cli.seed(),
        origin: [rect.x, rect.y],
        scale: 1.0,
        grid: world.grid(&preset),
        fade: 1.0,
        fall: 1.0,
        screen: 0,
        primary: true,
        screens: 1,
        eye: world.eye().0,
        z0: world.eye().1,
        main: world.main_centre(),
        title: None,
        ripple: None,
        desk: [rect.x, rect.y, rect.w, rect.h],
    };
    // Warm up: pipelines, the GPU's clocks.
    for i in 0..30 {
        renderer.render(&gpu, &preset, &frame_at(i), target.view());
    }
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .context("waiting for the GPU")?;
    let started = Instant::now();
    for i in 0..frames {
        renderer.render(&gpu, &preset, &frame_at(i), target.view());
    }
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .context("waiting for the GPU")?;
    let per = started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
    tracing::info!(
        width = w,
        height = h,
        look = ?settings.look,
        frames,
        ms_per_frame = format_args!("{per:.3}"),
        "bench"
    );
    Ok(())
}

/// `--dump`: one screen of `--size`, or the desktop of `--screens`, each
/// screen drawn where it sits, at `--seconds` on the clock.
fn dump(cli: &Cli, settings: &Settings, path: &std::path::Path) -> Result<()> {
    let scale = cli.scale.clamp(0.25, 8.0);
    let world = desk(cli, scale);
    let mut preset = settings.preset();
    if let Some(tune) = &cli.tune {
        preset.tune(tune)?;
    }
    let grid = world.grid(&preset);
    let bounds = world.bounds();
    let px = |v: f64| (v * scale).round() as i64;
    let (width, height) = (px(bounds.w).max(1) as u32, px(bounds.h).max(1) as u32);
    let gpu = Gpu::headless()?;
    let started = Instant::now();
    let mut picture = vec![0u8; width as usize * height as usize * 4];
    for (i, rect) in world.screens.iter().enumerate() {
        let (w, h) = (px(rect.w).max(1) as u32, px(rect.h).max(1) as u32);
        let mut renderer = Renderer::new(&gpu, DUMP_FORMAT, w, h)?;
        let frame = Frame {
            time: cli.seconds as f32,
            seed: cli.seed(),
            origin: [rect.x, rect.y],
            scale,
            grid,
            fade: 1.0,
            // The fall-in shows (it lasts the first seconds); the fade not.
            fall: matrix_dreams_core::fall_in(std::time::Duration::from_secs_f64(cli.seconds)),
            screen: i as u32,
            primary: i == world.reference,
            screens: world.screens.len() as u32,
            eye: world.eye().0,
            z0: world.eye().1,
            main: world.main_centre(),
            title: None,
            ripple: None,
            desk: {
                let b = world.bounds();
                [b.x, b.y, b.w, b.h]
            },
        };
        let layers = layers_at(settings, cli.tune.as_deref(), &world, frame);
        let mut rgba = Vec::new();
        matrix_dreams_gpu::Offscreen::new(&gpu, w, h).render_layers_into(
            &gpu,
            &mut renderer,
            &layers,
            &mut rgba,
        )?;
        if std::env::var_os("MATRIX_DREAMS_DEBUG_HEADS").is_some() {
            log_heads(&preset, &frame, rect, bounds, scale);
        }
        let (x0, y0) = (
            px(rect.x - bounds.x) as usize,
            px(rect.y - bounds.y) as usize,
        );
        for (y, row) in rgba.chunks_exact(w as usize * 4).enumerate() {
            let at = ((y0 + y) * width as usize + x0) * 4;
            let end = (at + row.len()).min(picture.len());
            picture[at..end].copy_from_slice(&row[..end - at]);
        }
    }
    let pool = matrix_dreams_core::effects::Pool::of(&preset);
    if pool.any() {
        let only = matrix_dreams_core::effects::KINDS
            .iter()
            .find(|k| **k as u32 == preset.effect_only)
            .copied();
        if let Some(e) = matrix_dreams_core::effects::at(
            cli.seed(),
            cli.seconds as f32,
            only,
            preset.effect_every,
            pool,
        ) {
            tracing::info!(kind = ?e.kind, age = e.age, at = ?e.at, "effect under way");
        }
    }
    matrix_dreams_gpu::write_png(path, &picture, width, height)?;
    tracing::info!(
        path = %path.display(),
        width,
        height,
        screens = world.screens.len(),
        film = settings.film.number(),
        cell = format_args!("{:.1}x{:.1} pt", grid.cell_w, grid.cell_h),
        ms = format_args!("{:.1}", started.elapsed().as_secs_f64() * 1000.0),
        "wrote dump"
    );
    Ok(())
}

/// `MATRIX_DREAMS_DEBUG_HEADS`: where the heads are in a dump, from the
/// rain model (pixel centres in the picture), for crops and comparisons.
fn log_heads(
    preset: &matrix_dreams_core::Preset,
    frame: &Frame,
    rect: &Rect,
    bounds: Rect,
    scale: f64,
) {
    let rain = matrix_dreams_core::rain::Rain::new(preset.clone(), frame.seed);
    let g = frame.grid;
    let (c0, r0) = g.cell_at(rect.x, rect.y);
    let (c1, r1) = g.cell_at(rect.x + rect.w, rect.y + rect.h);
    for c in c0..=c1 {
        for r in r0..=r1 {
            if rain.cell(c, r, frame.time).head {
                let x = ((f64::from(c) + 0.5) * g.cell_w - bounds.x) * scale;
                let y = ((f64::from(r) + 0.5) * g.cell_h - bounds.y) * scale;
                tracing::info!(x = x.round(), y = y.round(), "head");
            }
        }
    }
}

/// `--record`: `--seconds` of one screen of `--size`, rendered offscreen at
/// exact times (a smooth video whatever the machine's speed), written as
/// raw BGRA frames for `scripts/bgra2mp4.swift`.
fn record(cli: &Cli, settings: &Settings, path: &std::path::Path) -> Result<()> {
    use std::io::Write;
    let scale = cli.scale.clamp(0.25, 8.0);
    let world = desk(cli, scale);
    let mut preset = settings.preset();
    if let Some(tune) = &cli.tune {
        preset.tune(tune)?;
    }
    let fps = cli.fps.filter(|&f| f > 0).unwrap_or(30);
    let frames = (cli.seconds * f64::from(fps)).round().max(1.0) as u64;
    let bounds = world.bounds();
    let px = |v: f64| (v * scale).round() as i64;
    let (width, height) = (px(bounds.w).max(1) as u32, px(bounds.h).max(1) as u32);
    let gpu = Gpu::headless()?;
    // One renderer and target per screen; the frames are put together
    // where the screens sit, as `--dump --screens` does.
    let mut screens = Vec::new();
    for rect in &world.screens {
        let (w, h) = (px(rect.w).max(1) as u32, px(rect.h).max(1) as u32);
        screens.push((
            Renderer::new(&gpu, DUMP_FORMAT, w, h)?,
            matrix_dreams_gpu::Offscreen::new(&gpu, w, h),
            (w, h),
            (
                px(rect.x - bounds.x) as usize,
                px(rect.y - bounds.y) as usize,
            ),
        ));
    }
    let mut out: Box<dyn Write> = if path.as_os_str() == "-" {
        Box::new(std::io::BufWriter::new(std::io::stdout().lock()))
    } else {
        Box::new(std::io::BufWriter::new(
            std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?,
        ))
    };
    tracing::info!(width, height, screens = world.screens.len(), "recording");
    let started = Instant::now();
    let mut rgba = Vec::new();
    let mut picture = vec![0u8; width as usize * height as usize * 4];
    for i in 0..frames {
        let time = i as f32 / fps as f32;
        for (k, (renderer, target, (w, h), (x0, y0))) in screens.iter_mut().enumerate() {
            let rect = world.screens[k];
            let frame = Frame {
                time,
                seed: cli.seed(),
                origin: [rect.x, rect.y],
                scale,
                grid: world.grid(&preset),
                // Videos open the way the saver does, up from black.
                fade: matrix_dreams_core::fade_in(std::time::Duration::from_secs_f32(time)),
                fall: matrix_dreams_core::fall_in(std::time::Duration::from_secs_f32(time)),
                screen: k as u32,
                primary: k == world.reference,
                screens: world.screens.len() as u32,
                eye: world.eye().0,
                z0: world.eye().1,
                main: world.main_centre(),
                title: None,
                ripple: None,
                desk: [bounds.x, bounds.y, bounds.w, bounds.h],
            };
            let layers = layers_at(settings, cli.tune.as_deref(), &world, frame);
            target.render_layers_into(&gpu, renderer, &layers, &mut rgba)?;
            for (y, row) in rgba
                .chunks_exact(*w as usize * 4)
                .enumerate()
                .take(*h as usize)
            {
                let at = ((*y0 + y) * width as usize + *x0) * 4;
                let end = (at + row.len()).min(picture.len());
                picture[at..end].copy_from_slice(&row[..end - at]);
            }
        }
        for px in picture.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        out.write_all(&picture).context("writing frames")?;
        for px in picture.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
    }
    out.flush().context("writing frames")?;
    tracing::info!(
        frames,
        fps,
        width,
        height,
        look = ?settings.look,
        s = format_args!("{:.1}", started.elapsed().as_secs_f64()),
        "recorded"
    );
    Ok(())
}

/// The desktop of `--screens` (in points), or one screen of `--size`.
fn desk(cli: &Cli, scale: f64) -> World {
    match &cli.screens {
        Some(screens) => World {
            screens: screens
                .iter()
                .map(|&(x, y, w, h)| Rect::new(x, y, w, h))
                .collect(),
            reference: 0,
        },
        None => World::single(f64::from(cli.size.0) / scale, f64::from(cli.size.1) / scale),
    }
}

/// `MATRIX_DREAMS_FESTIVE=1`: the Christmas hat in a render or recording
/// whatever the date.
fn festive_if_asked() {
    if std::env::var("MATRIX_DREAMS_FESTIVE").is_ok_and(|v| v == "1") {
        matrix_dreams_gpu::set_festive(true);
    }
}

fn main() -> Result<()> {
    init_logging();
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let (mode, cli) = match cli::windows_saver_args(&raw) {
        Some(mode) => {
            // The screensaver host passes only /s, /p or /c; the user's
            // options come from the registry.
            let saved = present::saved_args();
            let args = std::iter::once("matrix-dreams-scr".to_string()).chain(saved);
            (mode, Cli::parse_from(args))
        }
        None => {
            let cli = Cli::parse();
            (cli.mode(), cli)
        }
    };
    let settings = cli.settings(Settings::load());
    if let Some(tune) = &cli.tune {
        // Fail early on a typo rather than in the event loop.
        settings.film.preset().tune(tune)?;
    }
    if cli.save {
        settings.save().context("saving settings")?;
        return Ok(());
    }
    tracing::info!(
        film = settings.film.number(),
        look = ?settings.look,
        smoothness = ?settings.smoothness,
        speed = ?settings.speed,
        fixed_fps = ?cli.fps,
        "settings"
    );
    match mode {
        Mode::Configure { parent } => {
            #[cfg(windows)]
            {
                let saved = configure::run(parent)?;
                tracing::info!(saved, "settings dialog closed");
            }
            #[cfg(not(windows))]
            {
                // The macOS bundle has its sheet; here the file is shown.
                let _ = parent;
                let path = Settings::path().context("no settings directory on this system")?;
                tracing::info!(path = %path.display(), "settings file");
                for line in settings.to_toml().context("encoding settings")?.lines() {
                    tracing::info!("{line}");
                }
            }
            Ok(())
        }
        // Renders and recordings stay timeless unless asked for the
        // season.
        Mode::Dump { path } => {
            festive_if_asked();
            dump(&cli, &settings, &path)
        }
        Mode::Record { path } => {
            festive_if_asked();
            record(&cli, &settings, &path)
        }
        Mode::Bench(frames) => bench(&cli, &settings, frames),
        mode => {
            // Renders and recordings keep the film's "Neo" and call time.
            viewer::set();
            app::run(app::Options {
                mode,
                film: settings.film,
                look: settings.look,
                settings: settings.clone(),
                tune: cli.tune.clone(),
                seed: cli.seed(),
                exit_after: cli.exit_after(),
                snapshot_after: cli.snapshot_after(),
                size: cli.size,
                smoothness: settings.smoothness,
                fixed_fps: cli.fps,
                monitors: settings.monitors.clone(),
            })
        }
    }
}
