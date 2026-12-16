//! The renderer of one screen: the rain pass into a half-float target,
//! the bloom pyramid, and the palette pass into any colour target (a
//! window's surface or an offscreen texture for `--dump`).
//!
//! Each screen has its own [`Renderer`]; what it shows is decided by the
//! [`Frame`]: where the screen sits in the world and the shared clock.

use anyhow::{Context, Result, anyhow};
use matrix_dreams_core::color::Palette;
use matrix_dreams_core::effects;
use matrix_dreams_core::figure;
use matrix_dreams_core::film::{Change, GlyphSet, Preset};
use matrix_dreams_core::flight;
use matrix_dreams_core::lift;
use matrix_dreams_core::title;
use matrix_dreams_core::trace::{FILM_CALL, Intro, Style, Trace};
use matrix_dreams_core::world::Grid;
use wgpu::util::DeviceExt;

use std::sync::Arc;

use crate::gpu::Gpu;

/// Colour format of offscreen targets (and dumps): plain RGBA8, so the
/// shader's values go to the bytes unchanged.
pub const DUMP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Format of the rain and bloom targets.
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The title image's padding around the letters, in its pixels
/// (`tools/make_title_atlas.py`).
const TITLE_PAD: f32 = 32.0;
/// The row where the title's letters end in that image (the script prints
/// it): the bands cut the title above it; the subtitle below stays whole.
const TITLE_ROWS: f32 = 217.5;
/// Bloom pyramid levels.
const LEVELS: usize = 5;
/// Whether the corridor's figure is drawn from the rotoscoped atlas
/// (`assets/figure/woman_sdf.png`) rather than the procedural silhouette.
const FIGURE_FROM_ATLAS: bool = true;
/// Bloom strength on Neo's screen in the trace's intro (measured on the
/// film: a halo of a few pixels, fading to 3 % of the letters).
const NEO_BLOOM: f32 = 0.3;
/// How much each wall column's moment in the flight's spreading dissolve
/// leans toward its distance from the origin (0: the plain random
/// dissolve, 1: a straight front): enough to spread, too little for an
/// edge.
const TEAR_LEAN: f32 = 0.75;

/// Whether flight cycle `cycle` leaves its wall with the spreading
/// dissolve when the "3D effects" are on: three cycles in four (from the
/// middle, the left edge, the right edge); the fourth dissolves the old
/// way, everywhere at once, so the old way stays in the mix.
fn spreads(seed: u32, cycle: u32) -> bool {
    !matrix_dreams_core::rain::hash(seed, 41, cycle, 0, 0).is_multiple_of(4)
}
/// Entries in the palette lookup texture.
const LUT_SIZE: usize = 256;

/// What one screen shows at one moment.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// Seconds on the world clock (the same on every screen).
    pub time: f32,
    /// The world's seed (the same on every screen).
    pub seed: u32,
    /// The screen's top-left corner in world points.
    pub origin: [f64; 2],
    /// Physical pixels per point on this screen.
    pub scale: f64,
    /// The world's cell size.
    pub grid: Grid,
    /// Overall brightness, 0 to 1 (for fades).
    pub fade: f32,
    /// How far the rain has fallen in from black, 0 to 1
    /// (`matrix_dreams_core::fall_in`): in looks that fall in
    /// (`Preset::fall_in`) it stands for `fade`.
    pub fall: f32,
    /// Which screen this is (its index in the world): screens run their
    /// own traces.
    pub screen: u32,
    /// Whether it is the primary screen.
    pub primary: bool,
    /// How many screens show the rain (traces share out the desktop's
    /// failure chance).
    pub screens: u32,
    /// The flight's eye, in world points: the centre of the desktop, so
    /// that every screen is a window into one 3D space.
    pub eye: [f64; 2],
    /// The distance from the eye to the screens, in points (the flight's
    /// unit; the reference screen's width).
    pub z0: f64,
    /// The whole desktop, x, y, width, height in world points (effects are
    /// placed on it, not on one screen).
    pub desk: [f64; 4],
    /// Seconds into the showcase's title, while it shows (see
    /// `matrix_dreams_core::title`).
    pub title: Option<f32>,
    /// The showcase's ripple rising through the picture, 0 to 1
    /// (`showcase::Layer::ripple`).
    pub ripple: Option<f32>,
    /// The main screen's centre, in world points (`World::main_centre`):
    /// where the title stands and flies from.
    pub main: [f64; 2],
}

/// The rain pass's uniforms (see `shaders/rain.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RainUniform {
    origin: [f32; 2],
    cell: [f32; 2],
    inv_scale: f32,
    time: f32,
    seed: u32,
    glyph_count: u32,
    atlas_grid: [f32; 2],
    atlas_cell_px: f32,
    px_range: f32,
    fall_speed: f32,
    drop_length: f32,
    base_brightness: f32,
    base_contrast: f32,
    flat: f32,
    head_share: f32,
    gap_share: f32,
    edge_crop: f32,
    change_kind: u32,
    rate: f32,
    busy_share: f32,
    busy_ticks: u32,
    calm_ticks: u32,
    blend: f32,
    fade: f32,
    stroke: f32,
    glyph_common: u32,
    glyph_rare: f32,
    depth_scale: f32,
    depth_dim: f32,
    flight0: [f32; 4],
    flight1: [f32; 4],
    flight2: [u32; 4],
    fx0: [f32; 4],
    fx1: [f32; 4],
    fx2: [f32; 4],
    fig0: [f32; 4],
    fig1: [f32; 4],
    /// The festive hat (`set_festive`): on (1/0), the top of the figure's
    /// head in her frame (x, y in her heights), -.
    festive: [f32; 4],
    /// The flight's spreading dissolve (the wall dissolving from one place
    /// outward): origin x, the distance it runs (world points), how (0
    /// both ways from the origin, 1 rightward, 2 leftward), how much each
    /// column's moment leans toward its distance (0: the plain dissolve).
    tear: [f32; 4],
    /// The column wave (`matrix_dreams_core::lift`): its crest's x and its
    /// half width (world points), the crest's rise (0: none), -.
    lift: [f32; 4],
    /// The spreading dissolve, more: how much it speeds up as it runs
    /// (`flight::tear_reach`), its clock (`FlightState::page`), -, -.
    tear1: [f32; 4],
    /// The title (`matrix_dreams_core::title`): shown (1/0), the image's
    /// height over its width, its padding as a share of its height, the
    /// title's width in z0.
    title0: [f32; 4],
    title1: [f32; 4],
    /// The title's bands, top first: depth (z0), offset x, y (z0), alpha.
    title_bands: [[f32; 4]; title::BANDS],
    /// The slowest column's share of `fall_speed`, 1999's stammer (1/0),
    /// -, -.
    speed: [f32; 4],
    /// The flight's layers this frame (`flight::layers`), nearest first:
    /// depth, brightness, shift in cells (x, y); and seed, column key,
    /// wall (1/0), -. `flight2.z` says how many.
    layer_f: [[f32; 4]; LAYERS],
    layer_u: [[u32; 4]; LAYERS],
}

