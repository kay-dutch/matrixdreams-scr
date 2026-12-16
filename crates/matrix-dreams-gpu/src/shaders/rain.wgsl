// The rain pass: for each pixel, the world cell it falls in, that cell's
// brightness and glyph (a line-for-line copy of matrix-dreams-core's
// `rain.rs`), and the glyph's coverage from the MSDF atlas.
// Output: R = trail brightness, G = head brightness (Rezmason's layout).

struct Rain {
    origin: vec2<f32>,       // world point of pixel (0, 0)
    cell: vec2<f32>,         // cell size in points
    inv_scale: f32,          // points per pixel
    time: f32,
    seed: u32,
    glyph_count: u32,
    atlas_grid: vec2<f32>,
    atlas_cell_px: f32,
    px_range: f32,
    fall_speed: f32,
    drop_length: f32,
    base_brightness: f32,
    base_contrast: f32,
    flat: f32,               // 0 = none
    head_share: f32,
    gap_share: f32,
    edge_crop: f32,
    change_kind: u32,        // 0 cycle, 1 random, 2 synchronized
    rate: f32,               // cycle/random: per second; synchronized: tick_hz
    busy_share: f32,
    busy_ticks: u32,
    calm_ticks: u32,
    blend: f32,
    fade: f32,
    stroke: f32,             // edge offset in atlas pixels (+ = thinner)
    glyph_common: u32,       // the common glyphs: the first n of the atlas
    glyph_rare: f32,         // share of picks over the whole set
    depth_scale: f32,        // depth layer: cell size relative to the main one (0 = none)
    depth_dim: f32,          // depth layer: brightness
    flight0: vec4<f32>,      // flight: eye x, eye y, z0 (points), travel (z0 units)
    flight1: vec4<f32>,      // flight: reveal, layer gap, occupancy, on (1 flight, 2 corridor, 0 off)
    flight2: vec4<u32>,      // flight: wall layer, layers per cycle, layers in layer_f/u, golden (1/0)
    fx0: vec4<f32>,          // effect: kind (0 none), age (s), origin x, y (world points)
    fx1: vec4<f32>,          // effect: direction, desk x, desk width, desk y
    fx2: vec4<f32>,          // effect: desk height, -, -, -
    fig0: vec4<f32>,         // corridor figure: depth (z0), x (z0), walk phase, turn (0..1)
    fig1: vec4<f32>,         // corridor figure: alpha (0 = none), height (z0), hand on hip (0..1), atlas frame + 1 (0 = drawn)
    festive: vec4<f32>,      // the Christmas hat: on (1/0), the figure's head top (x, y in her heights), -
    tear: vec4<f32>,         // the flight's spreading dissolve: origin x, run (world points), way (0 both, 1 rightward, 2 leftward), lean (0: none)
    lift: vec4<f32>,         // the column wave: crest x, half width (world points), the crest's rise (0: none), -
    tear1: vec4<f32>,        // the dissolve, more: how much it speeds up as it runs (flight::tear_reach), its clock (FlightState::page), -, -
    title0: vec4<f32>,       // title: shown (1/0), image height / width, padding / height, width (z0)
    title1: vec4<f32>,       // title: its centre and eye, the main screen's centre (world points); where the title's letters end (share of the image's height), -
    title_bands: array<vec4<f32>, 4>, // title bands, top first: depth (z0), offset x, y (z0), alpha
    speed: vec4<f32>,        // the slowest column's share of fall_speed, 1999's stammer (1/0), -, -
    // The flight's layers this frame (flight.rs `layers`), nearest first:
    // what is the same for every pixel, worked out once on the CPU.
    layer_f: array<vec4<f32>, 24>, // depth (z0), brightness, shift in cells (x, y)
    layer_u: array<vec4<u32>, 24>, // seed, column key (occupancy hash less the column), wall (1/0), -
};

// The seed the hashes use: the world's for the main layer, a variant for
// the depth layer behind it.
var<private> seed: u32;
// The corridor figure's red dress, for the B channel.
var<private> corridor_red: f32;
// The flight's tear at this pixel: how far the field behind the wall shows
// (1 where the wall has gone).
var<private> tear_behind: f32;
// The Christmas hat's light where it shows: red (to B), white (to G), and
// how much it covers what is behind.
var<private> hat_red: f32;
var<private> hat_white: f32;
var<private> hat_cover: f32;

// Signed distance to triangle (a, b, c), negative inside.
fn sd_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let e0 = b - a;
    let e1 = c - b;
    let e2 = a - c;
    let v0 = p - a;
    let v1 = p - b;
    let v2 = p - c;
    let q0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    let q1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    let q2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d = min(min(
        vec2<f32>(dot(q0, q0), s * (v0.x * e0.y - v0.y * e0.x)),
        vec2<f32>(dot(q1, q1), s * (v1.x * e1.y - v1.y * e1.x))),
        vec2<f32>(dot(q2, q2), s * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}

// Signed distance to a box of half size `b` with corners rounded by `r`.
fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// The Christmas hat at point `h` in its own units (its height 1; origin the
// middle of the fur band, y up; tipped `tilt` radians, positive to the
// left), `aa` a pixel in those units: (red, white, cover). A red cone
// leaning over, a white fur band, a white pom-pom at the tip.
fn hat(h0: vec2<f32>, tilt: f32, aa: f32) -> vec3<f32> {
    let cs = vec2<f32>(cos(tilt), sin(tilt));
    let h = vec2<f32>(cs.x * h0.x + cs.y * h0.y, -cs.y * h0.x + cs.x * h0.y);
    // A Santa hat's cone droops: its tip hangs off to the side.
    let cone = min(
        sd_triangle(h, vec2<f32>(-0.48, 0.04), vec2<f32>(0.48, 0.04), vec2<f32>(-0.18, 0.72)),
        sd_triangle(h, vec2<f32>(-0.30, 0.40), vec2<f32>(0.10, 0.70), vec2<f32>(-0.78, 0.50)));
    let band = sd_round_box(h, vec2<f32>(0.56, 0.12), 0.1);
    let pom = length(h - vec2<f32>(-0.80, 0.48)) - 0.12;
    let fur = 1.0 - smoothstep(-aa, aa, min(band, pom));
    let red = (1.0 - smoothstep(-aa, aa, cone)) * (1.0 - fur);
    // A little shading: the cone darker toward its far side and tip.
    let shade = 0.75 + 0.25 * clamp(0.5 - h.x, 0.0, 1.0) - 0.15 * clamp(h.y, 0.0, 1.0);
    return vec3<f32>(red * shade, fur, max(red, fur));
}

@group(0) @binding(0) var<uniform> u: Rain;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var figure_atlas: texture_2d<f32>;
@group(0) @binding(4) var title_atlas: texture_2d<f32>;

const SQRT_2: f32 = 1.4142135;
const SQRT_5: f32 = 2.236068;

const SALT_COLUMN_OFFSET: u32 = 1u;
const SALT_COLUMN_SPEED: u32 = 2u;
const SALT_HEAD: u32 = 3u;
const SALT_GAP: u32 = 4u;
const SALT_GLYPH_PHASE: u32 = 5u;
const SALT_GLYPH_START: u32 = 6u;
const SALT_GLYPH_PICK: u32 = 7u;
const SALT_BUSY: u32 = 8u;
const SALT_GLYPH_RARE: u32 = 9u;
const SALT_STAMMER: u32 = 10u;
// rain.rs: 1999's stammer, a hold of one film frame in each slot.
const STAMMER_SLOT: f32 = 0.4;
const STAMMER_HOLD: f32 = 0.041666668;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole target.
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
    return mix32(mix32(mix32(mix32(seed + salt * 0x9e3779b9u) ^ a) ^ b) ^ c);
}

