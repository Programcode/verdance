// Where cloud is. Shared by the view march and the shadow map.

struct CloudField {
    // w: half width of the fine weather map, metres
    site: vec4f,
    east: vec4f,
    north: vec4f,
    // xyz: the eye inside each noise tile, 0..1. w: tiles per metre
    big: vec4f,
    broad: vec4f,
    fine: vec4f,
    near: vec4f,
    // Steps along the view, steps to the sun, screen pixels per cloud pixel, cloud pixels per traced pixel
    steps: vec4u,
    // Which of those pixels is traced this frame. z: 1 when last frame can be reused. w: size of a cloud pixel in radians
    pick: vec4f,
    // xy: how far this frame's cloud pixels are shifted, so that averaged stills lose their grid
    shift: vec4f,
    // The way high cloud is drawn out, and the eye inside its stretched noise
    wind: vec4f,
    high: vec4f,
    // x: how much of the picture is the far layer, 0 marched to 1 far. y: how much to fray the globe map
    far_away: vec4f,
    // The great storm's own map, like the first three.
    storm: vec4f,
    storm_east: vec4f,
    storm_north: vec4f,
};
@group(1) @binding(0) var<uniform> field: CloudField;
@group(1) @binding(1) var weather_globe: texture_cube<f32>;
@group(1) @binding(2) var weather_site: texture_2d<f32>;
@group(1) @binding(3) var big_noise: texture_3d<f32>;
// 4 to 6 belong to clouds_shadow_map.wgsl.
@group(1) @binding(7) var fine_noise: texture_3d<f32>;
@group(1) @binding(8) var tiled: sampler;
@group(1) @binding(9) var smooth_edge: sampler;
@group(1) @binding(10) var weather_storm: texture_2d<f32>;

const CLOUD_BASE: f32 = 1450.0;
const CLOUD_TOP: f32 = 12600.0;
const HIGH_CLOUD: f32 = 13600.0;
// Light lost per metre in the thickest cloud.
const THICKNESS: f32 = 0.045;

// 1 below `lo`, 0 above `hi`. smoothstep with swapped edges is undefined on some graphics cards.
fn falling(lo: f32, hi: f32, x: f32) -> f32 {
    return 1.0 - smoothstep(lo, hi, x);
}

// Metres above sea level, without losing small numbers against the planet's size.
fn height_at(p: vec3f) -> f32 {
    let u = dot(p, p) - 2.0 * dot(p, frame.planet_center);
    let r = frame.planet_radius + frame.eye_height;
    return frame.eye_height + u / (length(p - frame.planet_center) + r);
}

// Distances where a ray from the eye crosses the sphere at `height`. x > y when it misses.
fn cross_height(ray: vec3f, height: f32) -> vec2f {
    let r = frame.planet_radius + frame.eye_height;
    let b = dot(ray, frame.eye_up) * r;
    let c = (frame.eye_height - height) * (2.0 * frame.planet_radius + frame.eye_height + height);
    let disc = b * b - c;
    if disc < 0.0 { return vec2f(1.0, -1.0); }
    let q = -(b + select(-1.0, 1.0, b >= 0.0) * sqrt(disc));
    let other = select(c / q, 0.0, q == 0.0);
    return vec2f(min(q, other), max(q, other));
}

// Nearly a sine, one wave from 0 to 1, for far less work.
fn wave(x: vec3f) -> vec3f {
    let f = fract(x) * 2.0 - 1.0;
    return 4.0 * f * (abs(f) - 1.0);
}

// The map has no height, so read straight it gives every cloud upright sides. Leaning the lookup
// this way and that on the way up makes them swell and draw in.
fn bulge(p: vec3f) -> vec3f {
    // Whole waves in each tile of the noise, so that nothing shows where it repeats.
    let at = field.big.xyz + p * field.big.w;
    return wave(at.yzx * 3.0 + wave(at.zxy * 2.0) * 0.16) * 600.0 + wave(at.zxy * 7.0 + at.xyz * 2.0) * 220.0;
}

// Metres covered by one texel of the weather maps.
const GLOBE_TEXEL: f32 = 9770.0;
const SITE_TEXEL: f32 = 547.0;
const STORM_TEXEL: f32 = 645.0;

// How much the last look at the weather was at the great storm's own map.
var<private> stormy: f32 = 0.0;

