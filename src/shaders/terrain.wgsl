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
};

@vertex
fn vs(v: Vertex, tile: Tile) -> Out {
    let p = place(tile, v.pos_height.xyz, v.coarse);
    var out: Out;
    out.clip = frame.view_proj * vec4f(p.pos, 1.0);
    out.pos = p.pos;
    out.uv = vec2f(v.grid) / QUADS;
    let rise = dot(v.coarse - v.pos_height.xyz, up_at(p.pos));
    out.height_morph = vec2f(v.pos_height.w + rise * p.morph, p.morph);
    out.ids = tile.ids;
    out.corner_size = vec4f(tile.corner_range.xy, tile.offset_size.w, tile.corner_range.w);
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

// How much closer things stand out: metres from lowest to highest point of each material.
var<private> thickness: array<f32, 9> = array(0.30, 0.0, 0.07, 0.045, 0.11, 0.10, 0.02, 0.0, 0.20);

// Where drawn trees give way to painted forest. The forest thins its trees out from 5600 to 9000 m.
const CANOPY_NEAR: f32 = 3600.0;
const CANOPY_FAR: f32 = 6200.0;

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
    var color = vec4f(0.0);
    var shape = vec2f(0.0);
    var n = vec3f(0.0);
    var sunny = 1.0;
    if w.z > 0.0 {
        var p = s.p.xy;
        let tall = thickness[layer] * s.close;
        if tall > 0.001 && w.z > 0.3 {
            // Walk down the line of sight until it meets the material.
            let run = s.eye.xy * s.n.z / max(dot(s.eye, s.n), 0.25) * tall;
            var last = 0.0;
            var low = 0.0;
            for (var i = 0; i < 10; i++) {
                let sunk = 1.0 - textureSampleGrad(ground_color, ground_sampler, (p - run * low) * k, layer, s.dx.xy * k, s.dy.xy * k).a;
                if sunk <= low {
                    // Between the last two steps.
                    low = mix(low, max(low - 0.1, 0.0), saturate((low - sunk) / max(low - sunk + last, 1e-3)));
                    break;
                }
                last = sunk - low;
                low += 0.1;
            }
            p -= run * min(low, 1.0);
            // Then back up towards the sun.
            let top = 1.0 - low;
            let climb = s.sun.xy * s.n.z / max(dot(s.sun, s.n), 0.15) * tall;
            var blocked = 0.0;
            for (var i = 1; i <= 4; i++) {
                let up = (1.0 - top) * f32(i) * 0.2;
                let there = textureSampleGrad(ground_color, ground_sampler, (p + climb * up) * k, layer, s.dx.xy * k, s.dy.xy * k).a;
                blocked = max(blocked, (there - top - up) * 6.0);
            }
            sunny = 1.0 - saturate(blocked) * s.close;
        }
        let c = textureSampleGrad(ground_color, ground_sampler, p * k, layer, s.dx.xy * k, s.dy.xy * k);
        let h = textureSampleGrad(ground_shape, ground_sampler, p * k, layer, s.dx.xy * k, s.dy.xy * k);
        let t = unpack_normal(h);
        color += c * w.z;
        shape += h.zw * w.z;
        n += vec3f(t.xy + s.n.xy, t.z * s.n.z) * w.z;
    }
    if w.x > 0.0 {
        let c = textureSampleGrad(ground_color, ground_sampler, s.p.yz * k, layer, s.dx.yz * k, s.dy.yz * k);
        let h = textureSampleGrad(ground_shape, ground_sampler, s.p.yz * k, layer, s.dx.yz * k, s.dy.yz * k);
        let t = unpack_normal(h);
        color += c * w.x;
        shape += h.zw * w.x;
        n += vec3f(t.z * s.n.x, t.xy + s.n.yz) * w.x;
    }
    if w.y > 0.0 {
        let c = textureSampleGrad(ground_color, ground_sampler, s.p.xz * k, layer, s.dx.xz * k, s.dy.xz * k);
        let h = textureSampleGrad(ground_shape, ground_sampler, s.p.xz * k, layer, s.dx.xz * k, s.dy.xz * k);
        let t = unpack_normal(h);
        color += c * w.y;
        shape += h.zw * w.y;
        n += vec3f(t.x + s.n.x, t.z * s.n.y, t.y + s.n.z) * w.y;
    }
    return Matter(color.rgb, normalize(n), color.a, shape.x, shape.y, sunny);
}

fn blend_matter(a: Matter, b: Matter, t: f32) -> Matter {
    return Matter(mix(a.color, b.color, t), mix(a.n, b.n, t), mix(a.height, b.height, t), mix(a.rough, b.rough, t), mix(a.open, b.open, t), mix(a.sunny, b.sunny, t));
}