fn unit(h: u32) -> f32 {
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

fn wobble(x: f32) -> f32 {
    return x + 0.3 * sin(SQRT_2 * x) + 0.2 * sin(SQRT_5 * x);
}

fn column_speed(c: i32) -> f32 {
    let min = u.speed.x;
    return min + (1.0 - min) * unit(hash(SALT_COLUMN_SPEED, u32(c), 0u, 0u));
}

fn fall_time(t: f32) -> f32 {
    if (u.speed.y < 0.5) {
        return t;
    }
    let k = floor(t / STAMMER_SLOT);
    let at = k * STAMMER_SLOT
        + unit(hash(SALT_STAMMER, u32(k), 0u, 0u)) * (STAMMER_SLOT - STAMMER_HOLD);
    return t - k * STAMMER_HOLD - clamp(t - at, 0.0, STAMMER_HOLD);
}

fn phase(c: i32, r: i32, t: f32) -> f32 {
    let offset = unit(hash(SALT_COLUMN_OFFSET, u32(c), 0u, 0u)) * 100.0;
    let column_time = offset + fall_time(t) * u.fall_speed * column_speed(c);
    return wobble((column_time - 0.01 * f32(r)) / u.drop_length);
}

struct Wave {
    wave: f32,
    drop: i32,
};

fn wave(c: i32, r: i32, t: f32) -> Wave {
    let p = phase(c, r, t);
    let drop = i32(floor(p));
    let dark = unit(hash(SALT_GAP, u32(c), u32(drop), 0u)) < u.gap_share;
    var w = 1.0 - (p - floor(p));
    if (dark) {
        w = 0.0;
    }
    return Wave(w, drop);
}

struct Cell {
    brightness: f32,
    head: bool,
};

fn cell(c: i32, r: i32, t: f32) -> Cell {
    let here = wave(c, r, t);
    let below = wave(c, r + 1, t);
    let bottom = here.wave > below.wave;
    let head = bottom && unit(hash(SALT_HEAD, u32(c), u32(here.drop), 0u)) < u.head_share;
    var b = here.wave * u.base_contrast + u.base_brightness;
    if (u.flat > 0.0 && b > 0.0 && !head) {
        b = u.flat;
    }
    return Cell(max(b, 0.0), head);
}

struct Glyph {
    now: u32,
    before: u32,
    blend: f32,
};

fn pick(c: u32, r: u32, n: u32) -> u32 {
    let rare = unit(hash(SALT_GLYPH_RARE, c, r, n)) < u.glyph_rare;
    let range = select(clamp(u.glyph_common, 1u, u.glyph_count), u.glyph_count, rare);
    return hash(SALT_GLYPH_PICK, c, r, n) % range;
}

// The draw number at tick k: every tick when busy, else every `calm`
// ticks at the cell's own offset.
fn sync_draw(c: u32, r: u32, k: u32, lag: u32) -> u32 {
    let busy = unit(hash(SALT_BUSY, c, r, k / max(u.busy_ticks, 1u))) < u.busy_share;
    if (busy) {
        return k * 2u + 1u;
    }
    return (k + lag) / max(u.calm_ticks, 1u) * 2u;
}

fn glyph(c: i32, r: i32, t: f32) -> Glyph {
    let cu = u32(c);
    let ru = u32(r);
    if (u.change_kind == 2u) {
        let tick = u32(max(floor(t * u.rate), 0.0));
        let since = t - f32(tick) / u.rate;
        let lag = hash(SALT_GLYPH_PHASE, cu, ru, 0u) % max(u.calm_ticks, 1u);
        // The glyph at the tick before (a new draw may pick the same one):
        // a calm cell's draw is mostly unchanged, and the same draw is the
        // same glyph, with nothing to hash.
        let now_draw = sync_draw(cu, ru, tick, lag);
        let before_draw = sync_draw(cu, ru, select(tick - 1u, 0u, tick == 0u), lag);
        let now = pick(cu, ru, now_draw);
        var before = now;
        if (before_draw != now_draw) {
            before = pick(cu, ru, before_draw);
        }
        let changed = tick > 0u && now != before;
        return Glyph(now, before, select(0.0, 0.5, changed && since < u.blend));
    }
    let x = t * u.rate + unit(hash(SALT_GLYPH_PHASE, cu, ru, 0u));
    let n = u32(floor(x));
    if (u.change_kind == 1u) {
        return Glyph(pick(cu, ru, n), pick(cu, ru, n - 1u), 0.0);
    }
    let start = hash(SALT_GLYPH_START, cu, ru, 0u);
    return Glyph((start + n) % u.glyph_count, (start + n - 1u) % u.glyph_count, 0.0);
}

fn median3(v: vec3<f32>) -> f32 {
    return max(min(v.r, v.g), min(max(v.r, v.g), v.b));
}

// How much of the pixel at `uv` (0..1 in the cell) glyph `index` covers.
fn coverage(index: u32, uv: vec2<f32>, px_range: f32) -> f32 {
    let gw = u32(u.atlas_grid.x);
    let at = vec2<f32>(f32(index % gw), f32(index / gw));
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        return 0.0;
    }
    let q = (uv - 0.5) * (1.0 - u.edge_crop) + 0.5;
    let sd = median3(textureSampleLevel(atlas, samp, (at + q) / u.atlas_grid, 0.0).rgb);
    return clamp(px_range * (sd - 0.5 - u.stroke / u.px_range) + 0.5, 0.0, 1.0);
}

