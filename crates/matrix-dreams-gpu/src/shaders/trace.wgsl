// The trace program (see matrix-dreams-core's `trace.rs`), as running on the
// screen: a header row with the number as it locks, `(312) 555-0690`, and
// below it blocks of digit columns, one column per digit position, every
// digit flickering in place; a locked position's column is gone from every
// block. Optionally the SYSTEM FAILURE badge on top. Output as the rain's:
// R = digits and badge (through the palette); G (heads) is unused here.

struct Trace {
    cell: vec2<f32>,         // cell size in pixels
    size: vec2<f32>,         // screen size in pixels
    seed: u32,
    index: u32,              // which trace on this screen
    locked: u32,             // bit p: position p locked
    digits_lo: u32,          // positions 0..7, 4 bits each
    digits_hi: u32,          // positions 8..9
    time: f32,               // the field's clock (stops when frozen)
    badge: f32,              // SYSTEM FAILURE opacity
    fade: f32,
    atlas_grid: vec2<f32>,
    atlas_cell_px: f32,
    px_range: f32,
    glyph_scale: vec2<f32>,  // atlas cell per trace cell (< 1 enlarges)
    bright_share: f32,
    double_share: f32,
    dim: f32,                // brightness of ordinary digits and the header
    bright: f32,             // brightness of bright digits and the badge
    stroke: f32,             // edge offset in atlas pixels (+ = thinner)
    flicker: f32,            // digit changes per second
    reveal: f32,             // the wipe drawing the field, in columns from each block's left
};

@group(0) @binding(0) var<uniform> u: Trace;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

