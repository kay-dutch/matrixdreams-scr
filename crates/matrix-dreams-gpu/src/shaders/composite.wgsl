// The palette pass: rain plus bloom (added *before* the palette, so the
// glow takes the palette's green), R through the palette, G through the
// head colour, a little dither against banding.

struct Post {
    head: vec3<f32>,
    head_intensity: f32,
    strength: f32,
    dither: f32,
    time: f32,
    head_glow: f32,
    trail_glow: f32,
    soften: f32,             // CRT: share of the blurred image in the picture
    red: f32,                // 1: B is the figure's red dress, not the depth layer
    levels: f32,             // bloom levels computed this frame (3 or 5); the rest are left out
    wipe: vec4<f32>,         // a look raining in over another: progress 0..1 (< 0: none), column width, cell height (px), seed
    wipe2: vec4<f32>,        // the screen on the desk: x, y from the desk's top, the desk's height (px), -
    wave: vec4<f32>,         // the title's ripple: band centre y (px from the desk's top), shift, wave length, band half height (px); shift 0: none
};

fn wipe_hash(x: u32) -> f32 {
    var h = x * 0x9e3779b9u;
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var rain: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;
@group(0) @binding(3) var bloom0: texture_2d<f32>;
@group(0) @binding(4) var bloom1: texture_2d<f32>;
@group(0) @binding(5) var bloom2: texture_2d<f32>;
@group(0) @binding(6) var bloom3: texture_2d<f32>;
@group(0) @binding(7) var bloom4: texture_2d<f32>;
@group(0) @binding(8) var lut: texture_2d<f32>;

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

fn noise(p: vec2<f32>, t: f32) -> f32 {
    var x = bitcast<u32>(p.x) * 0x9e3779b9u ^ bitcast<u32>(p.y) * 0x85ebca6bu ^ bitcast<u32>(t);
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return f32(x >> 8u) * (1.0 / 16777216.0);
}

// A bloom level at `uv`, blurred down: the level holds its blur across
// (`bloom.wgsl`), and the 3-tap blur down is done here, at the level's own
// texel spacing; the same as a pass of its own, up to rounding and the
// outermost half texel.
fn level(t: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let o = vec2<f32>(0.0, 1.0 / f32(textureDimensions(t).y));
    return textureSampleLevel(t, lin, uv, 0.0) * 0.442
        + (textureSampleLevel(t, lin, uv + o, 0.0)
            + textureSampleLevel(t, lin, uv - o, 0.0)) * 0.279;
}

@fragment
fn fs_composite(i: Out) -> @location(0) vec4<f32> {
    // The title's ripple, as through 1's opening logos: inside a soft band
    // rising through the desk the picture bends sideways in waves, and a
    // faint light runs along the band.
    var at = i.pos.xy;
    var uv = i.uv;
    var streak = 0.0;
    if (post.wave.y > 0.0) {
        let y = i.pos.y + post.wipe2.y;
        let k = (y - post.wave.x) / post.wave.w;
        let band = exp(-k * k);
        let dx = post.wave.y * band * sin(6.2831853 * y / post.wave.z - 2.5 * post.time);
        let size = vec2<f32>(textureDimensions(rain));
        at.x = clamp(at.x + dx, 0.0, size.x - 1.0);
        uv.x += dx / size.x;
        streak = band;
    }
    var primary = textureLoad(rain, vec2<i32>(at), 0);
    // Each level read once; the widest two only when computed this frame.
    let b0 = level(bloom0, uv);
    let b1 = level(bloom1, uv);
    let b2 = level(bloom2, uv);
    var b3 = vec4<f32>(0.0);
    var b4 = vec4<f32>(0.0);
    if (post.levels > 3.5) {
        b3 = level(bloom3, uv);
    }
    if (post.levels > 4.5) {
        b4 = level(bloom4, uv);
    }
    if (post.soften > 0.0) {
        // A CRT's soft focus: the bloom's first two levels are blurred,
        // brightness-preserving copies of the picture.
        primary = mix(primary, 0.5 * (b0 + b1), post.soften);
    }
    let bloom = b0 * 0.96549 + b1 * 0.92832 + b2 * 0.88790 + b3 * 0.84343 + b4 * 0.79370;
    // Only heads glow in the films: the trail's bloom is scaled by
    // `trail_glow` (0 in our presets, 1 in Rezmason's).
    var b = primary + bloom * post.strength * vec4<f32>(post.trail_glow, 1.0, 1.0, 1.0);
    // The depth layer (B), out of focus: its first two blurred levels,
    // under the near rain, through the palette.
    let far = 0.5 * (b0.b + b1.b);
    var red = 0.0;
    if (post.red > 0.0) {
        // The corridor's figure: her dress (B) in red, with its own glow.
        red = primary.b + 0.8 * bloom.b * post.strength;
    } else {
        b.r = max(b.r, far);
    }
    // Interference (A): a wide blur of the glyphs inside the bars, added:
    // the characters there glow, nothing else changes.
    let glow = b1.a + b2.a;
    b.r += 1.6 * glow;
    b.r += 0.08 * streak;
    var alpha = 1.0;
    if (post.wipe.x >= 0.0) {
        // The showcase's change (and the start, and the rain renewing):
        // the new look rains down over the old one, column by column, each
        // column's front starting at its own moment and falling from the
        // desk's top to its bottom, led by a head: the new look's own glyph
        // at the front, drawn as a head (G, below), as a drop leads with a
        // bright glyph. Above the front the new look, below it still the
        // old; only the head's glyph, not its black, covers the old.
        let x = i.pos.x + post.wipe2.x;
        let y = i.pos.y + post.wipe2.y;
        let cell = post.wipe.z;
        let c = u32(max(floor(x / post.wipe.y), 0.0));
        let delay = 0.5 * wipe_hash(c ^ u32(post.wipe.w));
        let p = clamp((post.wipe.x - delay) / 0.5, 0.0, 1.0);
        let front = p * (post.wipe2.z + 6.0 * cell) - 3.0 * cell;
        alpha = 1.0 - smoothstep(front - 1.5 * cell, front, y);
        let d = (y - front) / cell;
        let lead = exp(-d * d) * step(1.0e-4, p) * (1.0 - step(0.9999, p));
        // The glyph's own shape (its brightness before the palette).
        let glyph = clamp(max(primary.r, primary.g) * 2.5, 0.0, 1.0);
        b.g = max(b.g, glyph * lead);
        // Its halo, as a head's: the glyph's blur through the palette.
        b.r = max(b.r, min(b.r + 0.6 * lead * clamp(b0.r + b0.g, 0.0, 1.0), 0.6));
        alpha = max(alpha, lead * glyph);
    }
    // Heads carry a larger halo, green like the film's: their extra bloom
    // goes through the palette, so the white core keeps its shape.
    // Capped at the trail's level (0.6): the halo stays green and never
    // swells the core.
    let halo = bloom.g * post.strength * (post.head_glow - 1.0);
    b.r = max(b.r, min(b.r + halo, 0.6));
    b -= noise(i.pos.xy, post.time) * post.dither / 3.0;
    let n = f32(textureDimensions(lut).x);
    let v = clamp(b.r, 0.0, 1.0) * (n - 1.0) / n + 0.5 / n;
    let base = textureSampleLevel(lut, lin, vec2<f32>(v, 0.5), 0.0).rgb;
    let head = min(post.head * post.head_intensity * max(b.g, 0.0), vec3<f32>(1.0));
    // The dress's satin: a rich, deep crimson with
    // warm scarlet undertones, burgundy in the shadows of the folds, bright
    // ruby red in the highlights; saturated, neither cherry pink nor orange.
    let k = red * 2.8;
    var dress = mix(vec3<f32>(0.0), vec3<f32>(0.42, 0.0, 0.09), clamp(k / 0.35, 0.0, 1.0));
    dress = mix(dress, vec3<f32>(0.78, 0.05, 0.16), clamp((k - 0.35) / 0.45, 0.0, 1.0));
    dress = mix(dress, vec3<f32>(1.0, 0.2, 0.25), clamp((k - 0.8) / 0.6, 0.0, 1.0));
    var colour = base + head + dress;
    return vec4<f32>(min(colour, vec3<f32>(1.0)), alpha);
}