// Trail (x) and head (y) light of cell (c, r) at `uv` and time `t`.
// Interference (kind 4) at world point `p`: how much extra glow, 0 to 1.
// Two or three thick horizontal bars across the whole desk: each appears at a random height at its own moment, drifts a
// few rows up and down at about the squares' pace, and fades. The random
// numbers come from the event's origin and the bar's number.
fn interference(p: vec2<f32>) -> f32 {
    if (u32(u.fx0.x) != 4u) {
        return 0.0;
    }
    let age = u.fx0.y;
    let desk_h = max(u.fx2.x, 1.0);
    let seed_a = fract(u.fx0.z * 0.001234 + u.fx0.w * 0.004321);
    let seed_b = fract(u.fx0.w * 0.002345 + 0.37);
    var glow = 0.0;
    for (var i = 0; i < 3; i++) {
        let fi = f32(i);
        let r = fract(vec4<f32>(seed_a, seed_b, seed_a * 3.1, seed_b * 2.7) + fi * vec4<f32>(0.37, 0.61, 0.29, 0.53));
        // Its own life: starts 0 to 2.5 s in, lasts 3 to 4 s.
        let start = fi * 0.9 + r.z * 0.8;
        let life = 3.0 + r.w;
        let a = age - start;
        let alive = smoothstep(0.0, 0.7, a) * (1.0 - smoothstep(life - 1.0, life, a));
        if (alive <= 0.0) {
            continue;
        }
        // Height: anywhere but the very edges; drift: up to 6 rows each
        // way, about one swing in 3 s (a peak speed like the squares').
        let y0 = u.fx1.w + desk_h * (0.1 + 0.8 * r.x);
        let drift = (2.0 + 4.0 * r.y) * sin(6.2831853 * a / (2.5 + r.z) + r.w * 6.0) * u.cell.y;
        // Half-height: the bars are 4 to 8 rows tall.
        let thick = (2.0 + 2.0 * r.y) * u.cell.y;
        let dy = (p.y - (y0 + drift)) / thick;
        // Flat across the bar's middle, soft at its edges.
        glow += (1.0 - smoothstep(0.6, 1.4, abs(dy))) * alive;
    }
    return clamp(glow, 0.0, 1.0);
}

// The effect under way (matrix-dreams-core's `effects.rs`) at world point
// `p` (a cell's centre): (multiplier, addition, share drawn as a head) for
// the cell's brightness. Placed on the whole desk, so it spreads across
// screens.
fn effect(p: vec2<f32>) -> vec3<f32> {
    let kind = u32(u.fx0.x);
    // 4 (interference) is drawn apart; 5 (the rain renewing) by the
    // renderer, as a second rain.
    if (kind == 0u || kind >= 4u) {
        return vec3<f32>(1.0, 0.0, 0.0);
    }
    let age = u.fx0.y;
    let origin = u.fx0.zw;
    let d = (p - origin) / u.cell;
    if (kind == 1u) {
        // Ripples, as on 1's operator screens: a thick band of overexposed glyphs, about 3.5 cells,
        // in the heads' mint-white with their glow, growing 6 cells a
        // second (slower than Rezmason's), normal rain inside, fading at
        // the end.
        let dist = max(abs(d.x), abs(d.y));
        // Across the whole screen in 2.5 s: half the (reference)
        // screen's width in 2.5 s, in cells per second, from wherever it
        // starts.
        let speed = u.flight0.z / (5.0 * u.cell.x);
        let ring = age * speed - dist;
        // The whole effect eases in and out.
        let fade = smoothstep(0.0, 0.6, age) * (1.0 - smoothstep(5.0, 8.0, age));
        // Gradual glow: a glyph brightens over two cells as the
        // band comes, holds across its core, and dies away over five
        // after it has passed.
        let band = smoothstep(-2.0, 0.5, ring) * (1.0 - smoothstep(2.0, 7.0, ring));
        // Bright, but the glyphs stay readable (the film's band is mint
        // glyphs, not a white blur): partly trail, partly head colour.
        return vec3<f32>(1.0, 0.8 * band * fade, 0.45 * band * fade);
    }
    // Sweep: a band of light four cells wide runs across the whole desk.
    let band = 4.0 * u.cell.x;
    let s = age / 5.0;
    var x = u.fx1.y - band + s * (u.fx1.z + 2.0 * band);
    if (u.fx1.x < 0.0) {
        x = u.fx1.y + u.fx1.z + band - s * (u.fx1.z + 2.0 * band);
    }
    let k = (p.x - x) / band;
    return vec3<f32>(1.0, 0.7 * exp(-k * k), 0.0);
}

fn shade(c: i32, r: i32, uv: vec2<f32>, t: f32, px_range: f32) -> vec2<f32> {
    return shade_fx(c, r, uv, t, px_range, vec3<f32>(1.0, 0.0, 0.0));
}

fn shade_fx(c: i32, r: i32, uv: vec2<f32>, t: f32, px_range: f32, fx: vec3<f32>) -> vec2<f32> {
    let v = shade_lit(c, r, uv, t, px_range, fx.xy);
    // The effect's share is drawn as a head: white, glowing.
    let h = clamp(fx.z, 0.0, 1.0);
    return vec2<f32>(v.x * (1.0 - h), v.y + v.x * h);
}

fn shade_lit(c: i32, r: i32, uv: vec2<f32>, t: f32, px_range: f32, fx: vec2<f32>) -> vec2<f32> {
    var lit = cell(c, r, t);
    lit.brightness = min(lit.brightness * fx.x + fx.y, 1.0);
    if (lit.brightness <= 0.0) {
        return vec2<f32>(0.0);
    }
    let g = glyph(c, r, t);
    var cover = coverage(g.now, uv, px_range);
    if (g.blend > 0.0) {
        cover = mix(cover, coverage(g.before, uv, px_range), g.blend);
    }
    if (u.flight2.w == 1u) {
        // Golden (3's Neo-vision of the machines): the code is light. A
        // trail is a soft vertical filament with the glyph faint inside;
        // a head is a round sparkle.
        let d = uv - 0.5;
        if (lit.head) {
            let spark = exp(-dot(d, d) / 0.02);
            return vec2<f32>(0.0, lit.brightness * spark);
        }
        let filament = exp(-(d.x * d.x) / 0.004);
        return vec2<f32>(lit.brightness * max(0.45 * cover, filament), 0.0);
    }
    let v = lit.brightness * cover;
    if (lit.head) {
        return vec2<f32>(0.0, v);
    }
    return vec2<f32>(v, 0.0);
}

// The layers' salts (31, 32, 33) are in flight.rs, which hashes them.