var<private> frayed: f32 = 0.0;
var<private> frayed_at: vec3f = vec3f(1e12);

// `blur` is the size of the smallest thing worth seeing, in metres.
fn weather_at(p: vec3f, blur: f32) -> vec4f {
    let dir = up_at(p + bulge(p));
    var near = vec4f(0.0);
    var outside = 1.0;
    stormy = 0.0;
    if dot(dir, field.site.xyz) > 0.9 {
        let at = vec2f(dot(dir, field.east.xyz), dot(dir, field.north.xyz)) * frame.planet_radius / field.site.w;
        let edge = max(abs(at.x), abs(at.y));
        if edge < 0.97 {
            near = textureSampleLevel(weather_site, smooth_edge, at * 0.5 + 0.5, max(log2(blur * 0.6 / SITE_TEXEL), 0.0));
            outside = smoothstep(0.8, 0.97, edge);
            if outside <= 0.0 { return near; }
        }
    } else if dot(dir, field.storm.xyz) > 0.998 {
        let at = vec2f(dot(dir, field.storm_east.xyz), dot(dir, field.storm_north.xyz)) * frame.planet_radius / field.storm.w;
        let edge = max(abs(at.x), abs(at.y));
        if edge < 0.97 {
            near = textureSampleLevel(weather_storm, smooth_edge, at * 0.5 + 0.5, max(log2(blur * 0.6 / STORM_TEXEL), 0.0));
            outside = smoothstep(0.8, 0.97, edge);
            stormy = 1.0 - outside;
            if outside <= 0.0 { return near; }
        }
    }
    var far = textureSampleLevel(weather_globe, smooth_edge, dir, max(log2(blur * 0.6 / GLOBE_TEXEL), 0.0));
    // The globe's map is coarse. Where the eye could tell from high up, fray its edges with finer noise.
    let finer = field.far_away.y * falling(0.35, 1.1, blur / GLOBE_TEXEL) * smoothstep(0.05, 0.3, far.r);
    if finer > 0.0 && far.r < 0.9 {
        // Broad noise: the next few steps along the ray can use the same look at it.
        if distance(p, frayed_at) > 4000.0 {
            let lod = max(log2(blur * field.broad.w * 128.0) - 1.0, 0.0);
            let n = textureSampleLevel(big_noise, tiled, field.broad.xyz + p.zxy * field.broad.w, lod) - 0.5;
            frayed = n.r + n.g + n.a;
            frayed_at = p;
        }
        far.r += frayed * 0.3 * finer * falling(0.7, 0.9, far.r);
    }
    return mix(near, far, outside);
}

// Share of the sky a cover hides from far away.
fn hidden_by(cover: f32) -> f32 {
    return smoothstep(0.0, 1.0, (cover - 0.2) / 0.68);
}

struct Layer { base: f32, top: f32 };

fn layer_of(w: vec4f) -> Layer {
    let base = CLOUD_BASE + 250.0 * w.a;
    let heaped = smoothstep(0.1, 0.65, w.g);
    let tower = smoothstep(0.62, 1.0, w.g);
    // The great storm hangs in rags underneath.
    return Layer(base + stormy * 900.0 * w.a, base + mix(550.0, 2500.0, heaped) + tower * 4600.0 + smoothstep(0.86, 1.0, w.g) * 3600.0);
}

// Cover at a height: flat below, rounding off towards the top. 0 means certainly empty.
fn envelope(w: vec4f, h: f32) -> f32 {
    let l = layer_of(w);
    let y = (h - l.base) / (l.top - l.base);
    if y <= 0.0 || y >= 1.0 || w.r < 0.02 { return 0.0; }
    let foot = smoothstep(0.0, 0.09, y);
    let crown = sqrt(1.0 - y * y);
    return w.r * foot * mix(crown, 1.0, 0.25 * (1.0 - y));
}

// How steeply the current ray crosses the layer, 1 straight down.
var<private> steepness: f32 = 1.0;

// Thin and thick places inside the last cloud looked at, felt when flying through.
var<private> pocket: f32 = 1.0;

// How far the last cloud looked at has blurred into its neighbours: 0 single clouds, 1 an even layer.
var<private> merged: f32 = 0.0;

