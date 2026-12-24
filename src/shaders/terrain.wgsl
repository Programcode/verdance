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
    let small = blotches(s, 4.0) * 0.6 + patchy * 0.4;
    let shore = max(1.0 - smoothstep(0.2, 1.6, -depth + uneven * 1.2), 1.0 - smoothstep(1.0, 9.0, edge + uneven * 9.0));
    let bank = shore * smoothstep(0.30, 0.55, small + shore * 0.35);
    let seep = 1.0 - smoothstep(2.0, 16.0, edge + uneven * 12.0);
    let wet = saturate(max(max(1.0 - smoothstep(0.0, 0.7, -depth + uneven * 0.4), seep), (moisture - 0.45) * 2.4 * (1.15 - small) + hollow * 0.5));

    // How much there is of everything, from the ground up: mud, what falls and grows on it, then
    // stones, sand, rock and snow.
    let damp = smoothstep(0.35, 0.65, moisture);
    let shed = max(forest * 1.3, damp * 0.75);
    // Between living plants the earth is never swept clean: dead leaves and a film of green lie there.
    let alive = (1.0 - cover.z) * (1.0 - shore) * smoothstep(0.15, 0.40, moisture) * (1.0 - smoothstep(60.0, 140.0, dist));
    let litter = saturate(shed * 1.5 - 0.55 + 0.75 * alive + (small - 0.5) * 2.4 - shore);
    // Roots push through under the trees, in tangles with clear ground between.
    let tangle = saturate(max(forest, damp * 0.6) * smoothstep(0.40, 0.60, blotches(s, 32.0) * 0.6 + patchy * 0.4) * 1.3) * (1.0 - smoothstep(60.0, 140.0, dist));
    // Moss takes the high spots and leaves the rest bare. Ragged at the edge: a last pattern a hand
    // wide decides each tuft.
    let tuft = blotches(s, 1.0) - 0.5;
    let green = saturate((small - 0.54) * 3.2 + tuft * 1.3 + (moisture - 0.5) * 0.8 + uneven * 0.8 + 0.7 * alive - shore * 0.8 - hollow) * 0.9;
    let pebbles = bank * (1.0 - cover.z) * step(depth, 60.0);
    let bare = saturate(max(cover.x * 1.15 - 0.1, smoothstep(0.17, 0.36, steep)) + uneven * 0.35 * step(0.02, cover.x + steep));
    let ledge = bare * saturate(smoothstep(0.55, 0.9, s.n.z) * moisture * 1.5 + hollow * 0.4 + uneven + tuft * 0.5 - 0.35) * (1.0 - cover.y);
    // Distant forest is the tops of its trees.
    let painted = smoothstep(CANOPY_NEAR, CANOPY_FAR, dist);
    let crown = saturate((forest * 1.25 - 0.2) * 2.2 - 0.4) * painted;
    let snow = saturate(cover.y * 1.4 + uneven * 0.5 * step(0.01, cover.y)) * (1.0 - smoothstep(0.25, 0.45, steep));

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
    let low_amounts = vec4f(1.0, litter, tangle, green);
    let middle_amounts = vec4f(pebbles, cover.z, bare, bare * grown);
    let high_amounts = vec4f(ledge, crown, crown * 0.5, snow);
    // From the top down, find the first layer that still shows.
    var first = 11;
    var seen = 1.0;
    for (; first > 0; first--) {
        seen *= 1.0 - pick_amount(first, low_amounts, middle_amounts, high_amounts);
        if seen < 0.01 {
            break;
        }
    }
    let dry = saturate(1.0 - moisture * 1.9 + uneven * 0.5);
    var g: Matter;
    for (var i = first; i < 12; i++) {
        let amount = pick_amount(i, low_amounts, middle_amounts, high_amounts);
        if amount <= 0.004 && i > first {
            continue;
        }
        var layer = Layer(SOIL, 2.0, amount, false, plain);
        switch i {
            case 1: { layer.material = LITTER; }
            case 2: { layer.material = ROOTS; layer.period = 8.0; }
            case 3, 8: { layer.material = MOSS; layer.tint = mossy; }
            case 4: { layer.material = STONES; }
            case 5: { layer.material = SAND; }
            case 6: { layer.material = ROCK; layer.period = block; }
            case 7: { layer.material = ROCK; layer.period = min(block * 4.0, 4096.0); layer.turned = true; }
            case 9: { layer.material = CANOPY; layer.period = 128.0; layer.tint = leafy; }
            case 10: { layer.material = CANOPY; layer.period = 256.0; layer.turned = true; layer.tint = leafy; }
            case 11: { layer.material = SNOW; layer.period = 4.0; }
            default: {}
        }
        var at = s;
        if layer.turned {
            at = Spot(s.p.yxz, s.dx.yxz, s.dy.yxz, s.n.yxz, s.eye.yxz, s.sun.yxz, 0.0);
        }
        var b = matter(at, layer.material, layer.period);
        if layer.turned {
            b.n = b.n.yxz;
        }
        b.color *= layer.tint;
        if i <= 3 {
            // Dry country bleaches to straw and dust.
            b.color = mix(b.color, vec3f(0.25, 0.245, 0.07) * (0.55 + 0.9 * b.height), dry * 0.85) * (0.75 + 0.5 * broad);
        }
        if i == first {
            g = b;
            continue;
        }
        var share = cover_share(g, b, layer.amount);
        if i == 2 {
            // Only the roots themselves, not the earth they were drawn with.
            share = saturate(tangle * 1.6 * smoothstep(0.25, 0.6, b.height + tangle * 0.35));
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
    // Rock grown large is only a hint of shape.
    g.n = normalize(mix(g.n, s.n, bare * saturate(octave * 0.12)));

    let wall = bare * smoothstep(0.12, 0.45, steep) * (1.0 - snow);
    if wall > 0.01 {
        // The cliff is laid down in beds. Hard ones stand out as ledges, soft ones are cut back.
        // They tilt and sag from one end of a wall to the other.
        let bed = s.p.z + (wide_noise(whole, 6100.0) - 0.5) * 420.0 + (wide_noise(whole, 1300.0) - 0.5) * 60.0 + (wide_noise(whole, 170.0) - 0.5) * 16.0 + (broad - 0.5) * 12.0;
        let grain = max(footprint, 0.05);
        let low = strata(bed, grain);
        // Seen face on: along the wall, and up it.
        let facing_u = abs(s.n.x) > abs(s.n.y);
        let side = select(s.p.xz, s.p.yz, facing_u);
        let side_dx = select(s.dx.xz, s.dx.yz, facing_u);
        let side_dy = select(s.dy.xz, s.dy.yz, facing_u);
        // Ledges break off and wear away, so none runs on for long.
        let along = vec2f(1.0 / 230.0, 1.0 / 110.0);
        let worn = smoothstep(0.42, 0.66, textureSampleGrad(ground_color, ground_sampler, side * along, SNOW, side_dx * along, side_dy * along).a);
        let cut = (strata(bed + grain, grain).x - low.x) / grain * mix(0.12, 1.0, worn);
        g.n = normalize(g.n + vec3f(-0.25 * cut * normalize(s.n.xy + 1e-4), -cut) * wall);
        g.color *= mix(vec3f(1.0), mix(vec3f(0.66, 0.60, 0.58), vec3f(1.22, 1.10, 0.98), low.y), wall);
        // Under a ledge it is dark, and joints split the hard beds into blocks.
        let split = joints(s, bed, grain) * wall;
        g.open *= (1.0 - 0.55 * saturate(-cut * 0.9) * wall) * (1.0 - 0.5 * split);
        g.color *= 1.0 - 0.6 * split;

        // Pale scars where rock has fallen away, still sharp and clean, and long dark streaks of
        // every width where water runs down the rest.
        var sizes = array(vec2f(1.0 / 512.0, 1.0 / 900.0), vec2f(1.0 / 32.0, 1.0 / 700.0), vec2f(1.0 / 256.0, 1.0 / 2300.0));
        var marks = vec3f(0.0);
        for (var i = 0; i < 3; i++) {
            let k = sizes[i];
            marks[i] = textureSampleGrad(ground_color, ground_sampler, side * k + f32(i) * 0.37, SNOW, side_dx * k, side_dy * k).a;
        }
        // Broken along the beds and streaks, so no scar has a tidy outline.
        let scar = smoothstep(0.56, 0.63, marks.x * 0.62 + marks.y * 0.20 + low.y * 0.22 - split * 0.1) * wall;
        g.color = mix(g.color, vec3f(0.50, 0.40, 0.28) * (0.55 + 0.75 * g.height), 0.6 * scar);
        let run = (1.0 - smoothstep(0.38, 0.52, marks.y * 0.45 + marks.z * 0.55)) * wall * saturate(0.35 + moisture) * (1.0 - scar);
        g.color *= mix(vec3f(1.0), vec3f(0.40, 0.38, 0.40), run);
        g.rough = mix(g.rough, 0.28, run * moisture) * (1.0 - 0.25 * moisture * wall);
    }

    // Wet ground is darker and shinier.
    let soaked = wet * (1.0 - crown) * (1.0 - snow) * (1.0 - 0.75 * green * (1.0 - bare));
    g.color *= mix(1.0, 0.55, soaked);
    g.rough = mix(g.rough, 0.24, soaked * 0.85);

    // Rivers from afar. Closer in, the real water surface lies over this.
    let level = tile_level(in.ids);
    let channel = saturate(0.5 - edge / soft) * step(e, 0.98) * clamp(150.0 / soft, 0.12, 1.0);
    let river = channel * select(select(0.0, m, level == RIVER_LEVEL), 1.0, level < RIVER_LEVEL);
    g.color = mix(g.color, vec3f(0.012, 0.020, 0.014), river);
    g.n = normalize(mix(g.n, vec3f(0.0, 0.0, 1.0), river));
    g.rough = mix(g.rough, 0.22, river);

    let n = normalize(lie.eu * g.n.x + lie.ev * g.n.y + up * g.n.z);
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