// The flight (see matrix-dreams-core's `flight.rs`): the ray from the eye
// through this pixel's point on the screens, through layers of column
// strips at growing depth; each layer is the rain under its own seed. The
// wall layers (every `per`th) are whole and unshifted, so at rest the wall
// before the eye *is* the 2D rain, pixel for pixel.
// The flight's spreading dissolve (the "3D effects" tear): the wall
// dissolves column by column as it always has, each column at its own
// random moment, but the moments lean toward the column's distance from a
// starting point (the middle of the main screen, or one edge of the desk),
// so the dissolve spreads from there with no edge; the depth behind fades
// in the same way. `u.tear.w` is the lean (0: none, the plain dissolve).

// When the dissolve reaches screen point x, as a share of its plain run:
// the distance from its origin as a share of the run (0 at the origin, 1 at
// the far edge), through flight::tear_reach (the same pace at the start,
// then faster and faster).
fn tear_share(x: f32) -> f32 {
    var d = abs(x - u.tear.x);
    if (u.tear.z > 1.5) {
        d = u.tear.x - x;
    } else if (u.tear.z > 0.5) {
        d = x - u.tear.x;
    }
    let s = clamp(d / max(u.tear.y, 1.0), 0.0, 1.0);
    return s - 0.5 * u.tear1.x * s * s;
}

// The column wave (matrix-dreams-core's `lift.rs`): how far column `c`
// rises, from its centre's distance to the crest (a raised cosine).
fn lift_of(c: i32) -> f32 {
    let x = (f32(c) + 0.5) * u.cell.x;
    let d = min(abs(x - u.lift.x) / u.lift.y, 1.0);
    return u.lift.z * 0.5 * (1.0 + cos(3.14159265 * d));
}

// The flat rain at `world` with the column wave passing: each column a
// rigid strip, raised toward the eye by its lift, so it grows about its
// centre across and about the eye's height down, a little brighter; a
// raised strip covers its neighbours' edges (the highest wins). A lift of
// at most a tenth widens a strip by at most a ninth, so the column here
// and the two beside it are all that can cover this point.
fn lifted(world: vec2<f32>, c0: i32, px_range: f32) -> vec2<f32> {
    var best = c0;
    var best_lift = -1.0;
    for (var k = -1; k <= 1; k++) {
        let c = c0 + k;
        let h = lift_of(c);
        let centre = (f32(c) + 0.5) * u.cell.x;
        if (abs(world.x - centre) * (1.0 - h) <= 0.5 * u.cell.x && h > best_lift) {
            best = c;
            best_lift = h;
        }
    }
    let h = max(best_lift, 0.0);
    let s = 1.0 - h;
    let centre = (f32(best) + 0.5) * u.cell.x;
    let fy = (u.flight0.y + (world.y - u.flight0.y) * s) / u.cell.y;
    let r = i32(floor(fy));
    let uv = vec2<f32>((world.x - centre) * s / u.cell.x + 0.5, fy - floor(fy));
    let cell_centre = vec2<f32>(centre, (f32(r) + 0.5) * u.cell.y);
    let v = shade_fx(best, r, uv, u.time, max(px_range / s, 1.0), effect(cell_centre));
    // Nearer, a little brighter.
    return v * (1.0 + 3.0 * h);
}

fn flight(world: vec2<f32>, px_range: f32) -> vec2<f32> {
    let eye = u.flight0.xy;
    let reveal = u.flight1.x;
    let occupancy = u.flight1.z;
    var v = vec2<f32>(0.0);
    // Reality is thin: dissolving from one place, it shows the depth there
    // first (unspread, the layers' brightness fades it in with the reveal).
    let lean = u.tear.w;
    let spreading = lean > 0.0;
    // Spreading, the wall goes on its own clock, at an even pace over the
    // "3D effects" time, well ahead of the reveal (the camera's 8 s break).
    let clock = u.tear1.y;
    tear_behind = reveal;
    if (spreading) {
        tear_behind = clamp((clock - lean * tear_share(world.x)) / (1.0 - lean), 0.0, 1.0);
    }
    for (var i = 0u; i < u.flight2.z; i++) {
        let lf = u.layer_f[i];
        let lu = u.layer_u[i];
        // Depth (a multiple of z0) and brightness: per layer, from the CPU.
        let q = lf.x;
        let bright = lf.y;
        let is_wall = lu.z != 0u;
        let p = eye + (world - eye) * q;
        let shift = lf.zw * u.cell;
        let f = (p + shift) / u.cell;
        let c = i32(floor(f.x));
        let r = i32(floor(f.y));
        // Walls are whole at rest and thin out to the field's occupancy as
        // they break up; ordinary layers keep their own columns. The hash is
        // hash(SALT_LAYER_OCC, n, c, 0) under the layer's seed, its first
        // half done on the CPU.
        let h = unit(mix32(mix32(lu.y ^ u32(c)) ^ 0u));
        var kept: bool;
        // A wall column the dissolve keeps for the field (below the
        // occupancy) but has taken away for now: how much of it shows.
        var keeper = 1.0;
        if (is_wall && spreading) {
            // The column's own moment, as unspread (it goes once the reveal
            // passes (1 - h) / (1 - occupancy)), leaned toward its distance
            // from the origin, on the dissolve's clock.
            let x = eye.x + ((f32(c) + 0.5) * u.cell.x - shift.x - eye.x) / q;
            let share = tear_share(x);
            let own = (1.0 - h) / (1.0 - occupancy);
            if (own > 1.0) {
                // One of the field's columns (as unspread, it never goes):
                // it goes with its neighbours all the same (a column left
                // standing alone where the dissolve began broke the
                // spread), at its own leaned moment, and comes back with
                // the field everywhere in the break's last stretch, whole
                // at its end as unspread.
                let gone = clock >= mix(h / occupancy, share, lean);
                keeper = select(1.0, clamp((reveal - lean) / (1.0 - lean), 0.0, 1.0), gone);
                kept = keeper > 0.0;
            } else {
                kept = clock < mix(own, share, lean);
            }
        } else {
            kept = h < select(occupancy, mix(1.0, occupancy, reveal), is_wall);
        }
        if (!kept) {
            continue;
        }
        seed = lu.x;
        // Effects show on the walls while flat, giving way as they open.
        var fx = vec3<f32>(1.0, 0.0, 0.0);
        if (is_wall && reveal < 1.0) {
            let centre = (vec2<f32>(f32(c), f32(r)) + 0.5) * u.cell - shift;
            fx = mix(effect(centre), fx, reveal);
        }
        let s = shade_fx(c, r, f - floor(f), u.time, max(px_range / q, 1.0), fx);
        if (spreading && !is_wall) {
            v += s * bright * tear_behind;
        } else if (keeper < 1.0) {
            v += s * bright * keeper;
        } else {
            v += s * bright;
        }
    }
    return v;
}