/// Room for the flight's layers in the uniforms.
const LAYERS: usize = flight::VISIBLE_LAYERS as usize;

/// The trace pass's uniforms (see `shaders/trace.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TraceUniform {
    cell: [f32; 2],
    size: [f32; 2],
    seed: u32,
    index: u32,
    locked: u32,
    digits_lo: u32,
    digits_hi: u32,
    time: f32,
    badge: f32,
    fade: f32,
    atlas_grid: [f32; 2],
    atlas_cell_px: f32,
    px_range: f32,
    glyph_scale: [f32; 2],
    bright_share: f32,
    double_share: f32,
    dim: f32,
    bright: f32,
    stroke: f32,
    flicker: f32,
    /// The wipe drawing the field, in columns (`TraceState::reveal`).
    reveal: f32,
    /// The intro (`Intro`): characters of `intro_line` typed.
    intro_shown: u32,
    /// The intro's look: 0 none (the trace runs), 1 Neo's screen, 2 the
    /// terminal.
    intro: u32,
    /// 1: the terminal's block cursor lit.
    cursor: u32,
    /// The intro's line, ASCII, four characters to a word, low byte first.
    intro_line: [[u32; 4]; 4],
}

/// The trace look's intro, set by the program at each start
/// (`set_viewer`); with "Neo" and the film's call time when unset (renders,
/// recordings).
static INTRO: std::sync::RwLock<Option<Intro>> = std::sync::RwLock::new(None);

/// Whether it is the festive season (`matrix_dreams_core::festive`): set by
/// the program at each start from the local date; off in renders and
/// recordings unless asked for.
static FESTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Put the Christmas hat on the showcase's title and the corridor's woman
/// (or take it off).
pub fn set_festive(on: bool) {
    FESTIVE.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn festive() -> bool {
    FESTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Set whom the trace look's intro greets (see
/// `matrix_dreams_core::trace::greeting_name`) and when its call came in
/// (month, day, year, hour, minute, second: the saver's start).
pub fn set_viewer(name: &str, call: [u32; 6]) {
    let intro = Intro::new(name, call);
    *INTRO
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(intro);
}

fn with_intro<R>(f: impl FnOnce(&Intro) -> R) -> R {
    static FILM: std::sync::OnceLock<Intro> = std::sync::OnceLock::new();
    let live = INTRO
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(live
        .as_ref()
        .unwrap_or_else(|| FILM.get_or_init(|| Intro::new("Neo", FILM_CALL))))
}

/// A bloom pass's uniforms (see `shaders/bloom.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PassUniform {
    src_texel: [f32; 2],
    threshold: f32,
    _pad: f32,
    dst_texel: [f32; 2],
}

/// The palette pass's uniforms (see `shaders/composite.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PostUniform {
    head: [f32; 3],
    head_intensity: f32,
    strength: f32,
    dither: f32,
    time: f32,
    head_glow: f32,
    trail_glow: f32,
    /// Unused: keeps `red` and `levels` where the shader's `Post` has them
    /// and the vectors after them 16-byte aligned.
    _pad: f32,
    red: f32,
    /// Bloom levels computed this frame; the composite leaves out the rest.
    levels: f32,
    /// A look raining in over another (`render_layers`): progress 0..1 (or
    /// -1: none), column width and cell height in pixels, a seed.
    wipe: [f32; 4],
    /// The screen on the desk: x, y from the desk's top, the desk's height,
    /// in pixels; -.
    wipe2: [f32; 4],
    /// The title's ripple (`title::wave_at`): its band's centre y (pixels
    /// from the desk's top, as `wipe2.y`), the sideways shift, the wave's
    /// length and the band's half height (pixels); a shift of 0: none.
    wave: [f32; 4],
}

/// A glyph atlas on the GPU.
#[derive(Debug)]
struct Atlas {
    set: GlyphSet,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl Atlas {
    fn new(gpu: &Gpu, set: GlyphSet) -> Result<Atlas> {
        let png: &[u8] = match set {
            GlyphSet::Trilogy => include_bytes!("../../../assets/rezmason/matrixcode_msdf.png"),
            GlyphSet::Resurrections => {
                include_bytes!("../../../assets/rezmason/resurrections_msdf.png")
            }
            GlyphSet::Ascii => include_bytes!("../../../assets/courier-prime/ascii_sdf.png"),
        };
        Atlas::load(gpu, set, png, &format!("{set:?}"))
    }

    /// A distance-field texture from `png` bytes (`set` is a label only
    /// for atlases that are not glyph sets).
    fn load(gpu: &Gpu, set: GlyphSet, png: &[u8], label: &str) -> Result<Atlas> {
        let image = image::load_from_memory(png)
            .with_context(|| format!("decoding the {label} atlas"))?
            .to_rgba8();
        let (width, height) = image.dimensions();
        let texture = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            image.as_raw(),
        );
        Ok(Atlas {
            set,
            view: texture.create_view(&Default::default()),
            width,
            height,
        })
    }
}

/// A render target with its view.
#[derive(Debug)]
struct Target {
    view: wgpu::TextureView,
    size: (u32, u32),
}

impl Target {
    fn new(gpu: &Gpu, label: &str, size: (u32, u32)) -> Target {
        let size = (size.0.max(1), size.1.max(1));
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        Target {
            view: texture.create_view(&Default::default()),
            size,
        }
    }

    fn texel(&self) -> [f32; 2] {
        [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32]
    }
}

/// One bloom level: high-passed, and blurred across (the composite blurs
/// it down as it reads it).
#[derive(Debug)]
struct Level {
    high: Target,
    across: Target,
}

