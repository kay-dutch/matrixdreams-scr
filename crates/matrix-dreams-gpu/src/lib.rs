//! The GPU side of Matrix Dreams: the wgpu renderer (rain, bloom and palette
//! passes) and the GPU setup. Used by the `matrix-dreams-scr` app and, later,
//! by the macOS `.saver` bundle.

pub mod gpu;
pub mod render;

pub use gpu::{Gpu, instance};
pub use render::{
    DUMP_FORMAT, Frame, Offscreen, Renderer, render_to_rgba, set_festive, set_viewer,
};

/// Write RGBA8 rows as a PNG.
pub fn write_png(
    path: &std::path::Path,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> anyhow::Result<()> {
    use anyhow::Context;
    image::save_buffer(path, rgba, width, height, image::ColorType::Rgba8)
        .with_context(|| format!("writing {}", path.display()))
}