// Neo-vision (1, 2:05): an endless corridor of code walked slowly down. No
// geometry: the ray from the eye (as the flight's) through this pixel is
// cut with the corridor's walls (x = ±W), floor and ceiling (y = ±H), in
// units of z0; the rain is drawn on the surface it hits, in that
// surface's coordinates (walls: columns along the corridor, falling down;
// floor and ceiling: columns across it, falling toward the viewer). Bright
// frames on the walls like the film's door frames; white sparkles in the
// air; the distance fades.
const CORRIDOR_W: f32 = 0.42;
const CORRIDOR_H: f32 = 0.27;
const CORRIDOR_SPEED: f32 = 0.12;
const CORRIDOR_FRAME: f32 = 1.1;
// Sparkles drift toward the eye on their own, z0 per second, on top of
// the travel (not hanging in place, slowly flying in).
const SPARKLE_DRIFT: f32 = 0.18;
// Far away, where a glyph cell shrinks to a few pixels, the code melts into
// its average glow (many cells sharing a pixel would blink): the level of
// that glow, as a share of a lit surface's brightness.
const CORRIDOR_HAZE: f32 = 0.06;
// Seconds of a frame's motion the corridor's surfaces are blurred over
// (one frame at 30 fps): near surfaces glide instead of jumping.
const CORRIDOR_SHUTTER: f32 = 1.0 / 30.0;

fn sd_capsule(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h) - r;
}

// Smooth union.
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

fn sd_ellipse(p: vec2<f32>, c: vec2<f32>, r: vec2<f32>) -> f32 {
    let q = (p - c) / r;
    return (length(q) - 1.0) * min(r.x, r.y);
}

// The dress's half width at height `y` (fitted: bust, waist, hips, a
// gently flared hem), by straight pieces through those points.
fn dress_half_width(y: f32) -> f32 {
    if (y > 0.71) {
        return mix(0.066, 0.068, (y - 0.71) / 0.05);
    }
    if (y > 0.62) {
        return mix(0.052, 0.066, (y - 0.62) / 0.09);
    }
    if (y > 0.52) {
        return mix(0.078, 0.052, (y - 0.52) / 0.10);
    }
    return mix(0.112, 0.078, (y - 0.31) / 0.21);
}

// The figure's silhouette at `q` (units of her height, x right, y up from
// her feet): (distance to the body, distance to the dress); negative
// inside. A woman in a fitted, strapless, knee-length dress, hair to her
// shoulders, walking (`walk`, radians), turning (`side`: 1 facing, ~0.45
// in profile).
fn figure_sd(q0: vec2<f32>, walk: f32, side: f32, pose: f32) -> vec2<f32> {
    let s = sin(walk);
    let bob = 0.006 * abs(cos(walk));
    let q = vec2<f32>(q0.x / side, q0.y - bob);
    let k = 0.012;
    // Legs: hips to knees to ankles, slim and tapering, one lifting as she
    // steps; in profile they swing forward and back.
    let swing = (1.0 - side) * 0.08;
    let lift = 0.02;
    let lk = vec2<f32>(-0.03 + 0.5 * swing * s, 0.18 + lift * max(s, 0.0));
    let rk = vec2<f32>(0.03 - 0.5 * swing * s, 0.18 + lift * max(-s, 0.0));
    let la = vec2<f32>(-0.032 + swing * s, 0.025 + 1.5 * lift * max(s, 0.0));
    let ra = vec2<f32>(0.032 - swing * s, 0.025 + 1.5 * lift * max(-s, 0.0));
    var legs = min(
        min(sd_capsule(q, vec2<f32>(-0.034, 0.36), lk, 0.019), sd_capsule(q, lk, la, 0.013)),
        min(sd_capsule(q, vec2<f32>(0.034, 0.36), rk, 0.019), sd_capsule(q, rk, ra, 0.013)),
    );
    // Head, hair falling to the shoulders, neck.
    var top = sd_ellipse(q, vec2<f32>(0.0, 0.918), vec2<f32>(0.045, 0.058));
    top = smin(top, sd_ellipse(q, vec2<f32>(0.0, 0.885), vec2<f32>(0.056, 0.075)), k);
    top = smin(top, sd_capsule(q, vec2<f32>(0.0, 0.79), vec2<f32>(0.0, 0.85), 0.016), k);
    // Bare shoulders sloping from the neck; arms close to the body, a
    // slight bend at the elbow, swinging as she walks.
    let arm = (0.025 + (1.0 - side) * 0.05) * s;
    var upper = sd_capsule(q, vec2<f32>(-0.012, 0.80), vec2<f32>(-0.085, 0.765), 0.022);
    upper = smin(upper, sd_capsule(q, vec2<f32>(0.012, 0.80), vec2<f32>(0.085, 0.765), 0.022), k);
    // Waiting, her right hand (the viewer's left) on her hip: the elbow
    // out, the hand at the waist.
    let le = mix(vec2<f32>(-0.098 + 0.4 * arm, 0.625), vec2<f32>(-0.165, 0.655), pose);
    let lh = mix(vec2<f32>(-0.092 + arm, 0.49), vec2<f32>(-0.07, 0.585), pose);
    let re = vec2<f32>(0.098 - 0.4 * arm, 0.625);
    upper = smin(upper, sd_capsule(q, vec2<f32>(-0.088, 0.76), le, 0.016), k);
    upper = smin(upper, sd_capsule(q, vec2<f32>(0.088, 0.76), re, 0.016), k);
    upper = min(upper, sd_capsule(q, le, lh, 0.012));
    upper = min(upper, sd_capsule(q, re, vec2<f32>(0.092 - arm, 0.49), 0.012));
    // The dress, its hem swaying, corners rounded.
    let y = q.y;
    let sway = 0.01 * s * clamp((0.55 - y) / 0.24, 0.0, 1.0);
    let dx = abs(q.x - sway) - dress_half_width(clamp(y, 0.31, 0.76));
    let dy = max(0.31 - y, y - 0.76);
    let r = 0.01;
    let dress = (length(max(vec2<f32>(dx, dy) + r, vec2<f32>(0.0))) + min(max(dx, dy) + r, 0.0) - r) * side;
    var body = smin(smin(top, upper, k), legs, k) * side;
    body = smin(body, dress, 0.006);
    return vec2<f32>(body, dress);
}

// The figure as seen along this ray, in front of a surface at depth `t`:
// (green code, red dress, cover 0..1). The dress: a
// fitted, sleeveless red satin cocktail dress, halter neck with a draped
// cowl front, shoulders and upper back bare, ruched at the waist, fitted
// to the knee; made of red glyphs, raining pixels at this distance.
// The hat's height on her, in her heights (her head is about 0.11 wide).
const FIGURE_HAT: f32 = 0.12;