/// One full-screen pass of the bloom: where it draws and with what.
#[derive(Debug)]
struct BloomPass {
    /// Held for clarity; the bind group keeps it alive too.
    _uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

/// Everything sized by the screen and the bloom size.
#[derive(Debug)]
struct Targets {
    rain: Target,
    levels: Vec<Level>,
    /// Per level: downsample and blur across (two targets).
    passes: Vec<BloomPass>,
    composite: wgpu::BindGroup,
    bloom_size: f32,
}

/// Draws the rain of one screen.
#[derive(Debug)]
pub struct Renderer {
    /// Width of the target in pixels.
    pub width: u32,
    /// Height of the target in pixels.
    pub height: u32,
    /// Pipelines, layouts, sampler and atlases, the same for every
    /// renderer of this GPU and format (`Shared::get`).
    shared: Arc<Shared>,
    trace_uniform: wgpu::Buffer,
    trace_bind: wgpu::BindGroup,
    /// The target's format.
    format: wgpu::TextureFormat,
    /// A second renderer for a layer over the first (`render_layers`),
    /// made when first needed: its own targets, palette and bloom size
    /// (cheap: everything costly is shared).
    overlay: Option<Box<Renderer>>,
    rain_uniform: wgpu::Buffer,
    rain_binds: Vec<wgpu::BindGroup>,
    post_uniform: wgpu::Buffer,
    lut: wgpu::Texture,
    lut_view: wgpu::TextureView,
    /// The palette in `lut` (a look's own: golden, trace, not only the
    /// film's; the showcase changes looks within a film).
    lut_palette: Option<Palette>,
    threshold: f32,
    targets: Targets,
    /// GPU time per pass, when asked for (`Gpu::timing`).
    timing: Option<Timing>,
}

/// Most passes a frame can have (the rain or trace, two per bloom level,
/// the composite), for the timing's query set.
const MAX_PASSES: u32 = 32;

/// Timestamps around every pass, read back each frame (a stall, for
/// measuring only) and logged as averages.
#[derive(Debug)]
struct Timing {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// Summed milliseconds per pass, and frames summed.
    sums: Vec<f64>,
    frames: u32,
}

impl Timing {
    fn new(gpu: &Gpu) -> Timing {
        let bytes = u64::from(MAX_PASSES) * 2 * 8;
        Timing {
            set: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass times"),
                ty: wgpu::QueryType::Timestamp,
                count: MAX_PASSES * 2,
            }),
            resolve: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pass times resolved"),
                size: bytes,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            read: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pass times read"),
                size: bytes,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            sums: Vec::new(),
            frames: 0,
        }
    }

    /// Read this frame's `passes` times (waits for the GPU), and log the
    /// averages every 120 frames: the rain, each bloom level, the
    /// composite, in milliseconds.
    fn read(&mut self, gpu: &Gpu, passes: u32) {
        let slice = self.read.slice(..u64::from(passes) * 16);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        if gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .is_err()
        {
            return;
        }
        let period = f64::from(gpu.queue.get_timestamp_period()) / 1.0e6;
        {
            let Ok(data) = slice.get_mapped_range() else {
                return;
            };
            let stamps: Vec<u64> = data
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| u64::from_le_bytes(*b))
                .collect();
            self.sums.resize(passes as usize, 0.0);
            for (sum, [start, end]) in self.sums.iter_mut().zip(stamps.as_chunks::<2>().0) {
                *sum += end.saturating_sub(*start) as f64 * period;
            }
        }
        self.read.unmap();
        self.frames += 1;
        if self.frames == 120 {
            let n = f64::from(self.frames);
            let avg: Vec<f64> = self.sums.iter().map(|s| s / n).collect();
            let bloom: Vec<String> = avg[1..avg.len() - 1]
                .chunks(2)
                .map(|p| format!("{:.3}", p.iter().sum::<f64>()))
                .collect();
            tracing::info!(
                total_ms = format_args!("{:.3}", avg.iter().sum::<f64>()),
                rain_ms = format_args!("{:.3}", avg[0]),
                bloom_ms = format_args!("{:.3}", avg[1..avg.len() - 1].iter().sum::<f64>()),
                bloom_levels_ms = %bloom.join(" "),
                composite_ms = format_args!("{:.3}", avg[avg.len() - 1]),
                "GPU time per frame"
            );
            self.sums.iter_mut().for_each(|s| *s = 0.0);
            self.frames = 0;
        }
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn pipeline(
    gpu: &Gpu,
    label: &str,
    module: &wgpu::ShaderModule,
    fragment: &str,
    layout: &wgpu::BindGroupLayout,
    formats: &[wgpu::TextureFormat],
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let targets: Vec<_> = formats
        .iter()
        .map(|&format| {
            Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })
        })
        .collect();
    let layout = gpu
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
}

fn draw(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    bind: &wgpu::BindGroup,
    targets: &[&wgpu::TextureView],
    stamp: Option<(&wgpu::QuerySet, u32)>,
) {
    // At most two targets (the bloom's downsample writes two): an array,
    // no allocation per pass.
    debug_assert!(targets.len() <= 2);
    let attachments: [Option<wgpu::RenderPassColorAttachment>; 2] = std::array::from_fn(|k| {
        targets.get(k).map(|&view| wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })
    });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &attachments[..targets.len().min(2)],
        depth_stencil_attachment: None,
        timestamp_writes: stamp.map(|(query_set, pass)| wgpu::RenderPassTimestampWrites {
            query_set,
            beginning_of_pass_write_index: Some(pass * 2),
            end_of_pass_write_index: Some(pass * 2 + 1),
        }),
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, &[]);
    pass.draw(0..3, 0..1);
}

/// What every renderer of one GPU and target format has in common: the
/// shader modules' pipelines, the bind group layouts, the sampler and the
/// atlases. Built once (shader compilation and atlas uploads are most of
/// a renderer's start-up), so more screens and the showcase's overlay
/// cost only their own targets and uniforms.
#[derive(Debug)]
pub(crate) struct Shared {
    rain_layout: wgpu::BindGroupLayout,
    pass_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    rain_pipeline: wgpu::RenderPipeline,
    trace_pipeline: wgpu::RenderPipeline,
    down_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    /// The composite mixed over the target (see `render_layers`).
    composite_over: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    atlases: Vec<Atlas>,
    figure_atlas: Atlas,
    /// The showcase's title, "Matrix Dreams", as one distance field.
    title_atlas: Atlas,
}