// Lay `b` over `a`: high parts of `b` arrive first, so edges follow the material.
fn cover_with(a: Matter, b: Matter, amount: f32) -> Matter {
    let t = saturate((amount * 1.5 - 0.5 + (b.height - a.height) * 0.6 * (1.0 - abs(amount * 2.0 - 1.0))) * 1.4 + 0.15 * amount);
    return blend_matter(a, b, select(t, amount, amount <= 0.0 || amount >= 1.0));
}

// Rock keeps structure at every distance by fading between ever larger copies of itself.
fn rock_matter(s: Spot, dist: f32) -> Matter {
    let octave = clamp(log2(dist / 11.0) * 0.5, -1.0, 4.999);
    let period = 4.0 * exp2(2.0 * floor(octave));
    let near = matter(s, ROCK, period);
    // The larger copy is always there, turned a quarter, so neither shows its repeats.
    let turned = Spot(s.p.yxz, s.dx.yxz, s.dy.yxz, s.n.yxz, s.eye.yxz, s.sun.yxz, 0.0);
    var wide = matter(turned, ROCK, min(period * 4.0, 4096.0));
    wide.n = wide.n.yxz;
    var out = blend_matter(near, wide, 0.3 + 0.7 * smoothstep(0.3, 1.0, fract(octave)));
    // The first copy fades in as it is born, so moving through the sizes never jumps.
    out.n = normalize(mix(out.n, s.n, saturate(octave * 0.12)));
    return out;
}

// How far beds of rock stand out at a height, metres, and how hard they are, 0..1.
fn strata(bed: f32, grain: f32) -> vec2f {
    var out = vec2f(0.0);
    var sizes = array(vec3f(52.0, 11.0, 0.40), vec3f(15.0, 3.6, 0.30), vec3f(4.3, 1.2, 0.18), vec3f(1.1, 0.30, 0.12));
    for (var i = 0; i < 4; i++) {
        let size = sizes[i].x;
        let seen = 1.0 - smoothstep(size * 0.12, size * 0.4, grain);
        // Squared off, so ledges have an edge.
        let n = smoothstep(0.32, 0.68, wide_noise(vec2f(bed + 9000.0, f32(i) * 17.0 + 0.5), size));
        out += vec2f(n * sizes[i].y, mix(0.5, n, seen) * sizes[i].z) * vec2f(seen, 1.0);
    }
    return out;
}

// Upright cracks through each bed, staggered from one bed to the next.
fn joints(s: Spot, bed: f32, grain: f32) -> f32 {
    let layer = floor(bed / 7.0);
    let shift = hash12(vec2f(layer + 500.0, 3.0));
    let across = fract((select(s.p.x, s.p.y, abs(s.n.x) > abs(s.n.y)) / (6.0 + 9.0 * shift)) + shift * 7.0);
    let gap = min(across, 1.0 - across) * 10.0;
    let level = fract(bed / 7.0);
    let seam = min(level, 1.0 - level) * 7.0;
    let line = 1.0 - smoothstep(0.05, 0.35 + grain, min(gap, seam));
    return line * (1.0 - smoothstep(0.8, 3.0, grain)) * smoothstep(0.35, 0.6, hash12(vec2f(layer, 71.0)) + 0.2);
}

// Soft blotches, 0..1, repeating every `period` metres.
fn blotches(s: Spot, period: f32) -> f32 {
    let k = 1.0 / period;
    return textureSampleGrad(ground_color, ground_sampler, s.p.xy * k, SNOW, s.dx.xy * k, s.dy.xy * k).a;
}