fn figure(d: vec2<f32>, t: f32, px_range: f32) -> vec3<f32> {
    let alpha = u.fig1.x;
    let zf = u.fig0.x;
    if (alpha <= 0.0 || zf >= t) {
        return vec3<f32>(0.0);
    }
    let height = u.fig1.y;
    // Her plane: the ray's point at her depth; feet on the floor.
    let p = d * zf;
    let q = vec2<f32>(p.x - u.fig0.y, CORRIDOR_H - p.y) / height;
    // (Up to 1.2: room for the festive hat above her head.)
    if (abs(q.x) > 0.3 || q.y < -0.05 || q.y > 1.2) {
        return vec3<f32>(0.0);
    }
    var sd: vec2<f32>;
    if (u.fig1.w > 0.5) {
        // The rotoscoped frame: a cell of the atlas (8 × 4 of 96 × 128,
        // x in ±0.375 of her height, y 0..1), distance 0.5 on the outline
        // over a range of 6 cell pixels, inside bright; negated to match
        // the drawn silhouette's convention (negative inside).
        let frame = u32(u.fig1.w - 1.0);
        let cell = vec2<f32>(f32(frame % 8u), f32(frame / 8u));
        let uv = (cell + clamp(vec2<f32>((q.x + 0.375) / 0.75, 1.0 - q.y), vec2<f32>(0.0), vec2<f32>(1.0)))
            / vec2<f32>(8.0, 4.0);
        // Red: her body; green: the dress.
        let d = textureSampleLevel(figure_atlas, samp, uv, 0.0).rg;
        // Cell pixels to her height: 128 px per height, range 6 px.
        sd = -(d - vec2<f32>(0.5)) * 2.0 * 6.0 / 128.0;
    } else {
        // Turning: the drawn silhouette narrows to a profile halfway round.
        let side = mix(1.0, 0.45, sin(3.14159265 * u.fig0.w));
        sd = figure_sd(q, u.fig0.z, side, u.fig1.z);
    }
    // A pixel's size in her units, for a soft, unaliased edge.
    let px = u.cell.x / u.flight0.z / zf / height * 0.05 + 0.002;
    // Filled with code: her own small rain, every cell lit (wave raised),
    // tiny glyphs that at a distance read as fine lines.
    seed = u.seed ^ 0x2545f491u;
    let cells = q * vec2<f32>(40.0, -40.0);
    let c = i32(floor(cells.x));
    let r = i32(floor(cells.y));
    let g = glyph(c, r, u.time);
    let cover = coverage(g.now, cells - floor(cells), max(px_range * 0.4 / zf, 1.0));
    let w = wave(c, r, u.time).wave;
    let light = (0.35 + 0.65 * w) * cover + 0.12;
    if (u.festive.x > 0.5) {
        // The Christmas hat on her head, bobbing with it, made of her code
        // like her dress: its red as bright as the dress's, its fur a pale
        // code only a little brighter than her body, so it stays a detail
        // of her, not the brightest thing on her.
        let k = hat((q - vec2<f32>(u.festive.y, u.festive.z - 0.025)) / FIGURE_HAT, 0.25, px / FIGURE_HAT);
        let fog_hat = min(1.0, 1.6 / zf) * exp(-zf / 14.0);
        // (A base under the glyphs, as the dress's sheen gives it, so the
        // shape reads.)
        hat_red = k.x * (1.2 * light + 0.2) * fog_hat * alpha;
        hat_white = k.y * (0.5 * light + 0.12) * min(2.0 * fog_hat, 1.0) * alpha;
        hat_cover = k.z * alpha * 0.85;
    }
    // Her body ends at the top of her frame (1.05); above it only the hat
    // draws (the atlas lookup clamps, so it would repeat its top row).
    let inside = select(1.0 - smoothstep(-px, px, sd.x), 0.0, q.y > 1.05);
    if (inside <= 0.0) {
        return vec3<f32>(0.0);
    }
    // A faint rim, so she reads against the walls.
    let rim = 0.25 * (1.0 - smoothstep(0.0, 0.008, abs(sd.x)));
    let fog = min(1.0, 1.6 / zf) * exp(-zf / 14.0);
    // Her body glows through the fog more than the walls do: a figure in
    // the distance, faint but whole, like a ghost.
    let v = (light + rim) * min(2.0 * fog, 1.0) * alpha;
    // The dress: the same rain, in red, where the dress field is inside
    // (and only on her: an arm in front cuts it).
    var dress = 0.0;
    if (u.fig1.w > 0.5) {
        dress = (1.0 - smoothstep(-px, px, sd.y)) * inside;
    }
    if (dress <= 0.0) {
        return vec3<f32>(v, 0.0, inside * alpha * 0.85);
    }
    // Satin: glossy, a bright sheen down the front, off the middle, and
    // darker where the cloth turns away at her sides.
    var cloth = 1.0 + 0.6 * exp(-pow((q.x - 0.03) / 0.05, 2.0));
    cloth *= 0.7 + 0.3 * smoothstep(0.0, 0.03, -sd.y);
    // Ruching: diagonal folds around the waist.
    let waist = smoothstep(0.54, 0.58, q.y) * (1.0 - smoothstep(0.66, 0.70, q.y));
    cloth *= 1.0 - 0.45 * waist * (0.5 + 0.5 * sin((q.y + 0.9 * q.x) * 6.2831853 * 26.0));
    if (u.fig0.w < 0.35) {
        // The cowl: soft drapes hanging in curves below the neck.
        let cowl = smoothstep(0.70, 0.74, q.y) * (1.0 - smoothstep(0.80, 0.83, q.y))
            * (1.0 - smoothstep(0.05, 0.08, abs(q.x)));
        cloth *= 1.0 - 0.45 * cowl * (0.5 + 0.5 * cos((q.y - 0.82 + 9.0 * q.x * q.x) * 6.2831853 * 30.0));
    }
    let red = (light * cloth + rim) * fog * alpha;
    return vec3<f32>(v * (1.0 - dress), red * dress, inside * alpha * 0.85);
}