const DIGITS: i32 = 10;
const BLOCK: i32 = 12;       // ten digit columns and a gap of two
const HEADER_ROW: i32 = 1;
const FIELD_ROW: i32 = 3;
const HEADER_SLOTS: i32 = 14; // "(312) 555-0690"
const REVEAL_SOFT: f32 = 2.0; // trace.rs: the wipe's soft edge, in columns

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn mix32(x0: u32) -> u32 {
    var x = x0;
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

fn hash(salt: u32, a: u32, b: u32, c: u32) -> u32 {
    return mix32(mix32(mix32(mix32(u.seed + salt * 0x9e3779b9u) ^ a) ^ b) ^ c);
}

fn unit(h: u32) -> f32 {
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

fn median3(v: vec3<f32>) -> f32 {
    return max(min(v.r, v.g), min(max(v.r, v.g), v.b));
}

// How much of the pixel at `uv` (0..1 in a box `box_px` on screen)
// character `ch` covers; `scale` maps the box to the atlas cell around its
// centre.
fn coverage(ch: u32, uv: vec2<f32>, scale: vec2<f32>, box_px: f32) -> f32 {
    let q = (uv - 0.5) * scale + 0.5;
    if (any(q < vec2<f32>(0.0)) || any(q > vec2<f32>(1.0))) {
        return 0.0;
    }
    let gw = u32(u.atlas_grid.x);
    let i = ch - 32u;
    let at = vec2<f32>(f32(i % gw), f32(i / gw));
    let sd = median3(textureSampleLevel(atlas, samp, (at + q) / u.atlas_grid, 0.0).rgb);
    let px_range = max(u.px_range * box_px / (u.atlas_cell_px * max(scale.x, scale.y)), 1.0);
    return clamp(px_range * (sd - 0.5 - u.stroke / u.px_range) + 0.5, 0.0, 1.0);
}

fn number_digit(p: i32) -> u32 {
    if (p < 8) {
        return (u.digits_lo >> (u32(p) * 4u)) & 15u;
    }
    return (u.digits_hi >> (u32(p - 8) * 4u)) & 15u;
}

fn is_locked(p: i32) -> bool {
    return ((u.locked >> u32(p)) & 1u) == 1u;
}

// The character in header slot s (0 = nothing yet): punctuation comes with
// the digit before it, as the film's "2)" shows.
fn header_char(s: i32) -> u32 {
    switch s {
        case 0: { return 40u; }
        case 4: { return select(0u, 41u, is_locked(2)); }
        case 5: { return 0u; }
        case 9: { return select(0u, 45u, is_locked(5)); }
        default: {
            var p = s - 1;
            if (s > 9) {
                p = s - 4;
            } else if (s > 5) {
                p = s - 3;
            }
            return select(0u, 48u + number_digit(p), is_locked(p));
        }
    }
}

// Light at field point `f` (in cells; the header's slots start one column
// left of the first block, so its first digits stand over their columns).
fn field(f: vec2<f32>, box_px: f32) -> f32 {
    let col = i32(floor(f.x));
    let row = i32(floor(f.y));
    let uv = f - floor(f);
    if (row == HEADER_ROW) {
        let s = col + 1;
        if (s < 0 || s >= HEADER_SLOTS) {
            return 0.0;
        }
        let ch = header_char(s);
        if (ch == 0u) {
            return 0.0;
        }
        // As bright as the field's ordinary digits: brighter, its glow
        // made it look larger than them.
        return u.dim * coverage(ch, uv, u.glyph_scale, box_px);
    }
    if (row < FIELD_ROW || col < 0) {
        return 0.0;
    }
    let p = col % BLOCK;
    // At a trace's start a soft wipe draws the field, the same in every
    // block: first column, second, and so on, several fading in at once.
    let shown = clamp((u.reveal - f32(p)) / REVEAL_SOFT, 0.0, 1.0);
    if (p >= DIGITS || shown <= 0.0 || is_locked(p)) {
        return 0.0;
    }
    // Every digit changes `flicker` times a second, each at its own moment.
    let cu = u32(col);
    let ru = u32(row);
    let salt = 200u + u.index * 8u;
    let n = u32(floor(u.time * u.flicker + unit(hash(salt, cu, ru, 0u))));
    let d = hash(salt + 1u, cu, ru, n) % 10u;
    var cover = coverage(48u + d, uv, u.glyph_scale, box_px);
    if (unit(hash(salt + 2u, cu, ru, n)) < u.double_share) {
        // Double exposure: a second digit at half strength (Marshall's
        // "two characters on the same cell").
        let d2 = hash(salt + 3u, cu, ru, n) % 10u;
        cover = max(cover, 0.5 * coverage(48u + d2, uv, u.glyph_scale, box_px));
    }
    if (unit(hash(salt + 4u, cu, ru, n)) < u.bright_share) {
        return u.bright * cover * shown;
    }
    return u.dim * cover * shown;
}

// The SYSTEM FAILURE badge, centred on the screen: (light, how much it
// hides behind). Letters are `ch` tall at the font's own proportions and
// step by its advance, ADVANCE of the atlas cell.
const ADVANCE: f32 = 0.56;

fn badge(px: vec2<f32>) -> vec2<f32> {
    let text = array<u32, 14>(83u, 89u, 83u, 84u, 69u, 77u, 32u, 70u, 65u, 73u, 76u, 85u, 82u, 69u);
    // Letters as tall as the field's digits: the same
    // atlas-cell-to-screen scale as a digit cell.
    let ch = u.cell.y / u.glyph_scale.y;
    let step = ADVANCE * ch;
    let text_size = vec2<f32>(14.0 * step, 0.62 * ch);
    let pad = vec2<f32>(0.45 * ch, 0.3 * ch);
    let centre = 0.5 * u.size;
    let d = abs(px - centre) - (0.5 * text_size + pad);
    if (d.x > 0.0 || d.y > 0.0) {
        return vec2<f32>(0.0);
    }
    let line = max(2.0, 0.035 * ch);
    if (d.x > -line || d.y > -line) {
        return vec2<f32>(1.0, 1.0);
    }
    let t = (px - (centre - vec2<f32>(0.5 * text_size.x, 0.5 * ch))) / vec2<f32>(step, ch);
    if (t.x < 0.0 || t.y < 0.0 || t.x >= 14.0 || t.y >= 1.0) {
        return vec2<f32>(0.0, 1.0);
    }
    let i = i32(floor(t.x));
    let uv = vec2<f32>(t.x - floor(t.x), t.y);
    return vec2<f32>(coverage(text[i], uv, vec2<f32>(ADVANCE, 1.0), ch), 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    // The screen, one column in: the header's "(" sits at the left edge,
    // the first block under its digits.
    let f = pos.xy / u.cell - vec2<f32>(1.0, 0.0);
    let box_px = 0.5 * (u.cell.x + u.cell.y);
    var v = vec2<f32>(field(f, box_px), 0.0);
    if (u.badge > 0.0) {
        let b = badge(pos.xy);
        // Inside the box the field is dimmed; the frame and text are as
        // bright as the brightest digits and glow no more than they do.
        v = mix(v, v * 0.15, b.y * u.badge);
        v.x = max(v.x, u.bright * b.x * u.badge);
    }
    v *= u.fade;
    // Alpha carries the rain's interference glow; none here.
    return vec4<f32>(v.x, v.y, 0.0, 0.0);
}
