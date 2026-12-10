// Bloom, after Rezmason's regl pass: a pyramid of five levels, each
// high-passed and downsampled from the one before (the first from the
// rain), each blurred once with a 3-tap kernel.
//
// Two passes per level: `fs_down` writes the level's high-passed
// downsample (the next level's source) and, from the same samples, its
// blur across; `fs_blur` blurs that down. Same result as three passes, one
// render pass fewer per level (CPU cost is per pass).

struct Pass {
    src_texel: vec2<f32>,    // 1 / source size
    dir: vec2<f32>,          // fs_blur: direction in source texels
    threshold: f32,          // fs_down: high pass
    _pad: f32,
    dst_texel: vec2<f32>,    // fs_down: 1 / this level's size
};

@group(0) @binding(0) var<uniform> pass_u: Pass;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

fn high_pass(c: vec4<f32>) -> vec4<f32> {
    return select(c, vec4<f32>(0.0), c < vec4<f32>(pass_u.threshold));
}

// The high-passed downsample at `uv`: four bilinear taps cover a 4×4
// texel footprint of the source, so thin glyph strokes do not alias.
fn down(uv: vec2<f32>) -> vec4<f32> {
    let d = pass_u.src_texel;
    let s = textureSampleLevel(src, samp, uv + vec2<f32>(-d.x, -d.y), 0.0)
        + textureSampleLevel(src, samp, uv + vec2<f32>(d.x, -d.y), 0.0)
        + textureSampleLevel(src, samp, uv + vec2<f32>(-d.x, d.y), 0.0)
        + textureSampleLevel(src, samp, uv + vec2<f32>(d.x, d.y), 0.0);
    return high_pass(s * 0.25);
}

struct Down {
    @location(0) high: vec4<f32>,
    @location(1) across: vec4<f32>,
};

@fragment
fn fs_down(i: Out) -> Down {
    let o = vec2<f32>(pass_u.dst_texel.x, 0.0);
    let here = down(i.uv);
    // Clamp like the sampler would at the level's edge.
    let lo = max(i.uv - o, vec2<f32>(0.5 * pass_u.dst_texel.x, i.uv.y));
    let hi = min(i.uv + o, vec2<f32>(1.0 - 0.5 * pass_u.dst_texel.x, i.uv.y));
    var r: Down;
    r.high = here;
    r.across = here * 0.442 + (down(lo) + down(hi)) * 0.279;
    return r;
}

@fragment
fn fs_blur(i: Out) -> @location(0) vec4<f32> {
    let o = pass_u.dir * pass_u.src_texel;
    return textureSampleLevel(src, samp, i.uv, 0.0) * 0.442
        + (textureSampleLevel(src, samp, i.uv + o, 0.0)
            + textureSampleLevel(src, samp, i.uv - o, 0.0)) * 0.279;
}