fn corridor(world: vec2<f32>, px_range: f32) -> vec2<f32> {
    let z0 = u.flight0.z;
    let d = (world - u.flight0.xy) / z0;
    let travel = u.time * CORRIDOR_SPEED;
    var t = 1.0e9;
    var wall = true;
    if (abs(d.x) > 1.0e-5) {
        t = CORRIDOR_W / abs(d.x);
    }
    if (abs(d.y) > 1.0e-5 && CORRIDOR_H / abs(d.y) < t) {
        t = CORRIDOR_H / abs(d.y);
        wall = false;
    }
    var v = vec2<f32>(0.0);
    if (t < 60.0) {
        let z = t + travel;
        // One cell at depth 1 as on the flat screen.
        let cw = u.cell.x / z0;
        var a: f32;
        var b: f32;
        var face: u32;
        if (wall) {
            a = z / cw;
            b = d.y * t / cw;
            face = select(101u, 102u, d.x > 0.0);
        } else {
            a = d.x * t / cw;
            b = -z / cw;
            face = select(103u, 104u, d.y > 0.0);
        }
        seed = u.seed ^ mix32(face);
        // Filtering along the corridor, over whichever is longer: what the
        // surface travels in a frame (near the eye many pixels, on a side
        // monitor tens: motion blur, as a camera's shutter would) or what
        // one pixel covers (far away several cells: an average of them, so
        // the pixel does not jump from cell to cell each frame, and its
        // glow with it). Samples: one per 3 px of motion, two per cell a
        // pixel covers, at most eight; spread over the pixel's height too.
        let side = select(CORRIDOR_H, CORRIDOR_W, wall);
        let px_per_z = side * z0 / (t * t * u.inv_scale);
        let motion = CORRIDOR_SPEED * CORRIDOR_SHUTTER;
        let pixel = 1.0 / px_per_z;
        let span = max(motion, pixel);
        let n = clamp(i32(ceil(max(motion * px_per_z / 3.0, 2.0 * pixel / cw))), 1, 8);
        // A pixel's height in cells, across the corridor's direction.
        let across = t * u.inv_scale / (z0 * cw);
        var s = vec2<f32>(0.0);
        for (var i = 0; i < n; i++) {
            let k = (f32(i) + 0.5) / f32(n) - 0.5;
            let zi = z + span * k;
            let j = select(fract(f32(i) * 0.618034) - 0.5, 0.0, n == 1);
            var f = vec2<f32>(a, b);
            if (wall) {
                f = vec2<f32>(zi / cw, b + across * j);
            } else {
                f = vec2<f32>(a + across * j, -zi / cw);
            }
            s += shade(i32(floor(f.x)), i32(floor(f.y)), f - floor(f), u.time,
                max(px_range / t, 1.0));
        }
        s /= f32(n);
        // Cells per pixel here: across the columns ~t, along the corridor
        // ~t²/W (or H): far away many cells share a pixel, and which one it
        // shows changes every frame (the blinking). Fade the code into its
        // average there, like a texture's smaller mip level.
        let per_px = u.inv_scale / u.cell.x;
        let foot = per_px * max(t, t * t / select(CORRIDOR_H, CORRIDOR_W, wall));
        // Some of the code always stays (35 %): the walls still read as
        // code, with a third of the flicker.
        let detail = mix(0.35, 1.0, 1.0 - smoothstep(0.5, 1.5, foot));
        s = mix(vec2<f32>(CORRIDOR_HAZE, 0.0), s, detail);
        var bright = min(1.0, 1.6 / t) * exp(-t / 14.0);
        if (wall) {
            // Door frames: brighter strips at intervals along the walls.
            let k = fract(z / CORRIDOR_FRAME);
            bright *= 1.0 + 1.3 * (1.0 - smoothstep(0.0, 0.05, min(k, 1.0 - k)));
        } else if (d.y < 0.0) {
            // The ceiling is darker.
            bright *= 0.45;
        }
        // The distance is dark, as if the corridor went on for ever (no lit end).
        v = s * bright;
    }
    // The figure, in front of the surface; her dress to the red channel.
    let fig = figure(d, t, px_range);
    v = mix(v, vec2<f32>(fig.x, 0.0), fig.z);
    corridor_red = fig.y;
    if (hat_cover > 0.0) {
        // Her Christmas hat, in front of her and the walls.
        // The corridor's palette ends in green, not white: the fur goes
        // through the heads' colour.
        v = v * (1.0 - hat_cover) + vec2<f32>(0.0, hat_white);
        corridor_red = corridor_red * (1.0 - hat_cover) + hat_red;
    }
    // Sparkles: points of white light in the air, on planes that drift
    // toward the eye; each fades in from the dark far away and out again
    // before it would sweep past the eye. Hashed under the world's seed:
    // the faces and the figure above leave their own in `seed`, which cut
    // a sparkle in two along a corner diagonal or her outline.
    seed = u.seed;
    let fly = travel + u.time * SPARKLE_DRIFT;
    for (var k = 0; k < 8; k++) {
        let zk = (f32(k) + 1.0 - fract(fly / 0.7)) * 0.7;
        if (zk > t || zk < 0.2) {
            continue;
        }
        let q = d * zk;
        if (abs(q.x) > CORRIDOR_W || abs(q.y) > CORRIDOR_H) {
            continue;
        }
        let plane = u32(k) + u32(floor(fly / 0.7));
        let g = q / 0.06;
        let cell = vec2<i32>(floor(g));
        let h = hash(41u, u32(cell.x), u32(cell.y), plane);
        if (unit(h) < 0.05) {
            let centre = vec2<f32>(unit(mix32(h)), unit(mix32(h ^ 0x51u))) * 0.8 + 0.1;
            let r = (g - floor(g) - centre) * 0.06 * z0 / zk;
            let twinkle = 0.6 + 0.4 * sin(u.time * 3.0 + f32(h & 255u));
            let size = 0.22 * u.cell.x / zk;
            let fade = smoothstep(5.6, 4.2, zk) * smoothstep(0.35, 1.0, zk);
            v.y += exp(-dot(r, r) / (size * size)) * twinkle * min(1.0, 1.5 / zk) * fade;
        }
    }
    return v;
}

// The showcase's title (matrix-dreams-core's `title.rs`): "Matrix Dreams" in
// bands, each a plane at its own depth seen from the eye, as the flight's
// layers are; the letters have depth, their sides darker than their faces.
// Under it the subtitle, whole (not cut), moving as the title does.
// The image is a distance field (`tools/make_title_atlas.py`): 2048 px
// wide, 0.5 on the outline over a range of 16 px.
const TITLE_IMAGE_W: f32 = 2048.0;
// The festive hat on the title: the middle of its fur band on the M's
// top-left (the M spans image pixels 45-240 across, 44-217 down), and its
// height, in image pixels.
const TITLE_HAT_AT: vec2<f32> = vec2<f32>(128.0, 50.0);
const TITLE_HAT_SIZE: f32 = 170.0;
const TITLE_RANGE: f32 = 16.0;
const TITLE_BANDS: u32 = 4u;
const TITLE_EXTRUDE: i32 = 6;
// The letters' depth, in z0.
const TITLE_THICK: f32 = 0.035;