fn specular(n: vec3f, v: vec3f, l: vec3f, rough: f32, f0: f32) -> f32 {
    let h = normalize(v + l);
    let a = max(rough * rough, 0.02);
    let nh = saturate(dot(n, h));
    let nv = max(dot(n, v), 0.05);
    let nl = saturate(dot(n, l));
    let d = nh * nh * (a * a - 1.0) + 1.0;
    let k = a * 0.5;
    let g = 0.25 / ((nv * (1.0 - k) + k) * (nl * (1.0 - k) + k));
    let f = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(v, h)), 5.0);
    return a * a / (3.14159 * d * d) * g * f * nl;
}

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let dist = length(in.pos);
    let v = -in.pos / dist;
    let up = up_at(in.pos);
    let m = in.height_morph.y;

    var slope = textureSampleLevel(relief_tex, tile_sampler, atlas_uv(in.ids.x, in.uv, 129.0), 0.0).xy;
    var cover = textureSampleLevel(cover_tex, tile_sampler, atlas_uv(in.ids.x, in.uv, 65.0), 0.0);
    var extra = textureSampleLevel(extra_tex, tile_sampler, atlas_uv(in.ids.x, in.uv, 65.0), 0.0);
    // How finely this tile can show a river's edge, metres.
    var soft = in.corner_size.w;
    if m > 0.0 {
        let uv = parent_uv(in.uv, tile_quadrant(in.ids));
        let above = tile_parent(in.ids);
        slope = mix(slope, textureSampleLevel(relief_tex, tile_sampler, atlas_uv(above, uv, 129.0), 0.0).xy, m);
        cover = mix(cover, textureSampleLevel(cover_tex, tile_sampler, atlas_uv(above, uv, 65.0), 0.0), m);
        extra = mix(extra, textureSampleLevel(extra_tex, tile_sampler, atlas_uv(above, uv, 65.0), 0.0), m);
        soft *= 1.0 + m;
    }

    // The face frame follows the ground: u and v along it, w straight up.
    let face = tile_face(in.ids);
    let eu = normalize(face_u(face) - up * dot(face_u(face), up));
    let ev = normalize(face_v(face) - up * dot(face_v(face), up));
    let skew = dot(eu, ev);
    let gradient = ((slope.x - skew * slope.y) * eu + (slope.y - skew * slope.x) * ev) / (1.0 - skew * skew);
    let ground = normalize(up - gradient);

    var s: Spot;
    s.p = vec3f(in.corner_size.xy + in.uv * in.corner_size.z, in.height_morph.x);
    s.dx = dpdx(s.p);
    s.dy = dpdy(s.p);
    s.n = normalize(vec3f(dot(ground, eu), dot(ground, ev), dot(ground, up)));

    s.eye = vec3f(dot(v, eu), dot(v, ev), dot(v, up));
    s.sun = vec3f(dot(frame.sun_dir, eu), dot(frame.sun_dir, ev), dot(frame.sun_dir, up));
    s.close = 1.0 - smoothstep(9.0, 22.0, dist);

    let moisture = extra.x;
    let hollow = (extra.y - 0.5) * 2.0;
    let d = extra.z * 2.0 - 1.0;
    // Metres of water above the ground. Negative is dry.
    let depth = d * abs(d) * 2000.0;
    let e = extra.w * 2.0 - 1.0;
    // Metres to the river's edge, negative in the water.
    let edge = e * abs(e) * 1000.0;
    let steep = 1.0 - s.n.z;

    let patchy = blotches(s, 16.0);
    let whole = (vec2f(in.ids.zw) + in.uv) * in.corner_size.z;
    let footprint = max(length(s.dx), length(s.dy));
    let land = country(whole, footprint);
    let broad = saturate(mix(blotches(s, 256.0), land, 0.65) * 1.5 - 0.25);
    let uneven = patchy * 0.5 + broad * 0.5 - 0.5;

    let forest = cover.w;
    // A second, finer pattern breaks up the first.
    let small = blotches(s, 4.0) * 0.6 + patchy * 0.4;
    let shore = max(1.0 - smoothstep(0.2, 1.6, -depth + uneven * 1.2), 1.0 - smoothstep(1.0, 9.0, edge + uneven * 9.0));
    let bank = shore * smoothstep(0.30, 0.55, small + shore * 0.35);
    let seep = 1.0 - smoothstep(2.0, 16.0, edge + uneven * 12.0);
    let wet = saturate(max(max(1.0 - smoothstep(0.0, 0.7, -depth + uneven * 0.4), seep), (moisture - 0.45) * 2.4 * (1.15 - small) + hollow * 0.5));

    // From the ground up: mud, what falls and grows on it, then stones, sand, rock and snow.
    var g = matter(s, SOIL, 2.0);
    let damp = smoothstep(0.35, 0.65, moisture);
    let shed = max(forest * 1.3, damp * 0.75);
    let litter = saturate(shed * 1.5 - 0.55 + (small - 0.5) * 2.4 - shore);
    if litter > 0.0 {
        g = cover_with(g, matter(s, LITTER, 2.0), litter);
    }
    // Roots push through under the trees, in tangles with clear ground between.
    let tangle = saturate(max(forest, damp * 0.6) * smoothstep(0.40, 0.60, blotches(s, 32.0) * 0.6 + patchy * 0.4) * 1.3) * (1.0 - smoothstep(60.0, 140.0, dist));
    if tangle > 0.0 {
        let r = matter(s, ROOTS, 8.0);
        g = blend_matter(g, r, saturate(tangle * 1.6 * smoothstep(0.25, 0.6, r.height + tangle * 0.35)));
    }
    // Moss takes the high spots and leaves the rest bare.
    // Ragged at the edge: a last pattern a hand wide decides each tuft.
    let tuft = blotches(s, 1.0) - 0.5;
    let green = saturate((small - 0.54) * 3.2 + tuft * 1.3 + (moisture - 0.5) * 0.8 + uneven * 0.8 - shore * 0.8 - hollow) * 0.9;
    if green > 0.0 {
        var moss = matter(s, MOSS, 2.0);
        moss.color *= mix(vec3f(0.34, 0.27, 0.42), vec3f(0.62, 0.48, 0.50), saturate(broad + tuft));
        g = cover_with(g, moss, green);
    }
    // Dry country bleaches to straw and dust.
    let dry = saturate(1.0 - moisture * 1.9 + uneven * 0.5);
    g.color = mix(g.color, vec3f(0.27, 0.205, 0.12) * (0.55 + 0.9 * g.height), dry * 0.85);
    g.color *= 0.75 + 0.5 * broad;

    let pebbles = bank * (1.0 - cover.z) * step(depth, 60.0);
    if pebbles > 0.0 {
        g = cover_with(g, matter(s, STONES, 2.0), pebbles);
    }
    if cover.z > 0.0 {
        g = cover_with(g, matter(s, SAND, 2.0), cover.z);
    }
    let bare = saturate(max(cover.x * 1.15 - 0.1, smoothstep(0.17, 0.36, steep)) + uneven * 0.35 * step(0.02, cover.x + steep));
    if bare > 0.0 {
        var rock = rock_matter(s, dist);
        // The cliff is laid down in beds. Hard ones stand out as ledges, soft ones are cut back.
        // They tilt and sag from one end of a wall to the other.
        let bed = s.p.z + (wide_noise(whole, 6100.0) - 0.5) * 420.0 + (wide_noise(whole, 1300.0) - 0.5) * 60.0 + (broad - 0.5) * 12.0;
        let grain = fwidth(bed);
        let low = strata(bed, grain);
        let high = strata(bed + max(grain, 0.05), grain);
        let cut = (high.x - low.x) / max(grain, 0.05);
        let wall = smoothstep(0.12, 0.45, steep);
        rock.n = normalize(rock.n + vec3f(-0.25 * cut * normalize(s.n.xy + 1e-4), -cut) * wall);
        rock.color *= mix(vec3f(1.0), mix(vec3f(0.66, 0.60, 0.58), vec3f(1.22, 1.10, 0.98), low.y), wall);
        // Under a ledge it is dark, and joints split the hard beds into blocks.
        rock.open *= 1.0 - 0.55 * saturate(-cut * 0.9) * wall;
        let split = joints(s, bed, grain) * wall;
        rock.color *= 1.0 - 0.6 * split;
        rock.open *= 1.0 - 0.5 * split;
        // Seen face on: along the wall, and up it.
        let side = select(vec2f(s.p.x, s.p.z), vec2f(s.p.y, s.p.z), abs(s.n.x) > abs(s.n.y));
        let side_dx = select(vec2f(s.dx.x, s.dx.z), vec2f(s.dx.y, s.dx.z), abs(s.n.x) > abs(s.n.y));
        let side_dy = select(vec2f(s.dy.x, s.dy.z), vec2f(s.dy.y, s.dy.z), abs(s.n.x) > abs(s.n.y));
        // Pale scars where rock has fallen away, still sharp and clean.
        let scar_at = vec2f(1.0 / 512.0, 1.0 / 900.0);
        let scar = smoothstep(0.60, 0.70, textureSampleGrad(ground_color, ground_sampler, side * scar_at, SNOW, side_dx * scar_at, side_dy * scar_at).a + (patchy - 0.5) * 0.12) * wall;
        rock.color = mix(rock.color, vec3f(0.50, 0.40, 0.28) * (0.55 + 0.75 * rock.height), 0.6 * scar);
        // Water and minerals run down the rest in long dark streaks of every width.
        let thin = vec2f(1.0 / 32.0, 1.0 / 700.0);
        let wide = vec2f(1.0 / 256.0, 1.0 / 2300.0);
        let stain = textureSampleGrad(ground_color, ground_sampler, side * thin, SNOW, side_dx * thin, side_dy * thin).a * 0.45
            + textureSampleGrad(ground_color, ground_sampler, side * wide + 0.37, SNOW, side_dx * wide, side_dy * wide).a * 0.55;
        let run = (1.0 - smoothstep(0.38, 0.52, stain)) * wall * saturate(0.35 + moisture) * (1.0 - scar);
        rock.color *= mix(vec3f(1.0), vec3f(0.40, 0.38, 0.40), run);
        rock.rough = mix(rock.rough, 0.28, run * moisture);
        rock.rough *= 1.0 - 0.25 * moisture;
        // Moss settles on damp ledges.
        let ledge = saturate(smoothstep(0.55, 0.9, rock.n.z) * moisture * 1.5 + hollow * 0.4 + uneven - 0.35) * (1.0 - cover.y);
        if ledge > 0.0 {
            rock = cover_with(rock, matter(s, MOSS, 2.0), ledge);
        }
        g = cover_with(g, rock, bare);
    }

    // Distant forest is the tops of its trees.
    let painted = smoothstep(CANOPY_NEAR, CANOPY_FAR, dist);
    var crown = 0.0;
    if painted * forest > 0.0 {
        var tops = matter(Spot(s.p, s.dx, s.dy, vec3f(s.n.xy * 0.3, 1.0), s.eye, s.sun, 0.0), CANOPY, 128.0);
        let other = matter(Spot(s.p.yxz, s.dx.yxz, s.dy.yxz, vec3f(s.n.yx * 0.3, 1.0), s.eye, s.sun, 0.0), CANOPY, 256.0);
        tops.color = (tops.color + other.color) * 0.5;
        tops.n = normalize((tops.n + other.n.yxz) * 0.5 + s.n - vec3f(s.n.xy * 0.3, 1.0));
        tops.open = tops.open * 0.6 + other.open * 0.4;
        crown = saturate((forest * 1.25 - (1.0 - tops.height) * 0.45) * 2.2 - 0.4) * painted;
        tops.color *= mix(vec3f(0.95, 1.10, 1.05), vec3f(2.05, 1.75, 1.15), broad);
        // Seen along the light, leaves hide their own shadows.
        tops.color *= 0.75 + 0.5 * pow(saturate(dot(v, frame.sun_dir) * 0.5 + 0.5), 3.0);
        g = blend_matter(g, tops, crown);
    }

    let snow = saturate(cover.y * 1.4 + uneven * 0.5 * step(0.01, cover.y)) * (1.0 - smoothstep(0.25, 0.45, steep));
    if snow > 0.0 {
        g = cover_with(g, matter(s, SNOW, 4.0), snow);
    }

    // Wet ground is darker and shinier.
    let soaked = wet * (1.0 - crown) * (1.0 - snow) * (1.0 - 0.75 * green * (1.0 - bare));
    g.color *= mix(1.0, 0.55, soaked);
    g.rough = mix(g.rough, 0.24, soaked * 0.85);

    // Rivers from afar. Closer in, the real water surface lies over this.
    let level = tile_level(in.ids);
    let channel = saturate(0.5 - edge / soft) * step(e, 0.98) * clamp(70.0 / soft, 0.12, 1.0);
    let river = channel * select(select(0.0, m, level == RIVER_LEVEL), 1.0, level < RIVER_LEVEL);
    g.color = mix(g.color, vec3f(0.012, 0.020, 0.014), river);
    g.n = normalize(mix(g.n, vec3f(0.0, 0.0, 1.0), river));
    g.rough = mix(g.rough, 0.22, river);

    let n = normalize(eu * g.n.x + ev * g.n.y + up * g.n.z);
    let open = saturate(g.open * (1.0 - 0.9 * max(hollow, 0.0)));
    let sunlight = frame.sun_illuminance * sun_transmittance(in.pos) * shadow_at(in.pos, ground) * cloud_shadow(in.pos);
    // The ground's own shape decides whether light arrives at all, the detail how much.
    let facing = saturate(dot(n, frame.sun_dir)) * smoothstep(-0.05, 0.12, dot(ground, frame.sun_dir));
    let direct = sunlight * (g.color / 3.14159 * facing * mix(1.0, open, 0.35) * g.sunny + specular(n, v, frame.sun_dir, g.rough, 0.04) * step(0.0, dot(ground, frame.sun_dir)));
    var around = g.color / 3.14159 * (sky_irradiance(in.pos, n) * sky_open(in.pos) + glow_light(in.pos, n)) * open;
    if river > 0.0 {
        let shine = 0.02 + 0.98 * pow(1.0 - saturate(dot(v, up)), 5.0);
        around += sky_radiance(reflect(-v, up)) * shine * river;
    }
    let total = direct + around;
    let share = dot(around, vec3f(0.3, 0.6, 0.1)) / max(dot(total, vec3f(0.3, 0.6, 0.1)), 1e-6);
    return vec4f(total, share);
}