// Density 0..1. `y` is the height within the layer and `blur` the size of the smallest thing
// worth seeing, in metres. Without `detail` the edges get their average shape.
fn density(p: vec3f, w: vec4f, cover: f32, y: f32, blur: f32, detail: bool) -> f32 {
    let lod = log2(max(blur, 1.0) * field.big.w * 128.0);
    let a = textureSampleLevel(big_noise, tiled, field.big.xyz + p * field.big.w, max(lod, 0.0));
    let turned = vec3f(p.y, p.z, p.x);
    let b = textureSampleLevel(big_noise, tiled, field.broad.xyz + turned * field.broad.w, max(lod - 2.0, 0.0));
    var n = clamp(a.r * 0.55 + b.r * 0.45 + (a.g - 0.5) * 0.12, 0.0, 1.0);
    // Sheets are gentler than heaps.
    n = mix(0.5 + (n - 0.5) * 0.55, n, smoothstep(0.15, 0.55, w.g));
    pocket = mix(0.15, 1.0, smoothstep(0.25, 0.75, a.b * 0.6 + b.b * 0.4));
    var d = clamp((n - (1.0 - cover)) / max(cover, 0.05) * 1.6, 0.0, 1.0);
    if d > 0.0 {
        if detail { d = carve(d, p, w, y, blur); } else { d = clamp(d * 1.15 - 0.15, 0.0, 1.0); }
    }
    // Too far to see single clouds: turn them into a layer that hides as much sky as they do.
    // Patches of sky change over at their own distance, so the change has no edge.
    merged = smoothstep(0.0, 3.6, log2(max(blur, 1.0) / 320.0) + (b.b - 0.5) * 2.4 + (w.a - 0.5) * 1.2);
    if merged <= 0.0 { return d; }
    let layer = clamp((cover - 0.2) / 0.68 + (n - 0.5) * 0.8, 0.0, 1.0);
    let column = THICKNESS * 1100.0;
    let hidden = mix(1.0 - exp(-d * column), layer * layer * (3.0 - 2.0 * layer) * 0.985, merged);
    let even = -log(1.0 - min(hidden, 0.9999)) / column * mix(1.0, steepness, merged);
    return mix(d, even, smoothstep(0.0, 0.3, merged));
}

// Carve the edges with finer and finer billows as the eye gets closer.
fn carve(d: f32, p: vec3f, w: vec4f, y: f32, blur: f32) -> f32 {
    let lod = log2(max(blur, 0.5) * field.fine.w * 64.0);
    var bite = 0.42;
    if lod < 4.5 {
        let f = textureSampleLevel(fine_noise, tiled, field.fine.xyz + p * field.fine.w, max(lod, 0.0));
        // Strands underneath, billows on top.
        bite = mix(mix(f.g * 0.8, 1.0 - f.r, clamp(y * 3.0, 0.0, 1.0)), bite, smoothstep(3.0, 4.5, lod));
        let near_lod = log2(max(blur, 0.05) * field.near.w * 64.0);
        if near_lod < 3.0 {
            let g = textureSampleLevel(fine_noise, tiled, field.near.xyz + p.zxy * field.near.w, max(near_lod, 0.0));
            bite = mix(bite, bite * 0.6 + (1.0 - g.b) * 0.4, falling(1.0, 3.0, near_lod));
        }
    }
    let depth = bite * mix(0.4, 0.75, w.a) * (1.0 - d * 0.7);
    return clamp((d - depth) / (1.0 - depth), 0.0, 1.0) * pocket;
}

const SHADED_SIDES: f32 = 1.2;

fn cloud_lobe(mu: f32, g: f32) -> f32 {
    let k = 1.0 + g * g - 2.0 * g * mu;
    return (1.0 - g * g) / (12.566 * k * sqrt(k));
}

// Sunlight scattered towards the eye after crossing `depth` of cloud. Each round
// stands for light bounced more often: dimmer, deeper-reaching, less directional.
fn scattered(depth: f32, mu: f32) -> f32 {
    var sum = 0.0;
    var gain = 1.0;
    var reach = 1.0;
    var g = 1.0;
    for (var i = 0; i < 4; i++) {
        let phase = mix(cloud_lobe(mu, -0.18 * g), cloud_lobe(mu, 0.8 * g), 0.62);
        sum += gain * phase * exp(-depth * reach);
        gain *= 0.8;
        reach *= 0.32;
        g *= 0.45;
    }
    return sum;
}