// The title at `world`: (light, glow, how much it covers).
fn title(world: vec2<f32>) -> vec3<f32> {
    let z0 = u.flight0.z;
    // The main screen's centre, not the desktop's (on two screens that is
    // the gap between them): the title stands and flies there, before
    // whoever sits at the main screen.
    let eye = u.title1.xy;
    let width = u.title0.w * z0;
    let height = width * u.title0.y;
    let pad = u.title0.z;
    let rows = u.title1.z;
    var out = vec3<f32>(0.0);
    // The title's bands, then the subtitle (k = TITLE_BANDS): the first
    // band's depth, height and fade, no sideways shift.
    for (var k = 0u; k <= TITLE_BANDS; k++) {
        var b = u.title_bands[0];
        var v0 = rows;
        var v1 = 1.0;
        if (k < TITLE_BANDS) {
            b = u.title_bands[k];
            // This band's share of the title's letters.
            v0 = pad + (rows - pad) * f32(k) / f32(TITLE_BANDS);
            v1 = pad + (rows - pad) * f32(k + 1u) / f32(TITLE_BANDS);
        } else {
            b.y = 0.0;
        }
        if (b.w <= 0.0) {
            continue;
        }
        // The face first, then the letters' depth behind it.
        for (var i = 0; i < TITLE_EXTRUDE; i++) {
            let q = b.x + TITLE_THICK * f32(i) / f32(TITLE_EXTRUDE - 1);
            let p = eye + (world - eye) * q;
            let uv = vec2<f32>(
                (p.x - eye.x - b.y * z0) / width + 0.5,
                (p.y - eye.y - b.z * z0) / height + 0.5,
            );
            if (uv.x < 0.0 || uv.x > 1.0 || uv.y < v0 || uv.y >= v1) {
                continue;
            }
            let d = textureSampleLevel(title_atlas, samp, uv, 0.0).r;
            // A screen pixel in the field's units, for a soft edge.
            let aa = max(q * u.inv_scale * TITLE_IMAGE_W / width / (2.0 * TITLE_RANGE), 0.004);
            let cover = smoothstep(0.5 - aa, 0.5 + aa, d) * b.w;
            if (cover <= 0.0) {
                continue;
            }
            let face = i == 0;
            // Green, as the code is: the faces a bright trail's value,
            // the sides darker, and only a little of a head's white glow.
            out.x = max(out.x, cover * select(0.3, 0.72, face));
            if (face) {
                out.y = max(out.y, 0.08 * cover);
            }
            out.z = max(out.z, cover);
            if (face && cover >= 0.99 * b.w) {
                break;
            }
        }
    }
    if (u.festive.x > 0.5 && u.title_bands[0].w > 0.0) {
        // The Christmas hat, on the M's top, riding the title's top band.
        let b = u.title_bands[0];
        let p = eye + (world - eye) * b.x;
        let image = vec2<f32>(TITLE_IMAGE_W, TITLE_IMAGE_W * u.title0.y);
        let ip = vec2<f32>(
            (p.x - eye.x - b.y * z0) / width + 0.5,
            (p.y - eye.y - b.z * z0) / height + 0.5,
        ) * image;
        var hp = (ip - TITLE_HAT_AT) / TITLE_HAT_SIZE;
        hp.y = -hp.y;
        let aa = max(b.x * u.inv_scale * TITLE_IMAGE_W / width / TITLE_HAT_SIZE, 0.004);
        let k = hat(hp, 0.12, aa) * b.w;
        hat_red = k.x;
        hat_white = k.y;
        hat_cover = k.z;
    }
    return out;
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let world = u.origin + pos.xy * u.inv_scale;
    let f = world / u.cell;
    let c = i32(floor(f.x));
    let r = i32(floor(f.y));
    let uv = f - floor(f);
    // Screen pixels per distance-field unit: the cell's size on screen
    // over the cropped glyph's size in the atlas.
    let cell_px = 0.5 * (u.cell.x + u.cell.y) / u.inv_scale;
    let px_range = max(u.px_range * cell_px / (u.atlas_cell_px * (1.0 - u.edge_crop)), 1.0);
    seed = u.seed;
    var v: vec2<f32>;
    var depth_share = 1.0;
    corridor_red = 0.0;
    hat_red = 0.0;
    hat_white = 0.0;
    hat_cover = 0.0;
    if (u.flight1.w > 1.5) {
        v = corridor(world, px_range);
        depth_share = 0.0;
    } else if (u.flight1.w > 0.0) {
        v = flight(world, px_range);
        // The flat depth layer gives way to the real depth.
        depth_share = 1.0 - select(u.flight1.x, tear_behind, u.tear.w > 0.0);
    } else {
        if (u.lift.z > 0.0) {
            v = lifted(world, c, px_range);
        } else {
            let centre = (vec2<f32>(f32(c), f32(r)) + 0.5) * u.cell;
            v = shade_fx(c, r, uv, u.time, px_range, effect(centre));
        }
    }
    var depth = 0.0;
    if (u.depth_scale > 0.0 && depth_share > 0.0) {
        // The depth layer (2–4): another rain behind, of smaller cells,
        // dim. It goes to B; the composite shows it only blurred, out of
        // focus, as the films' far columns are. Its heads are plain glyphs.
        seed = u.seed ^ 0x5bd1e995u;
        let fd = world / (u.cell * u.depth_scale);
        let back = shade(i32(floor(fd.x)), i32(floor(fd.y)), fd - floor(fd), u.time,
            max(px_range * u.depth_scale, 1.0));
        depth = (back.x + back.y) * u.depth_dim * depth_share;
    }
    if (u.title0.x > 0.5) {
        // The title stands in front of the rain and hides it.
        let t = title(world);
        v = v * (1.0 - t.z) + t.xy;
        if (hat_cover > 0.0) {
            // The hat sits in front of the title: red to B (the composite's
            // red path), its fur white through the heads' colour.
            // White through the top of the palette (no glow: 1's rain
            // gives its trail none), so the fur stays crisp.
            v = v * (1.0 - hat_cover) + vec2<f32>(hat_white, 0.0);
            depth = depth * (1.0 - hat_cover) + 0.7 * hat_red;
        }
    }
    // Interference: the rain's own glyphs, again, in a channel of their own
    // (alpha) that the composite shows only blurred and adds on top: bars
    // that show in the characters' glow alone.
    let bars = interference(world) * min(v.x + v.y, 1.0);
    v *= u.fade;
    if (u.flight1.w > 1.5) {
        // The corridor uses B for the figure's dress (no depth layer).
        depth = corridor_red;
    }
    return vec4<f32>(v.x, v.y, depth * u.fade, bars * u.fade);
}