impl Shared {
    /// The shared set for `format` on `gpu`, built on first use.
    fn get(gpu: &Gpu, format: wgpu::TextureFormat) -> Result<Arc<Shared>> {
        let mut cache = gpu
            .shared
            .lock()
            .map_err(|_| anyhow!("renderer cache lock poisoned"))?;
        if let Some((_, shared)) = cache.iter().find(|(f, _)| *f == format) {
            return Ok(Arc::clone(shared));
        }
        let shared = Arc::new(Shared::new(gpu, format)?);
        cache.push((format, Arc::clone(&shared)));
        Ok(shared)
    }

    fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Result<Shared> {
        let device = &gpu.device;
        let shader = |label: &str, source: &str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
        };
        let rain_module = shader("rain", include_str!("shaders/rain.wgsl"));
        let trace_module = shader("trace", include_str!("shaders/trace.wgsl"));
        let bloom_module = shader("bloom", include_str!("shaders/bloom.wgsl"));
        let composite_module = shader("composite", include_str!("shaders/composite.wgsl"));

        let rain_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rain"),
            entries: &[
                uniform_entry(0),
                texture_entry(1),
                sampler_entry(2),
                texture_entry(3),
                texture_entry(4),
            ],
        });
        let pass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom"),
            entries: &[uniform_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("composite"),
            entries: &[
                uniform_entry(0),
                texture_entry(1),
                sampler_entry(2),
                texture_entry(3),
                texture_entry(4),
                texture_entry(5),
                texture_entry(6),
                texture_entry(7),
                texture_entry(8),
            ],
        });
        let rain_pipeline = pipeline(
            gpu,
            "rain",
            &rain_module,
            "fs_main",
            &rain_layout,
            &[HDR],
            None,
        );
        let trace_pipeline = pipeline(
            gpu,
            "trace",
            &trace_module,
            "fs_main",
            &rain_layout,
            &[HDR],
            None,
        );
        let down_pipeline = pipeline(
            gpu,
            "down",
            &bloom_module,
            "fs_down",
            &pass_layout,
            &[HDR, HDR],
            None,
        );
        let composite_pipeline = pipeline(
            gpu,
            "composite",
            &composite_module,
            "fs_composite",
            &composite_layout,
            &[format],
            None,
        );
        // The same over what the target holds, by the composite's own
        // alpha (a look raining in over another: the showcase's changes).
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let composite_over = pipeline(
            gpu,
            "composite over",
            &composite_module,
            "fs_composite",
            &composite_layout,
            &[format],
            Some(wgpu::BlendState {
                color: over,
                alpha: over,
            }),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let atlases = vec![
            Atlas::new(gpu, GlyphSet::Trilogy)?,
            Atlas::new(gpu, GlyphSet::Resurrections)?,
            Atlas::new(gpu, GlyphSet::Ascii)?,
        ];
        let figure_atlas = Atlas::load(
            gpu,
            GlyphSet::Ascii,
            include_bytes!("../../../assets/figure/woman_sdf.png"),
            "figure",
        )?;
        // The showcase's title, "Matrix Dreams", as one distance field
        // (`tools/make_title_atlas.py`).
        let title_atlas = Atlas::load(
            gpu,
            GlyphSet::Ascii,
            include_bytes!("../../../assets/orbitron/title_sdf.png"),
            "title",
        )?;
        Ok(Shared {
            rain_layout,
            pass_layout,
            composite_layout,
            rain_pipeline,
            trace_pipeline,
            down_pipeline,
            composite_pipeline,
            composite_over,
            sampler,
            atlases,
            figure_atlas,
            title_atlas,
        })
    }
}

