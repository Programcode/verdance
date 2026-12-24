// What the ground of every body shares: placing vertices, reading a tile's textures and its close-up materials.
// The file after this one says which way is up with `body_up`.

struct Vertex {
    @location(0) pos_height: vec4f,
    @location(1) coarse: vec3f,
    @location(2) grid: vec2u,
};

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) uv: vec2f,
    // Metres above sea level, and how far the tile has turned into its parent.
    @location(2) height_morph: vec2f,
    @location(3) @interpolate(flat) ids: vec4u,
    @location(4) @interpolate(flat) corner_size: vec4f,
    // Metres above the nearest water.
    @location(5) rise: f32,
    // The landmark relative to the eye.
    @location(6) @interpolate(flat) landmark: vec3f,
};

@vertex
fn vs(v: Vertex, tile: Tile) -> Out {
    let p = place(tile, v.pos_height.xyz, v.coarse);
    var out: Out;
    out.clip = frame.view_proj * vec4f(p.pos, 1.0);
    out.pos = p.pos;
    out.uv = vec2f(v.grid) / QUADS;
    let rise = dot(v.coarse - v.pos_height.xyz, body_up(p.pos));
    out.height_morph = vec2f(v.pos_height.w + rise * p.morph, p.morph);
    out.ids = tile.ids;
    let level = mix(mix(tile.levels.x, tile.levels.y, out.uv.x), mix(tile.levels.z, tile.levels.w, out.uv.x), out.uv.y);
    out.rise = out.height_morph.x - level;
    out.corner_size = vec4f(tile.corner_range.xy, tile.offset_size.w, tile.corner_range.w);
    out.landmark = tile.focus.xyz;
    return out;
}

@group(2) @binding(0) var relief_tex: texture_2d<f32>;
@group(2) @binding(1) var cover_tex: texture_2d<f32>;
@group(2) @binding(2) var extra_tex: texture_2d<f32>;
@group(2) @binding(3) var tile_sampler: sampler;
@group(2) @binding(4) var ground_color: texture_2d_array<f32>;
@group(2) @binding(5) var ground_shape: texture_2d_array<f32>;
@group(2) @binding(6) var ground_sampler: sampler;

const ROCK: i32 = 0;
const SOIL: i32 = 1;
const MOSS: i32 = 2;
const LITTER: i32 = 3;
const STONES: i32 = 4;
const SNOW: i32 = 5;
const SAND: i32 = 6;
const CANOPY: i32 = 7;
const ROOTS: i32 = 8;
// 9 floats on water.
const MOON_DUST: i32 = 10;
const CRUST: i32 = 11;
const RUBBLE: i32 = 12;

// How much closer things stand out: metres from lowest to highest point of each material.
fn thickness(material: i32) -> f32 {
    switch material {
        case 0: { return 0.30; }
        case 2: { return 0.07; }
        case 3: { return 0.045; }
        case 4: { return 0.11; }
        case 5: { return 0.10; }
        case 8: { return 0.20; }
        case 10: { return 0.09; }
        case 11: { return 0.035; }
        default: { return 0.0; }
    }
}

// Position in the face's own frame: metres along u, along v, and above sea level.
struct Spot {
    p: vec3f,
    dx: vec3f,
    dy: vec3f,
    // Direction of the ground in the same frame.
    n: vec3f,
    // Towards the eye and the sun, same frame.
    eye: vec3f,
    sun: vec3f,
    // 1 close by, where materials get real depth, to 0.
    close: f32,
};

struct Matter {
    color: vec3f,
    // In the face frame, added to the ground's own direction.
    n: vec3f,
    height: f32,
    rough: f32,
    open: f32,
    // Sun that gets past neighbouring bumps.
    sunny: f32,
};

fn unpack_normal(s: vec4f) -> vec3f {
    let xy = s.xy * 2.0 - 1.0;
    return vec3f(xy, sqrt(max(1.0 - dot(xy, xy), 0.05)));
}

// One material seen from above and, on slopes, from the sides. `period` is metres per repeat.
fn matter(s: Spot, layer: i32, period: f32) -> Matter {
    let k = 1.0 / period;
    var w = pow(abs(s.n), vec3f(5.0));
    w = max(w - 0.03, vec3f(0.0));
    w /= w.x + w.y + w.z;
    var out = Matter(vec3f(0.0), vec3f(0.0), 0.0, 0.0, 0.0, 1.0);
    for (var axis = 0; axis < 3; axis++) {
        let share = w[axis];
        if share <= 0.0 {
            continue;
        }
        var p = s.p.yz;
        var dx = s.dx.yz;
        var dy = s.dy.yz;
        if axis == 1 {
            p = s.p.xz;
            dx = s.dx.xz;
            dy = s.dy.xz;
        } else if axis == 2 {
            p = s.p.xy;
            dx = s.dx.xy;
            dy = s.dy.xy;
            let tall = thickness(layer) * s.close;
            if tall > 0.001 && share > 0.3 {
                let sunk = sink(s, layer, p, k, tall);
                p = sunk.xy;
                out.sunny = sunk.z;
            }
        }
        let c = textureSampleGrad(ground_color, ground_sampler, p * k, layer, dx * k, dy * k);
        let h = textureSampleGrad(ground_shape, ground_sampler, p * k, layer, dx * k, dy * k);
        let t = unpack_normal(h);
        var n = vec3f(t.z * s.n.x, t.xy + s.n.yz);
        if axis == 1 {
            n = vec3f(t.x + s.n.x, t.z * s.n.y, t.y + s.n.z);
        } else if axis == 2 {
            n = vec3f(t.xy + s.n.xy, t.z * s.n.z);
        }
        out.color += c.rgb * share;
        out.height += c.a * share;
        out.rough += h.z * share;
        out.open += h.w * share;
        out.n += n * share;
    }
    out.n = normalize(out.n);
    return out;
}

