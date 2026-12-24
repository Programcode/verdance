// The planet's ground: rock, soil, moss, leaves, sand and snow.

fn body_up(p: vec3f) -> vec3f { return up_at(p); }

// Where drawn trees give way to painted forest. The forest thins its trees out from 5600 to 9000 m.
const CANOPY_NEAR: f32 = 3600.0;
const CANOPY_FAR: f32 = 6200.0;

// Something lying on what came before it.
struct Layer {
    material: i32,
    // Metres per repeat.
    period: f32,
    amount: f32,
    // Turned a quarter, so two copies of one material never line up.
    turned: bool,
    tint: vec3f,
};

fn pick_amount(i: i32, low: vec4f, middle: vec4f, high: vec4f) -> f32 {
    return select(select(high, middle, i < 8), low, i < 4)[i & 3];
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

// Long cracks that split a wall into slabs, never in rows.
struct Slabs {
    // 0..1, dark lines.
    crack: f32,
    // Each slab a little lighter or darker, around 0.
    tone: f32,
    // Which way it leans: along the wall and up it.
    lean: vec2f,
};

// `face` is metres along the wall and up it, `grown` how strongly the largest ones show, `gape` how wide a crack gets
// and `ragged` moves its edges.
fn slabs(face: vec2f, grain: f32, grown: f32, gape: f32, ragged: f32) -> Slabs {
    var out = Slabs(0.0, 0.0, vec2f(0.0));
    var q = face;
    let broad = step(0.5, gape);
    let soft = max(broad, smoothstep(0.1, 0.4, grain));
    // Width and height of a slab, and how much its edges show.
    var sizes = array(vec3f(61.0, 230.0, 1.0), vec3f(18.0, 71.0, 0.8), vec3f(5.3, 17.0, 0.6), vec3f(1.6, 4.1, 0.45));
    for (var i = 0; i < 4; i++) {
        let size = sizes[i].xy;
        let seen = 1.0 - smoothstep(size.x * 0.08, size.x * 0.24, grain);
        if seen <= 0.15 {
            break;
        }
        let much = seen * select(1.0, grown, i < 2);
        let o = f32(i) * 431.0;
        // Long cracks that wander, each at its own distance from the next.
        let bend = wide_noise(vec2f(q.x, q.y * 0.2) + o, size.x * 2.3) - 0.5;
        let u = q.x / size.x + bend * 1.5 + (wide_noise(vec2f(q.x, q.y * 0.4) + o * 2.0, size.x * 8.0) - 0.5) * 5.0;
        // Ledges lean with the beds and stop at the cracks.
        let column = floor(u);
        let v = q.y / size.y + (0.12 + 0.3 * hash12(vec2f(column, 61.0 + o))) * q.x / size.x + 7.0 * hash12(vec2f(column, 17.0 + o)) + bend * 1.4;
        // Where the cracks are open the ledges are whole, and the other way round.
        let gap = wide_noise(vec2f(q.x, q.y * 0.35) + o * 5.0, size.x * 3.1);
        let open = vec2f(gap, 1.0 - gap);
        let edge = vec2f(min(fract(u), 1.0 - fract(u)) * size.x, min(fract(v), 1.0 - fract(v)) * size.y) + ragged;
        let wide = vec2f(min(size.x * 0.014, gape) + grain * 0.6);
        let line = (1.0 - smoothstep(wide * mix(0.8, 0.4, soft), wide * mix(1.2, 1.6, soft), edge)) * smoothstep(vec2f(mix(0.51, 0.45, broad), 0.45), vec2f(mix(0.74, 0.66, broad), 0.62), open) * vec2f(1.0, 0.7);
        out.crack = max(out.crack, max(line.x, line.y) * sizes[i].z * much);
        let slab = vec2f(column, floor(v)) + o;
        let own = vec2f(hash12(slab), hash12(slab + 190.0)) - 0.5;
        out.tone += own.x * sizes[i].z * much;
        out.lean += own * vec2f(1.0, 0.6) * sizes[i].z * much;
        // The finer ones do not follow the coarser ones.
        q += vec2f(q.y * 0.07, 0.0);
    }
    return out;
}

// Soft blotches, 0..1, repeating every `period` metres.
fn blotches(s: Spot, period: f32) -> f32 {
    let k = 1.0 / period;
    return textureSampleGrad(ground_color, ground_sampler, s.p.xy * k, SNOW, s.dx.xy * k, s.dy.xy * k).a;
}

// The roof of a forest too far away to show its crowns. What is left to see are stands of trees.
struct Roof {
    // Which way it leans here, rise over run.
    lean: vec2f,
    // Pale to dark stands, around 0.
    tone: f32,
    // Gaps in the trees and stands in blossom, 0..1.
    gap: f32,
    blossom: f32,
};

// Noise of one size around 0, turned so that sizes never line up, and gone where it is too small to see.
fn stand(p: vec2f, size: f32, footprint: f32) -> f32 {
    let turned = vec2f(p.x * 0.8 - p.y * 0.6, p.x * 0.6 + p.y * 0.8) + size * 31.0;
    return (wide_noise(turned, size) - 0.5) * (1.0 - smoothstep(size * 0.25, size * 0.8, footprint));
}

fn forest_roof(p: vec2f, footprint: f32) -> Roof {
    var roof: Roof;
    let step = max(footprint, 14.0);
    let bumps = vec3f(
        stand(p, 75.0, footprint) * 13.0 + stand(p, 230.0, footprint) * 30.0,
        stand(p + vec2f(step, 0.0), 75.0, footprint) * 13.0 + stand(p + vec2f(step, 0.0), 230.0, footprint) * 30.0,
        stand(p + vec2f(0.0, step), 75.0, footprint) * 13.0 + stand(p + vec2f(0.0, step), 230.0, footprint) * 30.0);
    roof.lean = (bumps.yz - bumps.x) / step;
    let wide = stand(p, 1400.0, footprint);
    let mid = stand(p, 420.0, footprint);
    let fine = stand(p, 120.0, footprint);
    roof.tone = wide * 0.8 + mid * 0.8 + fine * 0.7 + bumps.x * 0.02;
    roof.gap = smoothstep(0.24, 0.42, stand(p + 5300.0, 310.0, footprint) * 0.75 + fine * 0.35 + stand(p + 900.0, 3100.0, footprint) * 0.45);
    roof.blossom = smoothstep(0.30, 0.42, stand(p + 7900.0, 150.0, footprint) * 0.6 + stand(p + 2700.0, 900.0, footprint) * 0.7);
    return roof;
}

// Ridges and gullies of mountains too smooth to have their own.
struct Peaks {
    // Rise over run.
    lean: vec2f,
    // Gullies to crests, around 0.
    crest: f32,
};

// A random direction for each corner of a lattice.
fn heading(c: vec2f) -> vec2f {
    let a = hash12(c) * 6.2832;
    return vec2f(cos(a), sin(a));
}

fn peaks(p: vec2f, footprint: f32) -> Peaks {
    var out = Peaks(vec2f(0.0), 0.0);
    var size = 11000.0;
    var weight = 0.26;
    var turn = vec2f(0.8, 0.6);
    for (var i = 0; i < 5; i++) {
        // Noise with its slope, folded at the middle into a rounded crest.
        let q = vec2f(p.x * turn.x - p.y * turn.y, p.x * turn.y + p.y * turn.x) / size + f32(i) * 31.7;
        let c = floor(q);
        let f = q - c;
        let u = f * f * (3.0 - 2.0 * f);
        let du = 6.0 * f * (1.0 - f);
        let g0 = heading(c);
        let g1 = heading(c + vec2f(1.0, 0.0));
        let g2 = heading(c + vec2f(0.0, 1.0));
        let g3 = heading(c + vec2f(1.0, 1.0));
        let h = vec4f(dot(g0, f), dot(g1, f - vec2f(1.0, 0.0)), dot(g2, f - vec2f(0.0, 1.0)), dot(g3, f - 1.0));
        let cross = h.x - h.y - h.z + h.w;
        let n = 1.9 * (h.x + u.x * (h.y - h.x) + u.y * (h.z - h.x) + u.x * u.y * cross);
        let slope = 1.9 * (g0 + u.x * (g1 - g0) + u.y * (g2 - g0) + u.x * u.y * (g0 - g1 - g2 + g3) + du * (u.yx * cross + h.yz - h.x));
        let bent = sqrt(n * n + 0.015);
        // Small ridges run off the big ones, and leave the valley floors smooth.
        let own = weight * (1.0 - smoothstep(size * 0.2, size * 0.7, footprint)) * (0.55 + 0.9 * max(out.crest + 0.25, 0.0));
        let fold = slope * (-n / bent) * own;
        out.lean += vec2f(fold.x * turn.x + fold.y * turn.y, fold.y * turn.x - fold.x * turn.y);
        out.crest += (0.50 - bent) * own;
        turn = vec2f(turn.x * 0.28 - turn.y * 0.96, turn.x * 0.96 + turn.y * 0.28);
        size *= 0.37;
        weight *= 0.72;
    }
    return out;
}

// Sand beside a river is silt: grey and brown, not beach.
const SILT: vec3f = vec3f(0.56, 0.64, 0.76);

// By the sea it is shell and quartz, bleached.
const BEACH: vec3f = vec3f(1.22, 1.36, 1.62);

// The bank between a river and its forest, from how high it lies above the water.
struct Bank {
    // 1 beside a river at any distance, and 1 where this detail is drawn at all.
    by: f32,
    here: f32,
    // 1 soaked to 0 dry.
    wet: f32,
    // How high water stands among the grains, on the scale of a material's height.
    flood: f32,
    // Plates of dried silt, lines of leaves the water left, stones.
    crust: f32,
    wrack: f32,
    stones: f32,
    // Tilt of small ripples.
    ripple: vec2f,
};

// Only the largest of four, fading out where the next comes close: one material at a time lies on the silt.
fn strongest(a: vec4f) -> vec4f {
    let low = min(a.xz, a.yw);
    let high = max(a.xz, a.yw);
    let top = max(high.x, high.y);
    let next = max(max(low.x, low.y), min(high.x, high.y));
    return select(vec4f(0.0), vec4f(min(top, (top - next) * 3.0)), a == vec4f(top));
}

fn cover_z_or(b: Bank, sand: f32) -> f32 {
    return max(smoothstep(0.05, 0.5, sand), 1.0 - smoothstep(0.02, 0.12, 1.0 - b.wet));
}

// `wide`, `small` and `fine` are patterns of about 16, 4 and 1 m, around 0.
fn river_bank(s: Spot, rise: f32, edge: f32, wide: f32, small: f32, fine: f32, dist: f32, footprint: f32) -> Bank {
    var b: Bank;
    b.by = 1.0 - smoothstep(35.0, 70.0, edge);
    b.here = b.by * (1.0 - smoothstep(42.0, 75.0, dist)) * (1.0 - smoothstep(1.6, 2.6, rise)) * smoothstep(-1.6, -1.0, rise);
    if b.here <= 0.0 {
        return b;
    }
    // Where the damp ends wanders up and down the slope.
    let up_to = rise + wide * 0.55 + small * 0.30 + fine * 0.10;
    b.wet = (1.0 - smoothstep(0.15, 1.35, up_to)) * b.here;
    b.flood = 1.15 - smoothstep(-0.02, 0.08, rise + small * 0.10) * 0.72 - smoothstep(0.06, 0.62, up_to + small * 0.35) * 0.60;
    // Puddles stay behind higher up.
    let pool = smoothstep(0.08, 0.24, -small - wide * 0.35 - fine * 0.15) * (1.0 - smoothstep(0.7, 1.5, rise));
    b.flood = max(b.flood, mix(-0.2, 0.68, pool));
    b.crust = smoothstep(0.34, 0.68, up_to + fine * 0.8 + small * 0.5) * (1.0 - pool);
    // The top dries first.
    b.wet *= 1.0 - 0.65 * b.crust;
    // Each time the river fell it left a line of leaves and twigs.
    let lines = vec3f(0.13, 0.36, 0.74) + wide * vec3f(0.10, 0.22, 0.34) + small * vec3f(0.05, 0.08, 0.12);
    let width = vec3f(0.030, 0.045, 0.060) * (1.0 + 3.0 * max(fine + small, -0.25));
    let off = (vec3f(rise) - lines) / width;
    let left = exp(-off * off) * smoothstep(vec3f(-0.14), vec3f(0.04), vec3f(small, -wide, wide + small) + fine * 0.5);
    b.wrack = saturate(max(left.x, max(left.y, left.z)) * 1.5 + 0.45 * smoothstep(0.06, 0.26, fine + small * 0.4 - wide * 0.5)) * (1.0 - 0.8 * pool);
    b.stones = smoothstep(0.0, 0.24, wide * 0.6 + small * 0.9 + fine * 0.35 - abs(rise - 0.25) * 0.20) * 0.80;
    // Ripples the shallow water pressed into the silt, across the way it runs.
    let clear = (1.0 - smoothstep(0.006, 0.022, footprint)) * smoothstep(-0.30, -0.02, rise) * (1.0 - smoothstep(0.22, 0.50, up_to));
    let along = normalize(s.n.xy + vec2f(0.004, 0.003));
    let phase = dot(s.p.xy, along) * 78.0 + (small * 9.0 + fine * 4.0);
    b.ripple = along * cos(phase) * 0.20 * clear * smoothstep(-0.15, 0.10, small - wide);
    return b;
}

// Dry country, wherever the landmark's own is far away: what lies on the ground where hardly anything grows.
struct Parched {
    // 0..1, how much of this place it is.
    here: f32,
    // Gravel in drifts, plates of dried mud, bare shelves of rock and sand the wind left between them.
    gravel: f32,
    plates: f32,
    shelf: f32,
    sand: f32,
};

// `patches` are patterns of 16, 4 and 1 m, 0..1, which repeat, so from the air only what never does is left of them.
fn parched_at(whole: vec2f, footprint: f32, here: f32, patches: vec3f, broad: f32) -> Parched {
    if here <= 0.0 {
        return Parched(0.0, 0.0, 0.0, 0.0, 0.0);
    }
    let close = mix(vec3f(0.5), patches, 1.0 - smoothstep(0.25, 1.2, footprint));
    let wide = 0.5 + stand(whole, 67.0, footprint) * 0.55 + stand(whole + 3100.0, 410.0, footprint) * 0.45;
    let other = 0.5 + stand(whole + 7700.0, 39.0, footprint) * 0.45 + stand(whole + 1900.0, 240.0, footprint) * 0.40 + stand(whole + 5200.0, 1700.0, footprint) * 0.25;
    // Seen from high up their edges are too fine to make out.
    let soft = 0.10 * smoothstep(0.5, 6.0, footprint);
    let shelf = smoothstep(0.62 - soft, 0.67 + soft, wide * 0.72 + close.x * 0.20 + close.y * 0.08);
    let sand = smoothstep(0.45 - soft, 0.55 + soft, other * 0.62 + broad * 0.23 + close.y * 0.15) * (1.0 - shelf);
    let gravel = smoothstep(0.42, 0.62, close.x * 0.35 + close.y * 0.30 + close.z * 0.15 + wide * 0.20) * (1.0 - 0.8 * sand);
    let plates = smoothstep(0.54 - soft, 0.61 + soft, (1.0 - wide) * 0.75 + (1.0 - close.x) * 0.25) * (1.0 - gravel);
    return Parched(here, gravel, plates, shelf, sand);
}

// Ripples the wind pressed into sand: their tilt, and how high a point lies on them, around 0. The numbers of waves are
// whole on the 4096 m after which positions start over.
fn wind_ripples(p: vec2f, warp: vec3f, footprint: f32) -> vec3f {
    const TURN: f32 = 6.2831853 / 4096.0;
    var out = vec3f(0.0);
    let fine = 1.0 - smoothstep(0.012, 0.045, footprint);
    if fine > 0.0 {
        let way = vec2f(24831.0, 13127.0);
        let a = dot(fract(p * way / 4096.0), vec2f(6.2831853)) + warp.x * 34.0 + warp.y * 17.0 + warp.z * 2.5;
        // Gentle towards the wind, steep behind.
        let b = a + 0.5 * sin(a);
        out += vec3f(normalize(way) * cos(b) * 0.42, sin(b)) * fine;
    }
    let large = 1.0 - smoothstep(0.12, 0.6, footprint);
    if large > 0.0 {
        let way = vec2f(1530.0, 1190.0);
        let a = dot(p, way * TURN) + warp.x * 11.0 + warp.y * 3.0;
        out += vec3f(normalize(way) * cos(a + 0.6 * sin(a)) * 0.13, 0.35 * sin(a)) * large;
    }
    return out;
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

    let slope = read_tile(relief_tex, 129.0, in).xy;
    let cover = read_tile(cover_tex, 65.0, in);
    let extra = read_tile(extra_tex, 65.0, in);
    // How finely this tile can show a river's edge, metres.
    let soft = in.corner_size.w * (1.0 + m);
    let lie = lie_of(in, up, slope);
    let ground = lie.ground;
    let s = spot_of(in, up, v, lie);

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
    let step_wide = blotches(s, 4.0);
    let small = step_wide * 0.6 + patchy * 0.4;
    let corners = vec4f((vec4u(in.ids.x) >> vec4u(16u, 20u, 24u, 28u)) & vec4u(15u)) / 15.0;
    let high_range = mix(mix(corners.x, corners.y, in.uv.x), mix(corners.z, corners.w, in.uv.x), in.uv.y);
    // Turf grows right up to a mountain brook, whose floods are small.
    let brook = step(0.5, high_range) * step(cover.y, 0.06);
    let shore = max(1.0 - smoothstep(0.2, 1.6, -depth / (1.0 - 0.8 * brook) + uneven * 1.2), 1.0 - smoothstep(1.0, 9.0, edge / (1.0 - 0.85 * brook) + uneven * 9.0));
    let bank = shore * smoothstep(0.30, 0.55, small + shore * 0.35);
    let seep = 1.0 - smoothstep(2.0, 16.0, edge + uneven * 12.0);
    let wet = saturate(max(max(1.0 - smoothstep(0.0, 0.7, -depth + uneven * 0.4), seep), (moisture - 0.45) * 2.4 * (1.15 - small) + hollow * 0.5));
    // Rain leaves nothing dry.
    let rained = storm_rain(in.pos);

    // How much there is of everything, from the ground up: mud, what falls and grows on it, then
    // stones, sand, rock and snow.
    let damp = smoothstep(0.35, 0.65, moisture);
    let abroad = smoothstep(330000.0, 480000.0, distance(in.pos, in.landmark));
    let drought = abroad * (1.0 - smoothstep(0.20, 0.40, moisture)) * (1.0 - forest) * (1.0 - high_range) * (1.0 - smoothstep(0.10, 0.28, cover.y)) * (1.0 - shore);
    let shed = max(forest * 1.3, damp * 0.75);
    // Between living plants the earth is never swept clean: dead leaves and a film of green lie there.
    let alive = (1.0 - drought) * (1.0 - cover.z) * (1.0 - shore) * smoothstep(0.15, 0.40, moisture) * (1.0 - smoothstep(60.0, 140.0, dist) * step(high_range, 0.5));
    // Open slopes in the high ranges are green or straw at any distance, where no forest covers them.
    let turf = step(0.5, high_range) * (1.0 - forest) * (1.0 - cover.x) * smoothstep(0.10, 0.30, moisture);
    let litter = saturate(shed * 1.5 - 0.55 + 0.75 * alive + (small - 0.5) * 2.4 - shore);
    // Roots push through under the trees, in tangles with clear ground between.
    let tangle = saturate(max(forest, damp * 0.6) * smoothstep(0.40, 0.60, blotches(s, 32.0) * 0.6 + patchy * 0.4) * 1.3) * (1.0 - smoothstep(60.0, 140.0, dist));
    // Moss takes the high spots and leaves the rest bare. Ragged at the edge: a last pattern a hand
    // wide decides each tuft.
    let tuft = blotches(s, 1.0) - 0.5;
    // Sand by the sea, as far up as waves and storms reach.
    let coast = f32(abs(in.height_morph.x - in.rise) < 0.05) * smoothstep(0.25, 0.7, cover.z) * (1.0 - smoothstep(3.0, 5.0, in.rise)) * smoothstep(-14.0, -9.0, in.rise) * (1.0 - smoothstep(15000.0, 40000.0, dist));
    let arid = parched_at(whole, footprint, drought * (1.0 - coast), vec3f(patchy, step_wide, tuft + 0.5), broad);
    // Brooks and lakes up here have no silt: turf, snow and stones reach down to the water.
    var bar = Bank();
    if high_range < 0.5 { bar = river_bank(s, in.rise, edge, patchy - 0.5, step_wide - 0.5, tuft, dist, footprint); }
    let green = saturate((small - 0.54) * 3.2 + tuft * 1.3 + (moisture - 0.5) * 0.8 + uneven * 0.8 + 0.7 * alive + 0.8 * turf - shore * 0.8 - hollow) * mix(0.9, 1.0, turf) * (1.0 - arid.here);
    let pebbles = max(bank * (1.0 - cover.z) * step(depth, 60.0) * (1.0 - bar.here), arid.here * arid.gravel);
    let sand = mix(cover.z, max(cover.z * (0.35 + 0.65 * smoothstep(0.30, 0.55, 1.0 - arid.gravel)), arid.sand), arid.here);
    // In the high ranges the planet knows best where rock comes through.
    let sod = 0.15 * step(0.5, high_range);
    let bare = saturate(max(cover.x * 1.15 - 0.1, smoothstep(0.17 + sod, 0.36 + sod, steep)) + uneven * 0.35 * step(0.02, cover.x + steep) + arid.here * arid.shelf);
    let ledge = (1.0 - arid.here) * bare * saturate(smoothstep(0.55, 0.9, s.n.z) * moisture * 1.5 + hollow * 0.4 + uneven + tuft * 0.5 - 0.35) * (1.0 - cover.y);
    // Distant forest is the tops of its trees.
    let painted = smoothstep(CANOPY_NEAR, CANOPY_FAR, dist);
    let crown = saturate((forest * 1.25 - 0.2) * 2.2 - 0.4) * painted;
    // Snow lies where it is cold enough, longer in gullies and on shaded sides, never on steep faces.
    // 1 on frozen ground in the high ranges, where nothing grows. All of these save work that would not show.
    let frozen = select(0.0, smoothstep(0.06, 0.14, cover.y), high_range > 0.5);
    if frozen > 0.99 && depth > 7.0 && tile_level(in.ids) > RIVER_LEVEL {
        // The bed of a lake, too deep to see through the water drawn over it.
        return vec4f(vec3f(0.02, 0.03, 0.03) * frame.sun_illuminance * 0.1 * saturate(dot(ground, frame.sun_dir)), 0.0);
    }
    var peak = Peaks(vec2f(0.0), 0.0);
    var snow = 0.0;
    let away = afar(in.pos, in.landmark, up, footprint);
    let fold = vec2f(dot(away.lean, lie.eu), dot(away.lean, lie.ev));
    if cover.y > 0.004 {
        // Tiles seen from space are too coarse to hold any ridges.
        let carved = high_range * (1.0 - smoothstep(450.0, 1300.0, soft));
        if carved < 1.0 {
            // Beyond the landmark's country they run off the great ridges, and leave the land between those smooth.
            peak = peaks(whole + fold * 9000.0 * away.ice, footprint);
            let rough = (1.0 - carved) * mix(1.0, smoothstep(-0.30, 0.25, away.ridge), away.ice);
            peak.lean *= rough;
            peak.crest *= rough;
        }
        let high = smoothstep(1500.0, 3500.0, in.height_morph.x);
        peak.lean *= high;
        let sunny = dot(s.n.xy * carved - peak.lean, s.sun.xy);
        let lies = mix(cover.y, cold_country(cover.y, away, up), away.ice) + uneven * 0.10 + hollow * 0.25 - peak.crest * mix(0.3, 1.3, high) - sunny * 0.22;
        // Seen from far off a face looks less steep than it is.
        let eased = 0.09 * carved * smoothstep(4.0, 60.0, footprint) - uneven * 0.10 * carved;
        snow = smoothstep(0.22, 0.46 + 0.14 * away.ice, lies) * (1.0 - smoothstep(0.25, 0.45, steep + eased));
    }

    if frozen > 0.0 {
        // Nearly covered is covered, so that what lies beneath need not be drawn.
        snow = saturate(mix(snow, snow * 1.2 - 0.06, frozen));
    }

    // Rock keeps structure at every distance by fading between ever larger copies of itself.
    let octave = clamp(log2(dist / 11.0) * 0.5, -1.0, 4.999);
    let block = 4.0 * exp2(2.0 * floor(octave));
    let grown = 0.3 + 0.7 * smoothstep(0.3, 1.0, fract(octave));

    let plain = vec3f(1.0);
    let mossy = mix(vec3f(0.34, 0.27, 0.42), vec3f(0.62, 0.48, 0.50), saturate(broad + tuft))
        * mix(vec3f(1.0), vec3f(1.05, 1.70, 0.90), alive);
    // Seen along the light, leaves hide their own shadows.
    let leafy = mix(vec3f(0.95, 1.10, 1.05), vec3f(2.05, 1.75, 1.15), saturate(broad + (0.74 - moisture) * 1.9))
        * (0.75 + 0.5 * pow(saturate(dot(v, frame.sun_dir) * 0.5 + 0.5), 3.0))
        // From high up only the sunlit tops are left to see.
        * mix(1.0, 1.6, smoothstep(12000.0, 45000.0, dist));
    // From the ground up. Kept in vectors: an array indexed in a loop lives in slow memory.
    // The river swept its silt clean of what lies on a forest floor.
    let swept = 1.0 - bar.here * smoothstep(0.02, 0.15, cover.z);
    let low_amounts = vec4f(1.0, vec3f(litter * swept * (1.0 - arid.here), tangle * swept * (1.0 - turf) * (1.0 - arid.here), max(green, arid.here * arid.plates)) * (1.0 - frozen));
    let middle_amounts = vec4f(pebbles, sand, bare, bare * grown);
    // Close to a river the last three are what lies on its bank. From afar they are treetops and snow.
    let on_bank = bar.here > 0.0 && painted <= 0.0;
    let lying = vec3f(bar.crust, bar.wrack, bar.stones) * cover_z_or(bar, cover.z);
    // Where the green ends its roots are washed bare and hang over the mud.
    let fringe = 0.9 * bar.here * smoothstep(0.08, 0.35, cover.z) * (1.0 - smoothstep(0.65, 0.97, cover.z)) * smoothstep(-0.25, 0.10, tuft + small - 0.5);
    let high_amounts = select(vec4f(ledge * (1.0 - frozen), crown, crown * 0.5, snow), strongest(vec4f(max(ledge, fringe), lying)), on_bank);
    // From the top down, find the first layer that still shows.
    // Up here a layer that hardly shows is not worth its price.
    let faint = high_range >= 0.5;
    var first = 11;
    var seen = 1.0;
    for (; first > 0; first--) {
        seen *= 1.0 - pick_amount(first, low_amounts, middle_amounts, high_amounts);
        if seen < select(select(0.01, 0.06, faint), 0.06, on_bank) {
            break;
        }
    }
    let dry = saturate(1.0 - moisture * 1.9 + uneven * 0.5);
    var g: Matter;
    for (var i = first; i < 12; i++) {
        let amount = pick_amount(i, low_amounts, middle_amounts, high_amounts);
        if amount <= select(0.004, 0.05, faint) && i > first {
            continue;
        }
        var layer = Layer(SOIL, 2.0, amount, false, plain);
        switch i {
            case 1: { layer.material = LITTER; }
            case 2: { layer.material = ROOTS; layer.period = 8.0; }
            case 3: { if arid.here > 0.5 { layer.material = CRUST; layer.period = 5.0; layer.tint = vec3f(1.25, 1.02, 0.82); } else { layer.material = MOSS; layer.tint = mossy; } }
            case 8: { if on_bank && fringe > ledge { layer.material = ROOTS; layer.period = 5.0; layer.tint = vec3f(0.75, 0.74, 0.70); } else { layer.material = MOSS; layer.tint = mossy; } }
            case 4: { layer.material = STONES; layer.tint = mix(plain, vec3f(1.75, 1.35, 1.02), arid.here); }
            case 5: { layer.material = SAND; layer.tint = mix(mix(plain, SILT, bar.by), BEACH, coast); }
            case 6: { layer.material = ROCK; layer.period = block; }
            case 7: { layer.material = ROCK; layer.period = min(block * 4.0, 4096.0); layer.turned = true; }
            case 9: { if on_bank { layer.material = CRUST; layer.period = 3.0; layer.tint = vec3f(0.88, 0.91, 0.95); } else { layer.material = CANOPY; layer.period = 128.0; layer.tint = leafy; } }
            case 10: { if on_bank { layer.material = LITTER; layer.tint = vec3f(1.15, 1.0, 0.82); } else { layer.material = CANOPY; layer.period = 256.0; layer.turned = true; layer.tint = leafy; } }
            case 11: { if on_bank { layer.material = STONES; layer.period = 2.6; layer.tint = vec3f(0.64, 0.67, 0.68); } else { layer.material = SNOW; layer.period = 4.0; layer.tint = vec3f(0.70, 0.66, 0.61); } }
            default: {}
        }
        var at = s;
        if layer.turned {
            at = Spot(s.p.yxz, s.dx.yxz, s.dy.yxz, s.n.yxz, s.eye.yxz, s.sun.yxz, 0.0);
        }
        if i > first {
            // Thin scatterings need no depth of their own.
            at.close *= smoothstep(0.10, 0.30, amount);
        }
        if layer.material == SNOW {
            // Wind has packed it: its drifts are in the ground itself.
            at.close *= 1.0 - frozen;
        }
        var b = matter(at, layer.material, layer.period);
        if layer.turned {
            b.n = b.n.yxz;
        }
        b.color *= layer.tint;
        if layer.material == ROCK {
            // Granite, greyer than the horn.
            b.color *= mix(vec3f(1.0), vec3f(0.84, 0.94, 1.06), step(0.5, high_range)) * mix(vec3f(1.0), vec3f(1.45, 1.18, 0.95), arid.here * (1.0 - smoothstep(0.1, 0.4, steep)));
        }
        if i <= 3 {
            // Dry country bleaches to straw and dust.
            b.color = mix(b.color, vec3f(0.25, 0.245, 0.07) * (0.55 + 0.9 * b.height), dry * 0.85 * (1.0 - arid.here)) * (0.75 + 0.5 * broad);
            if arid.here > 0.0 {
                // Baked earth, from pale dust to rust.
                b.color = mix(b.color, mix(vec3f(0.40, 0.29, 0.17), vec3f(0.33, 0.165, 0.080), smoothstep(0.35, 0.75, broad)) * (0.45 + 0.8 * b.height), 0.8 * arid.here);
            }
        }
        if i == first {
            g = b;
            continue;
        }
        var share = cover_share(g, b, layer.amount);
        if i == 2 || layer.material == ROOTS {
            // Only the roots themselves, not the earth they were drawn with.
            share = saturate(amount * 1.6 * smoothstep(0.25, 0.6, b.height + amount * 0.35));
        } else if layer.turned {
            share = layer.amount;
        }
        g = blend_matter(g, b, share);
    }
    let open_grass = dry * (1.0 - crown) * (1.0 - bare);
    if painted > 0.0 && crown + open_grass > 0.02 {
        let roof = forest_roof(whole, footprint);
        // From higher still, the lie of the land matters more than its trees.
        let grain = mix(1.0, 0.42, smoothstep(30000.0, 80000.0, dist));
        // Wet hollows are deep green, gaps let the grass through, and here and there a stand is in blossom.
        var leaves = g.color * exp2(roof.tone * 1.7 * grain) * mix(1.0, 0.55, saturate(smoothstep(0.74, 0.95, moisture) * 0.6 + hollow * 1.5));
        leaves = mix(leaves, vec3f(0.115, 0.135, 0.030), 0.65 * roof.gap * grain);
        leaves = mix(leaves, vec3f(0.40, 0.25, 0.045), 0.6 * grain * roof.blossom * (1.0 - roof.gap));
        g.color = mix(g.color, leaves, crown);
        // Lone trees and thickets in the grass.
        g.color *= 1.0 - 0.5 * open_grass * painted * grain * smoothstep(-0.10, 0.45, roof.tone);
        g.n = normalize(g.n - vec3f(roof.lean * crown * grain, 0.0));
    }
    let blown = arid.here * smoothstep(0.35, 0.75, sand) * (1.0 - bare);
    if blown > 0.01 && footprint < 0.6 {
        let ripple = wind_ripples(s.p.xy, vec3f(patchy, step_wide, tuft), footprint) * blown * smoothstep(0.30, 0.50, step_wide * 0.5 + patchy * 0.5);
        g.n = normalize(g.n - vec3f(ripple.xy, 0.0));
        // Coarse dark grains stay behind in the troughs.
        g.color *= 1.0 + 0.22 * ripple.z;
    }
    // Rock grown large is only a hint of shape.
    g.n = normalize(mix(g.n, s.n, bare * saturate(octave * 0.12)));

    if cover.y > 0.004 {
        // From the air. On foot the ground's own bumps are enough.
        g.n = normalize(g.n - vec3f(peak.lean * smoothstep(1500.0, 6000.0, dist), 0.0));
    }

    let wall = bare * smoothstep(0.12, 0.45, steep) * (1.0 - snow);
    if wall > select(0.01, 0.05, faint) {
        // The cliff is laid down in beds. Hard ones stand out as ledges, soft ones are cut back.
        // They tilt and sag from one end of a wall to the other.
        let bed = s.p.z + (wide_noise(whole, 6100.0) - 0.5) * 420.0 + (wide_noise(whole, 1300.0) - 0.5) * 60.0 + (wide_noise(whole, 170.0) - 0.5) * 16.0 + (broad - 0.5) * 12.0;
        let grain = max(footprint, 0.05);
        let low = strata(bed, grain);
        // Seen face on: along the wall, and up it.
        let facing_u = abs(s.n.x) > abs(s.n.y);
        var side = select(s.p.xz, s.p.yz, facing_u);
        let side_dx = select(s.dx.xz, s.dx.yz, facing_u);
        let side_dy = select(s.dy.xz, s.dy.yz, facing_u);
        // Nothing runs quite straight, nor quite upright.
        let sagged = side.x + side.y * 0.10 + (wide_noise(side + 700.0, 330.0) - 0.5) * 60.0 + (wide_noise(side + 300.0, 47.0) - 0.5) * 9.0;
        if faint { side.x = sagged; }
        // Ledges break off and wear away, so none runs on for long.
        let along = vec2f(1.0 / 230.0, 1.0 / 110.0);
        let worn = smoothstep(0.42, 0.66, textureSampleGrad(ground_color, ground_sampler, side * along, SNOW, side_dx * along, side_dy * along).a);
        let cut = (strata(bed + grain, grain).x - low.x) / grain * mix(0.12, 1.0, worn);
        g.n = normalize(g.n + vec3f(-0.25 * cut * normalize(s.n.xy + 1e-4), -cut) * wall);
        g.color *= mix(vec3f(1.0), mix(vec3f(0.66, 0.60, 0.58), vec3f(1.22, 1.10, 0.98), low.y), wall);
        // Under a ledge it is dark, and joints split the hard beds into blocks.
        var split = 0.0;
        let cracked = select(bare * smoothstep(0.10, 0.28, steep), wall, faint);
        if cracked > 0.03 {
            // The higher the wall stands, the bolder its slabs.
            let slab = slabs(select(vec2f(sagged, side.y), side, faint), grain, select(1.0, mix(0.7, 1.25, smoothstep(3400.0, 5400.0, s.p.z)), faint), select(0.22, 1.0, faint), select((g.height - 0.5) * 0.22, 0.0, faint));
            // Where a face turns from one side of the map to the next, the pattern starts afresh: let it rest there.
            let sure = smoothstep(0.0, 0.22, abs(abs(s.n.x) - abs(s.n.y)) / max(length(s.n.xy), 1e-3)) * cracked;
            split = saturate(slab.crack) * sure;
            let across = select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), facing_u);
            g.n = normalize(g.n + (across * slab.lean.x + vec3f(0.0, 0.0, slab.lean.y)) * 0.5 * sure);
            g.color *= 1.0 + 0.5 * clamp(slab.tone, -0.9, 0.9) * sure;
            // Close by the stone itself is rough, with dirt in every hollow.
            let bite = cracked * (1.0 - smoothstep(30.0, 160.0, dist)) * (1.0 - high_range);
            g.n = normalize(g.n + (g.n - s.n) * 1.1 * bite);
            g.color *= 1.0 + (smoothstep(0.25, 0.7, g.height) - 0.6) * 0.7 * bite;
        }
        g.open *= (1.0 - 0.55 * saturate(-cut * 0.9) * wall) * (1.0 - 0.5 * split);
        g.color *= 1.0 - select(0.7, 0.6, faint) * split;

        // Pale scars where rock has fallen away, still sharp and clean, and long dark streaks of
        // every width where water runs down the rest.
        var sizes = array(vec2f(1.0 / 512.0, 1.0 / 900.0), vec2f(1.0 / 32.0, 1.0 / 700.0), vec2f(1.0 / 256.0, 1.0 / 2300.0));
        var marks = vec3f(0.0);
        for (var i = 0; i < 3; i++) {
            let k = sizes[i];
            marks[i] = textureSampleGrad(ground_color, ground_sampler, side * k + f32(i) * 0.37, SNOW, side_dx * k, side_dy * k).a;
        }
        if high_range >= 0.5 {
            // A second size, so that the streaks of a wide wall do not repeat.
            let k = vec2f(1.0 / 83.0, 1.0 / 1100.0);
            marks.y = mix(marks.y, textureSampleGrad(ground_color, ground_sampler, side * k + 0.61, SNOW, side_dx * k, side_dy * k).a, 0.65);
        }
        // Broken along the beds and streaks, so no scar has a tidy outline.
        let scar = smoothstep(0.56, 0.63, marks.x * 0.62 + marks.y * 0.20 + low.y * 0.22 - split * 0.1) * wall;
        g.color = mix(g.color, vec3f(0.50, 0.40, 0.28) * (0.55 + 0.75 * g.height), 0.6 * scar);
        let run = (1.0 - smoothstep(0.38, 0.52, marks.y * 0.45 + marks.z * 0.55)) * wall * saturate(0.35 + moisture) * (1.0 - scar);
        g.color *= mix(vec3f(1.0), vec3f(0.40, 0.38, 0.40), run);
        g.rough = mix(g.rough, 0.28, run * moisture) * (1.0 - 0.25 * moisture * wall);
    }

    // What the river did to its bank, on top of everything lying there.
    var film = 0.0;
    if bar.here > 0.0 {
        // Under the river there is no film to mirror the sky, and the bed stays light enough to see.
        let above = smoothstep(-0.05, 0.0, in.rise);
        let soggy = bar.wet * (1.0 - bare) * mix(0.45, 1.0, above);
        g.color *= mix(vec3f(1.0), vec3f(0.34, 0.36, 0.38), soggy * (1.0 - 0.45 * bar.wrack));
        g.rough = mix(g.rough, 0.30, soggy);
        g.n = normalize(g.n + vec3f(bar.ripple * (1.0 - bar.stones) * (1.0 - bar.wrack), 0.0));
        // Water stands in the low spots of whatever is there, higher the nearer the river.
        film = smoothstep(-0.05, 0.07, bar.flood - g.height) * (1.0 - bare) * bar.here * above;
        g.n = normalize(mix(g.n, vec3f(0.0, 0.0, 1.0) + vec3f(s.n.xy * 0.1, 0.0), film * 0.95));
        g.rough = mix(g.rough, 0.07, film);
        g.color *= mix(vec3f(1.0), vec3f(0.62, 0.60, 0.55), film);
        g.open = mix(g.open, 1.0, film);
    }

    var mirror = 0.0;
    if coast > 0.0 && dist < 5000.0 {
        let inland = in.rise / FORESHORE;
        let left = surf_left(max(inland, 0.0), s.p.xy);
        // Damp for as long as the next wave comes in time, darker while water still runs out of it.
        let ragged = (patchy - 0.5) * 0.9 + (step_wide - 0.5) * 0.35;
        let reached = 1.0 - smoothstep(0.86, 1.12, in.rise + ragged * 0.22);
        let soaking = max(exp(-left / 11.0), 0.72 * reached) * coast;
        // Nothing lies loose where waves have combed it.
        g.n = normalize(mix(g.n, s.n, soaking * 0.9 * step(0.0, in.rise)));
        g.color *= mix(vec3f(1.0), vec3f(0.50, 0.50, 0.52), soaking);
        g.rough = mix(g.rough, 0.42, soaking);
        mirror = exp(-left / 3.4) * coast * smoothstep(-0.04, 0.02, in.rise);
        if in.rise < 0.0 && dist < 130.0 {
            // Light gathered by the waves above plays over the bed.
            let slide = vec2f(0.31, 0.17) * frame.time;
            let net = abs(blotches(Spot(s.p + vec3f(slide, 0.0), s.dx, s.dy, s.n, s.eye, s.sun, 0.0), 5.0) - blotches(Spot(s.p.yxz - vec3f(slide, 0.0), s.dx.yxz, s.dy.yxz, s.n, s.eye, s.sun, 0.0), 6.3));
            g.color *= mix(1.0, 0.72 + 1.5 * pow(1.0 - smoothstep(0.0, 0.16, net), 2.0), smoothstep(0.0, -0.5, in.rise) * (1.0 - smoothstep(1.5, 4.0, -in.rise)) * (1.0 - smoothstep(45.0, 130.0, dist)));
        } else if in.rise > 0.0 && dist < 160.0 {
            // What the highest waves carried up and left: weed and twigs in a wandering line, shells below it.
            let line = in.rise - 1.16 - ragged * 0.34;
            let older = in.rise - 1.72 - ragged * 0.55;
            let drift = blotches(s, 1.7);
            let heap = max(exp(-line * line / 0.0045) * smoothstep(0.36, 0.60, drift), 0.6 * exp(-older * older / 0.012) * smoothstep(0.50, 0.68, drift)) * coast;
            if heap > 0.02 {
                let weed = matter(s, LITTER, 1.6);
                let much = saturate(heap * 1.7 * smoothstep(0.25, 0.65, weed.height + 0.35 * heap));
                g = blend_matter(g, Matter(weed.color * vec3f(0.62, 0.56, 0.40), weed.n, weed.height, 0.8, weed.open, weed.sunny), much);
            }
            let strewn = (1.0 - smoothstep(0.10, 0.62, abs(in.rise - 1.02))) * smoothstep(0.50, 0.72, step_wide * 0.5 + drift * 0.5) * coast;
            if strewn > 0.02 && dist < 40.0 {
                let shells = matter(s, STONES, 0.9);
                let much = saturate(strewn * 1.4 * smoothstep(0.55, 0.8, shells.height)) * (1.0 - smoothstep(20.0, 40.0, dist));
                g = blend_matter(g, Matter(mix(vec3f(0.62, 0.56, 0.48), shells.color * 2.0, 0.35), shells.n, shells.height, 0.5, shells.open, shells.sunny), much);
            }
        }
        g.rough = mix(g.rough, 0.16, mirror);
    }

    // Wet ground is darker and shinier.
    let soaked = max(wet, rained) * (1.0 - coast) * (1.0 - bar.here) * (1.0 - crown) * (1.0 - snow) * (1.0 - 0.75 * green * (1.0 - bare));
    g.color *= mix(1.0, 0.55, soaked);
    g.rough = mix(g.rough, 0.24, soaked * 0.85);

    // Rivers from afar. Closer in, the real water surface lies over this.
    let level = tile_level(in.ids);
    let channel = saturate(0.5 - edge / soft) * step(e, 0.98) * clamp(150.0 / soft, 0.12, 1.0);
    let river = channel * select(select(0.0, m, level == RIVER_LEVEL), 1.0, level < RIVER_LEVEL);
    g.color = mix(g.color, vec3f(0.012, 0.020, 0.014), river);
    g.n = normalize(mix(g.n, vec3f(0.0, 0.0, 1.0), river));
    g.rough = mix(g.rough, 0.22, river);

    if max(away.bold, away.ice) > 0.0 {
        g = seen_from_afar(g, away, slope, fold, in.height_morph.x, moisture, snow, cover.z, crown, s.sun.z, dist);
    }
    let n = normalize(lie.eu * g.n.x + lie.ev * g.n.y + up * g.n.z);
    // Looking into the sun, a rare grain of snow at your feet catches it.
    var sparkle = 0.0;
    let into_sun = smoothstep(0.0, 0.7, -dot(v, frame.sun_dir));
    if snow > 0.4 && high_range > 0.5 && dist < 12.0 && into_sun > 0.0 && in.rise > 0.03 {
        let fine = exp2(clamp(ceil(log2(min(length(s.dx), length(s.dy)) * 1.1)), -8.0, -4.0));
        let grain = floor(s.p.xy / fine);
        let faces = normalize(vec3f(hash12(grain) - 0.5, hash12(grain + 91.0) - 0.5, 0.45 * hash12(grain + 53.0) + 0.02));
        let half_way = normalize(s.eye + s.sun);
        sparkle = smoothstep(0.9965, 0.9997, dot(faces, half_way)) * snow * into_sun * (1.0 - smoothstep(3.0, 12.0, dist));
    }
    let open = saturate(g.open * (1.0 - 0.9 * max(hollow, 0.0)));
    let sunlight = frame.sun_illuminance * warm_sun() * sun_transmittance(in.pos) * shadow_at(in.pos, ground) * cloud_shadow(in.pos);
    // The ground's own shape decides whether light arrives at all, the detail how much.
    let facing = saturate(dot(n, frame.sun_dir)) * smoothstep(-0.05, 0.12, dot(ground, frame.sun_dir));
    let direct = sunlight * (g.color / 3.14159 * facing * mix(1.0, open, 0.35) * g.sunny + specular(n, v, frame.sun_dir, g.rough, 0.04) * step(0.0, dot(ground, frame.sun_dir)) + sparkle * 0.5);
    // No leaves hang over frozen ground. Only the lander shades it, close by.
    var open_sky = 1.0;
    if frozen < 1.0 || dist < 25.0 { open_sky = sky_open(in.pos); }
    var around = g.color / 3.14159 * (sky_irradiance(in.pos, n) * open_sky + glow_light(in.pos, n) + night_from_afar(up, n)) * open;
    if river > 0.0 {
        let shine = 0.02 + 0.98 * pow(1.0 - saturate(dot(v, up)), 5.0);
        around += sky_radiance(reflect(-v, up)) * shine * river;
    }
    if film > 0.01 || bar.wet > 0.2 {
        // Puddles and wet silt mirror the sky, and low down the dark trees across the river.
        let nv = saturate(dot(n, v));
        let shine = (0.02 + 0.98 * pow(1.0 - nv, 5.0)) * mix(0.27 * max(bar.wet - 0.2, 0.0) * smoothstep(-0.05, 0.0, in.rise) * (1.0 - bare), 1.0, film);
        let ray = reflect(-v, n);
        let mirrored = normalize(ray + up * max(0.02 - dot(ray, up), 0.0));
        let trees = 1.0 - smoothstep(0.16, 0.46, dot(mirrored, up));
        around = mix(around, mix(sky_radiance(mirrored), sky_irradiance(in.pos, up) * vec3f(0.020, 0.032, 0.016), trees * 0.8), shine);
    }
    if mirror > 0.01 {
        // Sand a wave has just left mirrors the sky.
        let level = normalize(mix(n, up, 0.7));
        let nv = saturate(dot(level, v));
        let ray = reflect(-v, level);
        let mirrored = normalize(ray + up * max(0.02 - dot(ray, up), 0.0));
        around = mix(around, sky_radiance(mirrored), (0.03 + 0.97 * pow(1.0 - nv, 5.0)) * 0.85 * mirror);
    }
    let total = direct + around;
    let share = dot(around, vec3f(0.3, 0.6, 0.1)) / max(dot(total, vec3f(0.3, 0.6, 0.1)), 1e-6);
    return vec4f(total, share);
}