impl Renderer {
    /// A renderer for a `width × height` target in `format`.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Result<Renderer> {
        let device = &gpu.device;
        let shared = Shared::get(gpu, format)?;
        let Shared {
            rain_layout,
            pass_layout,
            composite_layout,
            sampler,
            atlases,
            figure_atlas,
            title_atlas,
            ..
        } = &*shared;
        let ascii = atlases
            .iter()
            .find(|a| a.set == GlyphSet::Ascii)
            .context("no ASCII atlas")?;
        let trace_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trace uniforms"),
            size: std::mem::size_of::<TraceUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let trace_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("trace"),
            layout: rain_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: trace_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&ascii.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&figure_atlas.view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&title_atlas.view),
                },
            ],
        });
        let rain_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rain uniforms"),
            size: std::mem::size_of::<RainUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let rain_binds = atlases
            .iter()
            .map(|atlas| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rain"),
                    layout: rain_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: rain_uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&atlas.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&figure_atlas.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&title_atlas.view),
                        },
                    ],
                })
            })
            .collect();
        let post_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post uniforms"),
            size: std::mem::size_of::<PostUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let lut = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("palette"),
            size: wgpu::Extent3d {
                width: LUT_SIZE as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let lut_view = lut.create_view(&Default::default());
        let (width, height) = (width.max(1), height.max(1));
        let targets = Self::targets(
            gpu,
            pass_layout,
            composite_layout,
            sampler,
            &post_uniform,
            &lut_view,
            (width, height),
            0.4,
            0.1,
        );
        Ok(Renderer {
            shared: Arc::clone(&shared),
            width,
            height,
            trace_uniform,
            trace_bind,
            format,
            overlay: None,
            rain_uniform,
            rain_binds,
            post_uniform,
            lut,
            lut_view,
            lut_palette: None,
            threshold: 0.1,
            targets,
            timing: gpu.timing.then(|| Timing::new(gpu)),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn targets(
        gpu: &Gpu,
        pass_layout: &wgpu::BindGroupLayout,
        composite_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        post_uniform: &wgpu::Buffer,
        lut_view: &wgpu::TextureView,
        (width, height): (u32, u32),
        bloom_size: f32,
        threshold: f32,
    ) -> Targets {
        let device = &gpu.device;
        let rain = Target::new(gpu, "rain", (width, height));
        let base = (
            ((width as f32 * bloom_size) as u32).max(1),
            ((height as f32 * bloom_size) as u32).max(1),
        );
        let levels: Vec<Level> = (0..LEVELS)
            .map(|i| {
                let size = ((base.0 >> i).max(1), (base.1 >> i).max(1));
                Level {
                    high: Target::new(gpu, "bloom high", size),
                    across: Target::new(gpu, "bloom across", size),
                }
            })
            .collect();
        let bloom_pass = |src: &Target, dst: &Target| {
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("bloom pass"),
                contents: bytemuck::bytes_of(&PassUniform {
                    src_texel: src.texel(),
                    threshold,
                    _pad: 0.0,
                    dst_texel: dst.texel(),
                }),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bloom pass"),
                layout: pass_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&src.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            });
            BloomPass {
                _uniform: uniform,
                bind,
            }
        };
        let passes = levels
            .iter()
            .enumerate()
            .map(|(i, level)| {
                let src = if i == 0 { &rain } else { &levels[i - 1].high };
                bloom_pass(src, &level.high)
            })
            .collect();
        fn view(v: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
            wgpu::BindingResource::TextureView(v)
        }
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: post_uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: view(&rain.view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ];
        entries.extend(
            levels
                .iter()
                .enumerate()
                .map(|(i, level)| wgpu::BindGroupEntry {
                    binding: 3 + i as u32,
                    resource: view(&level.across.view),
                }),
        );
        entries.push(wgpu::BindGroupEntry {
            binding: 8,
            resource: view(lut_view),
        });
        let composite = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("composite"),
            layout: composite_layout,
            entries: &entries,
        });
        Targets {
            rain,
            levels,
            passes,
            composite,
            bloom_size,
        }
    }

    fn rebuild_targets(&mut self, gpu: &Gpu, bloom_size: f32, threshold: f32) {
        self.targets = Self::targets(
            gpu,
            &self.shared.pass_layout,
            &self.shared.composite_layout,
            &self.shared.sampler,
            &self.post_uniform,
            &self.lut_view,
            (self.width, self.height),
            bloom_size,
            threshold,
        );
        self.threshold = threshold;
    }

    /// Match a new target size.
    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) {
        (self.width, self.height) = (width.max(1), height.max(1));
        let (size, threshold) = (self.targets.bloom_size, self.threshold);
        self.rebuild_targets(gpu, size, threshold);
        if let Some(overlay) = &mut self.overlay {
            overlay.resize(gpu, width, height);
        }
    }

    /// Draw layers into `target`: the first as [`Renderer::render`] does,
    /// each further one raining in over it, its alpha the change's progress
    /// (the showcase's changes, see `matrix_dreams_core::showcase`). Two
    /// layers cost about two frames.
    pub fn render_layers(
        &mut self,
        gpu: &Gpu,
        layers: &[(Preset, Frame, f32)],
        target: &wgpu::TextureView,
    ) -> Result<()> {
        let Some(((preset, frame, _), rest)) = layers.split_first() else {
            self.clear(gpu, target);
            return Ok(());
        };
        self.render(gpu, preset, frame, target);
        for (preset, frame, alpha) in rest {
            if *alpha <= 0.0 {
                continue;
            }
            if self.overlay.is_none() {
                let renderer = Renderer::new(gpu, self.format, self.width, self.height)?;
                self.overlay = Some(Box::new(renderer));
            }
            if let Some(overlay) = &mut self.overlay {
                overlay.render_over(gpu, preset, frame, target, alpha.min(1.0));
            }
        }
        Ok(())
    }

    /// Load `preset`'s palette and bloom size if they are not loaded.
    fn prepare(&mut self, gpu: &Gpu, preset: &Preset) {
        if self.lut_palette.as_ref() != Some(&preset.palette) {
            let texels: Vec<u16> = preset
                .palette
                .lut(LUT_SIZE)
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 1.0])
                .map(f16_bits)
                .collect();
            gpu.queue.write_texture(
                self.lut.as_image_copy(),
                bytemuck::cast_slice(&texels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(LUT_SIZE as u32 * 8),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: LUT_SIZE as u32,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            self.lut_palette = Some(preset.palette.clone());
        }
        if self.targets.bloom_size != preset.bloom_size || self.threshold != preset.high_pass {
            self.rebuild_targets(gpu, preset.bloom_size, preset.high_pass);
        }
    }

    /// Draw `preset`'s rain as `frame` sees it into `target` (of this
    /// renderer's size and format).
    pub fn render(
        &mut self,
        gpu: &Gpu,
        preset: &Preset,
        frame: &Frame,
        target: &wgpu::TextureView,
    ) {
        // The rain's seed: the world's, or a later one once it has renewed
        // (`effects::Kind::Renew`; the effects and everything else keep
        // the world's).
        let renewal = renewal(preset, frame);
        let seed = effects::renewed_seed(frame.seed, renewal.done);
        let mut frame = *frame;
        if preset.fall_in {
            // The rain falls in from black, as the showcase's next look
            // rains in over the last.
            frame.fade = 1.0;
            if frame.fall < 1.0 {
                self.clear(gpu, target);
                self.render_onto(gpu, preset, &frame, target, Some(frame.fall), seed);
                return;
            }
        }
        self.render_onto(gpu, preset, &frame, target, None, seed);
        if let Some(progress) = renewal.progress {
            // A fresh rain falls in over this one, as the showcase's next
            // look does; once it is whole it is the rain (`done` + 1).
            if self.overlay.is_none() {
                match Renderer::new(gpu, self.format, self.width, self.height) {
                    Ok(r) => self.overlay = Some(Box::new(r)),
                    Err(e) => {
                        tracing::warn!(error = %e, "no second renderer: the rain renews at once")
                    }
                }
            }
            if let Some(overlay) = &mut self.overlay {
                let next = effects::renewed_seed(frame.seed, renewal.done + 1);
                overlay.render_onto(gpu, preset, &frame, target, Some(progress), next);
            }
        }
    }

    /// As [`Renderer::render`], raining in over what `target` holds, the
    /// change `alpha` (0..1) of the way through.
    fn render_over(
        &mut self,
        gpu: &Gpu,
        preset: &Preset,
        frame: &Frame,
        target: &wgpu::TextureView,
        alpha: f32,
    ) {
        self.render_onto(gpu, preset, frame, target, Some(alpha), frame.seed);
    }

    fn render_onto(
        &mut self,
        gpu: &Gpu,
        preset: &Preset,
        frame: &Frame,
        target: &wgpu::TextureView,
        over: Option<f32>,
        rain_seed: u32,
    ) {
        self.prepare(gpu, preset);
        let atlas_index = self
            .shared
            .atlases
            .iter()
            .position(|a| a.set == preset.glyphs)
            .unwrap_or(0);
        let atlas = &self.shared.atlases[atlas_index];
        let (gw, gh) = preset.glyphs.grid();
        let (change_kind, rate, busy_share, busy_ticks, calm_ticks, blend) = match preset.change {
            Change::Cycle { rate } => (0, rate, 0.0, 1, 1, 0.0),
            Change::Random { rate } => (1, rate, 0.0, 1, 1, 0.0),
            Change::Synchronized {
                tick_hz,
                busy_share,
                busy_ticks,
                calm_ticks,
                blend,
            } => (2, tick_hz, busy_share, busy_ticks, calm_ticks, blend),
        };
        let flight = preset.flight_at(frame.time);
        let title = frame.title.and_then(title::at);
        let mut title_bands = [[0.0f32; 4]; title::BANDS];
        if let Some(bands) = &title {
            for (out, b) in title_bands.iter_mut().zip(bands) {
                *out = [b.depth, b.offset[0], b.offset[1], b.alpha];
            }
        }
        // Neo's screen in the trace's intro: his monitor's letters barely
        // glow, unlike the trace's digits; it is all that is on the screen.
        let neo_screen =
            preset.intro && with_intro(|i| i.at(frame.time)).is_some_and(|s| s.style == Style::Neo);
        // Bloom levels: the preset's, but all of them while flying (the
        // widest show a little on near heads); flat, the flight is the rain.
        let levels = if neo_screen {
            3
        } else if preset.flight && flight.reveal > 0.0 {
            LEVELS
        } else {
            // At least three: the composite always reads levels 0 to 2.
            (preset.bloom_levels as usize).clamp(3, LEVELS)
        };
        let mut layer_f = [[0.0f32; 4]; LAYERS];
        let mut layer_u = [[0u32; 4]; LAYERS];
        // Leaving its wall with the spreading dissolve ("3D effects").
        let torn = preset.tear
            && flight.walls
            && flight.page > 0.0
            && spreads(frame.seed, flight.wall / flight::LAYERS_PER_CYCLE);
        let layers = if preset.flight {
            flight::layers(frame.seed, flight, torn)
        } else {
            Vec::new()
        };
        for ((f, u), l) in layer_f.iter_mut().zip(&mut layer_u).zip(&layers) {
            *f = [l.depth, l.bright, l.shift[0], l.shift[1]];
            *u = [l.seed, l.column_key, u32::from(l.wall), 0];
        }
        let figure = if preset.corridor && preset.figure {
            figure::at(frame.seed, frame.time)
        } else {
            None
        };
        // Every effect on one schedule: the films' (Effects) and our own
        // column wave (3D effects), never two at once.
        let pool = effects::Pool::of(preset);
        let effect = if pool.any() {
            let only = effects::KINDS
                .iter()
                .find(|k| **k as u32 == preset.effect_only)
                .copied();
            effects::at(frame.seed, frame.time, only, preset.effect_every, pool)
        } else {
            None
        };
        // The column wave, in the plain rain only (not while flying).
        // (It crosses in `effects_3d_time`: briskly as in the films, the
        // schedule keeps room for the calm pace.)
        let lift = effect.filter(|e| {
            e.kind == effects::Kind::Wave && !preset.flight && e.age < preset.effects_3d_time
        });
        let rain = RainUniform {
            origin: [frame.origin[0] as f32, frame.origin[1] as f32],
            cell: [frame.grid.cell_w as f32, frame.grid.cell_h as f32],
            inv_scale: (1.0 / frame.scale.max(0.01)) as f32,
            time: frame.time,
            seed: rain_seed,
            glyph_count: preset.glyphs.count(),
            atlas_grid: [gw as f32, gh as f32],
            atlas_cell_px: atlas.width as f32 / gw as f32,
            px_range: preset.glyphs.px_range(),
            fall_speed: preset.fall_speed,
            drop_length: preset.drop_length,
            base_brightness: preset.base_brightness,
            base_contrast: preset.base_contrast,
            flat: preset.flat.unwrap_or(0.0),
            head_share: preset.head_share,
            gap_share: preset.gap_share,
            edge_crop: preset.edge_crop,
            change_kind,
            rate,
            busy_share,
            busy_ticks,
            calm_ticks,
            blend,
            fade: frame.fade.clamp(0.0, 1.0),
            stroke: preset.stroke,
            glyph_common: preset.glyph_common,
            glyph_rare: preset.glyph_rare,
            depth_scale: preset.depth.map_or(0.0, |d| d.scale),
            depth_dim: preset.depth.map_or(0.0, |d| d.dim),
            flight0: [
                frame.eye[0] as f32,
                frame.eye[1] as f32,
                frame.z0 as f32,
                flight.travel,
            ],
            flight1: [
                flight.reveal,
                flight::LAYER_GAP,
                flight::OCCUPANCY,
                if preset.corridor {
                    2.0
                } else if preset.flight {
                    1.0
                } else {
                    0.0
                },
            ],
            flight2: [
                flight.wall,
                flight::LAYERS_PER_CYCLE,
                layers.len() as u32,
                u32::from(preset.golden),
            ],
            fx0: effect.map_or([0.0; 4], |e| {
                [
                    e.kind as u32 as f32,
                    e.age,
                    (frame.desk[0] + f64::from(e.at[0]) * frame.desk[2]) as f32,
                    (frame.desk[1] + f64::from(e.at[1]) * frame.desk[3]) as f32,
                ]
            }),
            fx1: [
                effect.map_or(1.0, |e| e.dir),
                frame.desk[0] as f32,
                frame.desk[2] as f32,
                frame.desk[1] as f32,
            ],
            fx2: [frame.desk[3] as f32, 0.0, 0.0, 0.0],
            tear: if torn {
                // Each cycle tears its own way: from the middle of the
                // main screen outward, or from the left or right edge of
                // the desk across every screen (see `spreads`).
                let cycle = flight.wall / flight::LAYERS_PER_CYCLE;
                let (left, right) = (frame.desk[0], frame.desk[0] + frame.desk[2]);
                let main = frame.main[0].clamp(left, right);
                match matrix_dreams_core::rain::hash(frame.seed, 41, cycle, 0, 0) % 4 {
                    2 => [left as f32, (right - left) as f32, 1.0, TEAR_LEAN],
                    3 => [right as f32, (right - left) as f32, 2.0, TEAR_LEAN],
                    // 1 (0 does not spread).
                    _ => [
                        main as f32,
                        (main - left).max(right - main) as f32,
                        0.0,
                        TEAR_LEAN,
                    ],
                }
            } else {
                [0.0; 4]
            },
            tear1: [preset.tear_accel.clamp(0.0, 0.95), flight.page, 0.0, 0.0],
            lift: match lift {
                Some(l) => {
                    let half = lift::HALF_WIDTH * frame.z0 as f32;
                    let (left, width) = (frame.desk[0] as f32, frame.desk[2] as f32);
                    let progress = l.age / preset.effects_3d_time;
                    let s = if l.dir > 0.0 {
                        progress
                    } else {
                        1.0 - progress
                    };
                    [
                        left - half + s * (width + 2.0 * half),
                        half,
                        lift::LIFT,
                        0.0,
                    ]
                }
                None => [0.0; 4],
            },
            festive: {
                let head = figure.map_or([0.0, 1.0], |f| {
                    figure::HEADS[(f.frame as usize).min(figure::HEADS.len() - 1)]
                });
                [if festive() { 1.0 } else { 0.0 }, head[0], head[1], 0.0]
            },
            fig0: figure.map_or([0.0; 4], |f| [f.depth, f.x, f.walk, f.turn]),
            fig1: [
                figure.map_or(0.0, |f| f.alpha),
                figure::HEIGHT,
                figure.map_or(0.0, |f| f.pose),
                // The rotoscoped frame + 1, or 0 for the drawn silhouette
                // (the fallback without the atlas).
                if FIGURE_FROM_ATLAS {
                    figure.map_or(0.0, |f| f.frame as f32 + 1.0)
                } else {
                    0.0
                },
            ],
            title0: [
                f32::from(u8::from(title.is_some())),
                self.shared.title_atlas.height as f32 / self.shared.title_atlas.width.max(1) as f32,
                TITLE_PAD / self.shared.title_atlas.height.max(1) as f32,
                title::WIDTH,
            ],
            title1: [
                frame.main[0] as f32,
                frame.main[1] as f32,
                TITLE_ROWS / self.shared.title_atlas.height.max(1) as f32,
                0.0,
            ],
            title_bands,
            speed: [
                preset.speed_min,
                if preset.stammer { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
            layer_f,
            layer_u,
        };
        gpu.queue
            .write_buffer(&self.rain_uniform, 0, bytemuck::bytes_of(&rain));
        let post = PostUniform {
            head: preset.head_color,
            head_intensity: preset.head_intensity,
            strength: if neo_screen {
                NEO_BLOOM
            } else {
                preset.bloom_strength
            },
            dither: preset.dither,
            time: frame.time,
            head_glow: if neo_screen { 1.0 } else { preset.head_glow },
            trail_glow: preset.trail_glow,
            _pad: 0.0,
            // The corridor's B channel is the figure's red dress.
            // The corridor's B is the figure's red dress; the title's,
            // while the festive hat shows on it (1's rain under the title
            // has no depth layer to need B).
            red: if preset.corridor || (festive() && title.is_some()) {
                1.0
            } else {
                0.0
            },
            wipe: match over {
                Some(progress) => [
                    progress,
                    (frame.grid.cell_w * frame.scale) as f32,
                    (frame.grid.cell_h * frame.scale) as f32,
                    (rain_seed % 65_521) as f32,
                ],
                None => [-1.0, 1.0, 1.0, 0.0],
            },
            wipe2: [
                (frame.origin[0] * frame.scale) as f32,
                ((frame.origin[1] - frame.desk[1]) * frame.scale) as f32,
                (frame.desk[3] * frame.scale) as f32,
                0.0,
            ],
            wave: frame.ripple.map_or([0.0; 4], |s| {
                // From just below the desk's bottom to just above its top.
                let px = frame.scale as f32;
                let z0 = frame.z0 as f32 * px;
                let band = title::WAVE_BAND * z0;
                let height = frame.desk[3] as f32 * px;
                [
                    height + 2.0 * band - s * (height + 4.0 * band),
                    title::WAVE_SHIFT * z0,
                    title::WAVE_LENGTH * z0,
                    band,
                ]
            }),
            levels: levels as f32,
        };
        gpu.queue
            .write_buffer(&self.post_uniform, 0, bytemuck::bytes_of(&post));

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        if let Some(failure_chance) = preset.trace {
            self.write_trace(gpu, preset, frame, failure_chance, atlas.width);
        }
        let set = self.timing.as_ref().map(|t| &t.set);
        let mut passes = 0;
        let mut stamp = || {
            passes += 1;
            set.map(|s| (s, passes - 1))
        };
        if preset.trace.is_some() {
            draw(
                &mut encoder,
                &self.shared.trace_pipeline,
                &self.trace_bind,
                &[&self.targets.rain.view],
                stamp(),
            );
        } else {
            draw(
                &mut encoder,
                &self.shared.rain_pipeline,
                &self.rain_binds[atlas_index],
                &[&self.targets.rain.view],
                stamp(),
            );
        }
        for (level, down) in self
            .targets
            .levels
            .iter()
            .zip(&self.targets.passes)
            .take(levels)
        {
            draw(
                &mut encoder,
                &self.shared.down_pipeline,
                &down.bind,
                &[&level.high.view, &level.across.view],
                stamp(),
            );
        }
        match over {
            None => draw(
                &mut encoder,
                &self.shared.composite_pipeline,
                &self.targets.composite,
                &[target],
                stamp(),
            ),
            Some(_) => {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("composite over"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.shared.composite_over);
                pass.set_bind_group(0, &self.targets.composite, &[]);
                // Not timed: `MATRIX_DREAMS_GPU_TIMING` covers the stamped passes.
                pass.draw(0..3, 0..1);
            }
        }
        if let Some(t) = &self.timing {
            let n = passes * 2;
            encoder.resolve_query_set(&t.set, 0..n, &t.resolve, 0);
            encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, u64::from(n) * 8);
        }
        gpu.queue.submit([encoder.finish()]);
        if let Some(t) = &mut self.timing {
            t.read(gpu, passes);
        }
    }

    /// The trace's state for this screen and moment, as uniforms.
    fn write_trace(
        &self,
        gpu: &Gpu,
        preset: &Preset,
        frame: &Frame,
        failure_chance: f32,
        atlas_width: u32,
    ) {
        // The intro first (with effects on), on the primary screen, the
        // others empty; the traces start once it is over.
        let (screen, lead) = if preset.intro {
            with_intro(|i| (i.at(frame.time), i.duration()))
        } else {
            (None, 0.0)
        };
        let state = Trace {
            seed: frame.seed,
            screen: frame.screen,
            primary: frame.primary,
            failure_chance: failure_chance / frame.screens.max(1) as f32,
        }
        .at((frame.time - lead).max(0.0));
        let mut intro_line = [[0u32; 4]; 4];
        let (mut intro_shown, mut cursor) = (0, 0);
        if let Some(s) = &screen
            && frame.primary
        {
            for (i, b) in s.line.bytes().take(64).enumerate() {
                intro_line[i / 16][(i / 4) % 4] |= u32::from(b) << (8 * (i % 4));
            }
            intro_shown = s.shown.min(64) as u32;
            cursor = u32::from(s.cursor);
        }
        let pack = |digits: &[u8]| {
            digits
                .iter()
                .enumerate()
                .fold(0u32, |acc, (i, &d)| acc | u32::from(d) << (4 * i))
        };
        let (gw, gh) = preset.glyphs.grid();
        let scale = frame.scale as f32;
        let cell = [
            frame.grid.cell_w as f32 * scale,
            frame.grid.cell_h as f32 * scale,
        ];
        // A digit about 0.68 of a row tall at the font's own proportions
        // (in the atlas a digit is about 0.46 of the cell), as filmed.
        let sy = 0.68;
        let uniform = TraceUniform {
            cell,
            size: [self.width as f32, self.height as f32],
            seed: frame.seed,
            index: state.index,
            locked: u32::from(state.locked),
            digits_lo: pack(&state.number[..8]),
            digits_hi: pack(&state.number[8..]),
            time: state.time,
            badge: state.badge,
            fade: frame.fade.clamp(0.0, 1.0),
            atlas_grid: [gw as f32, gh as f32],
            atlas_cell_px: atlas_width as f32 / gw as f32,
            px_range: preset.glyphs.px_range(),
            glyph_scale: [sy * cell[1] / cell[0], sy],
            bright_share: 0.09,
            double_share: 0.12,
            dim: preset.flat.unwrap_or(0.55),
            // Bright digits are a brighter green, not a glowing white.
            bright: 0.85,
            stroke: preset.stroke,
            flicker: preset.flicker,
            reveal: state.reveal,
            intro_shown,
            intro: screen.map_or(0, |s| match s.style {
                Style::Neo => 1,
                Style::Terminal => 2,
            }),
            cursor,
            intro_line,
        };
        gpu.queue
            .write_buffer(&self.trace_uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// Clear `target` to black (a screen with nothing to show).
    pub fn clear(&self, gpu: &Gpu, target: &wgpu::TextureView) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        gpu.queue.submit([encoder.finish()]);
    }
}

/// An `f32` as IEEE half-float bits (for the palette texture; values are
/// 0..1, so no special cases beyond rounding and zero).
fn f16_bits(v: f32) -> u16 {
    let v = v.clamp(0.0, 65504.0);
    if v < 6.103_515_6e-5 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mant = (bits >> 13) & 0x3ff;
    let round = (bits >> 12) & 1;
    ((exp as u32) << 10 | mant) as u16 + round as u16
}

/// An offscreen colour target with a readback buffer, reused frame after
/// frame: for `--dump` and for hosts that want pixels rather than a
/// surface (the macOS saver draws them through AppKit).
#[derive(Debug)]
pub struct Offscreen {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    width: u32,
    height: u32,
    bytes_per_row: u32,
}

impl Offscreen {
    /// The target's view, to render into directly (for benchmarks).
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// A target of `width × height` in [`DUMP_FORMAT`].
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Offscreen {
        let (width, height) = (width.max(1), height.max(1));
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DUMP_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(bytes_per_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Offscreen {
            texture,
            view,
            readback,
            width,
            height,
            bytes_per_row,
        }
    }

    /// Size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Render one frame and copy it into `rgba` as tightly packed RGBA8
    /// rows (resized as needed). `renderer` must match this target's size.
    pub fn render_into(
        &self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        preset: &Preset,
        frame: &Frame,
        rgba: &mut Vec<u8>,
    ) -> Result<()> {
        renderer.render(gpu, preset, frame, &self.view);
        self.read(gpu, rgba)
    }

    /// As [`Offscreen::render_into`], for layers (see
    /// [`Renderer::render_layers`]).
    pub fn render_layers_into(
        &self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        layers: &[(Preset, Frame, f32)],
        rgba: &mut Vec<u8>,
    ) -> Result<()> {
        renderer.render_layers(gpu, layers, &self.view)?;
        self.read(gpu, rgba)
    }

    /// Copy what the target holds into `rgba`.
    fn read(&self, gpu: &Gpu, rgba: &mut Vec<u8>) -> Result<()> {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.bytes_per_row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit([encoder.finish()]);

        let (tx, rx) = std::sync::mpsc::channel();
        self.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| anyhow!("waiting for the GPU: {e}"))?;
        rx.recv()
            .context("map callback never ran")?
            .context("mapping the readback buffer")?;
        {
            let data = self
                .readback
                .slice(..)
                .get_mapped_range()
                .map_err(|e| anyhow!("reading the mapped buffer: {e}"))?;
            let row_bytes = (self.width * 4) as usize;
            rgba.clear();
            rgba.reserve(row_bytes * self.height as usize);
            for row in data.chunks(self.bytes_per_row as usize) {
                rgba.extend_from_slice(&row[..row_bytes]);
            }
        }
        self.readback.unmap();
        Ok(())
    }
}

/// Where the rain's renewals stand for `preset` at `frame`'s time: none in
/// the looks that do not renew or with effects off.
fn renewal(preset: &Preset, frame: &Frame) -> effects::Renewal {
    if !(preset.renew && preset.effects) {
        return effects::Renewal {
            done: 0,
            progress: None,
        };
    }
    let only = effects::KINDS
        .iter()
        .find(|k| **k as u32 == preset.effect_only)
        .copied();
    effects::renewal(
        frame.seed,
        frame.time,
        only,
        preset.effect_every,
        effects::Pool::of(preset),
    )
}

/// Render one frame offscreen and return it as RGBA8 rows.
pub fn render_to_rgba(
    gpu: &Gpu,
    renderer: &mut Renderer,
    preset: &Preset,
    frame: &Frame,
) -> Result<Vec<u8>> {
    let target = Offscreen::new(gpu, renderer.width, renderer.height);
    let mut rgba = Vec::new();
    target.render_into(gpu, renderer, preset, frame, &mut rgba)?;
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::f16_bits;

    #[test]
    fn half_floats() {
        assert_eq!(f16_bits(0.0), 0);
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(0.5), 0x3800);
        assert_eq!(f16_bits(0.25), 0x3400);
    }
}