// Real depth close by: where the line of sight meets the material, and whether the sun reaches it.
fn sink(s: Spot, layer: i32, start: vec2f, k: f32, tall: f32) -> vec3f {
    let dx = s.dx.xy * k;
    let dy = s.dy.xy * k;
    let run = s.eye.xy * s.n.z / max(dot(s.eye, s.n), 0.25) * tall;
    var last = 0.0;
    var low = 0.0;
    for (var i = 0; i < 10; i++) {
        let sunk = 1.0 - textureSampleGrad(ground_color, ground_sampler, (start - run * low) * k, layer, dx, dy).a;
        if sunk <= low {
            // Between the last two steps.
            low = mix(low, max(low - 0.1, 0.0), saturate((low - sunk) / max(low - sunk + last, 1e-3)));
            break;
        }
        last = sunk - low;
        low += 0.1;
    }
    let p = start - run * min(low, 1.0);
    // Then back up towards the sun.
    let top = 1.0 - low;
    let climb = s.sun.xy * s.n.z / max(dot(s.sun, s.n), 0.15) * tall;
    var blocked = 0.0;
    for (var i = 1; i <= 4; i++) {
        let rise = (1.0 - top) * f32(i) * 0.2;
        let there = textureSampleGrad(ground_color, ground_sampler, (p + climb * rise) * k, layer, dx, dy).a;
        blocked = max(blocked, (there - top - rise) * 6.0);
    }
    return vec3f(p, 1.0 - saturate(blocked) * s.close);
}

fn blend_matter(a: Matter, b: Matter, t: f32) -> Matter {
    return Matter(mix(a.color, b.color, t), mix(a.n, b.n, t), mix(a.height, b.height, t), mix(a.rough, b.rough, t), mix(a.open, b.open, t), mix(a.sunny, b.sunny, t));
}

// Lay `b` over `a`: high parts of `b` arrive first, so edges follow the material.
fn cover_share(a: Matter, b: Matter, amount: f32) -> f32 {
    let t = saturate((amount * 1.5 - 0.5 + (b.height - a.height) * 0.6 * (1.0 - abs(amount * 2.0 - 1.0))) * 1.4 + 0.15 * amount);
    return select(t, amount, amount <= 0.0 || amount >= 1.0);
}

// A tile's texture at this pixel, turning into its parent's as the shape does. `cell` is texels per tile.
fn read_tile(atlas: texture_2d<f32>, cell: f32, in: Out) -> vec4f {
    let own = textureSampleLevel(atlas, tile_sampler, atlas_uv(tile_slot(in.ids), in.uv, cell), 0.0);
    let m = in.height_morph.y;
    if m <= 0.0 {
        return own;
    }
    let uv = parent_uv(in.uv, tile_quadrant(in.ids));
    return mix(own, textureSampleLevel(atlas, tile_sampler, atlas_uv(tile_parent(in.ids), uv, cell), 0.0), m);
}

// The face frame follows the ground: u and v along it, then straight up.
struct Lie {
    eu: vec3f,
    ev: vec3f,
    // Direction the ground faces, in planet space.
    ground: vec3f,
};

fn lie_of(in: Out, up: vec3f, slope: vec2f) -> Lie {
    let face = tile_face(in.ids);
    let eu = normalize(face_u(face) - up * dot(face_u(face), up));
    let ev = normalize(face_v(face) - up * dot(face_v(face), up));
    let skew = dot(eu, ev);
    let gradient = ((slope.x - skew * slope.y) * eu + (slope.y - skew * slope.x) * ev) / (1.0 - skew * skew);
    return Lie(eu, ev, normalize(up - gradient));
}

fn spot_of(in: Out, up: vec3f, v: vec3f, lie: Lie) -> Spot {
    var s: Spot;
    s.p = vec3f(in.corner_size.xy + in.uv * in.corner_size.z, in.height_morph.x);
    s.dx = dpdx(s.p);
    s.dy = dpdy(s.p);
    s.n = normalize(vec3f(dot(lie.ground, lie.eu), dot(lie.ground, lie.ev), dot(lie.ground, up)));
    s.eye = vec3f(dot(v, lie.eu), dot(v, lie.ev), dot(v, up));
    s.sun = vec3f(dot(frame.sun_dir, lie.eu), dot(frame.sun_dir, lie.ev), dot(frame.sun_dir, up));
    s.close = 1.0 - smoothstep(9.0, 22.0, length(in.pos));
    return s;
}
