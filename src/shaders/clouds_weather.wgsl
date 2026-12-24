// Paints the planet's weather once at startup: a coarse map of the whole globe
// and a fine map around the landmark, both from the same function.
//   r: how much of the sky is cloud
//   g: 0 flat sheets, 0.5 heaped, 1 towering
//   b: thin high cloud
//   a: how ragged and dry the cloud is

struct Paint {
    site: vec4f,
    // w: kilometres from the landmark to the landing spot
    east: vec4f,
    north: vec4f,
    // x: 0 the globe, 1 the landmark's map, 2 the storm's. y: planet radius. zw: direction of the descent in the site's east/north plane
    mode: vec4f,
    // The same for the great storm. storm.w: half width of the map being painted, metres
    storm: vec4f,
    storm_east: vec4f,
    storm_north: vec4f,
};
@group(0) @binding(0) var<uniform> paint: Paint;
@group(0) @binding(1) var weather_out: texture_storage_2d_array<rgba8unorm, write>;
// How far winds have carried the air at each place.
@group(0) @binding(2) var flow_out: texture_storage_2d_array<rgba16float, write>;
@group(0) @binding(3) var flow_map: texture_cube<f32>;
@group(0) @binding(4) var flow_sampler: sampler;
@group(0) @binding(5) var weather_in: texture_2d_array<f32>;

// 1 below `lo`, 0 above `hi`. smoothstep with swapped edges is undefined on some graphics cards.
fn falling(lo: f32, hi: f32, x: f32) -> f32 {
    return 1.0 - smoothstep(lo, hi, x);
}

fn scramble(v: vec3u) -> vec3u {
    var p = v * 1664525u + 1013904223u;
    p.x += p.y * p.z; p.y += p.z * p.x; p.z += p.x * p.y;
    p ^= p >> vec3u(16u);
    p.x += p.y * p.z; p.y += p.z * p.x; p.z += p.x * p.y;
    return p;
}

fn random3(c: vec3i) -> vec3f {
    return vec3f(scramble(bitcast<vec3u>(c)) >> vec3u(8u)) / 16777216.0;
}

fn noise(p: vec3f) -> f32 {
    let c = vec3i(floor(p));
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    var v: array<f32, 8>;
    for (var i = 0; i < 8; i++) {
        let o = vec3i(i & 1, (i >> 1) & 1, i >> 2);
        v[i] = dot(random3(c + o) * 2.0 - 1.0, f - vec3f(o));
    }
    let x0 = mix(vec4f(v[0], v[2], v[4], v[6]), vec4f(v[1], v[3], v[5], v[7]), u.x);
    let y0 = mix(x0.xz, x0.yw, u.y);
    return mix(y0.x, y0.y, u.z);
}

const TURN: mat3x3f = mat3x3f(0.0, 0.8, 0.6, -0.8, 0.36, -0.48, -0.6, -0.48, 0.64);

fn fbm(p: vec3f, octaves: i32) -> f32 {
    var q = p;
    var sum = 0.0;
    var amp = 1.0;
    for (var i = 0; i < octaves; i++) {
        sum += noise(q) * amp;
        q = TURN * q * 2.03 + 17.3;
        amp *= 0.54;
    }
    return sum;
}

fn fbm3(p: vec3f, octaves: i32) -> vec3f {
    return vec3f(fbm(p, octaves), fbm(p + 41.7, octaves), fbm(p - 23.1, octaves));
}

// Distance to the nearest cell centre and to the border between cells.
fn cells(p: vec3f) -> vec2f {
    let c = vec3i(floor(p));
    let f = fract(p);
    var a = 9.0;
    var b = 9.0;
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let o = vec3i(x, y, z);
                let d = length(vec3f(o) + random3(c + o) - f);
                b = min(b, max(a, d));
                a = min(a, d);
            }
        }
    }
    return vec2f(a, b - a);
}

fn turn_about(v: vec3f, axis: vec3f, angle: f32) -> vec3f {
    let s = sin(angle);
    let c = cos(angle);
    return v * c + cross(axis, v) * s + axis * dot(axis, v) * (1.0 - c);
}

// Ahead of and beside the landmark, in planet radii: x towards the arriving player, y to their right.
fn on_ground(at: vec2f) -> vec3f {
    let along = paint.mode.zw;
    let p = along * at.x + vec2f(-along.y, along.x) * at.y;
    return paint.east.xyz * p.x + paint.north.xyz * p.y;
}

struct Storms { dir: vec3f, cloud: f32, clear: f32, high: f32 };

// Winds the pattern up around each storm and adds its arms.
fn storms(dir: vec3f) -> Storms {
    var out = Storms(dir, 0.0, 0.0, 0.0);
    for (var i = 0; i < 15; i++) {
        let r = random3(vec3i(i, 77, 5));
        let side = select(-1.0, 1.0, (i & 1) == 0);
        let lat = side * mix(0.62, 1.05, r.y);
        let lon = (f32(i) + r.x * 0.8) * 6.2832 / 14.0 * 2.0;
        var center = vec3f(cos(lat) * sin(lon), sin(lat), cos(lat) * cos(lon));
        var size = mix(0.13, 0.24, r.z);
        if i == 14 {
            // One the player always sees from the opening orbit, clear of the landmark.
            center = normalize(paint.site.xyz + on_ground(vec2f(-0.015, -0.15)));
            size = 0.085;
        } else if dot(center, paint.site.xyz) > 0.86 {
            continue;
        }
        let spin = select(-1.0, 1.0, center.y > 0.0);
        let d = length(dir - center) / size;
        if d > 3.0 { continue; }
        let fade = falling(1.2, 3.0, d);
        out.dir = turn_about(out.dir, center, spin * 3.4 * exp(-d * 1.5) * fade);
        // Two arms on a logarithmic spiral, the leading one much heavier.
        let e = normalize(cross(vec3f(0.0, 1.0, 0.0), center));
        let n = cross(center, e);
        let v = dir - center;
        let rough = fbm(dir * 9.0 + f32(i), 4) * 0.55;
        let a = atan2(dot(v, n), dot(v, e)) * spin + 2.1 * log(d + 0.06) + rough * 1.3;
        let reach = falling(0.5, 2.4, d + rough * 0.5);
        let arm = pow(0.5 + 0.5 * cos(a + r.x * 6.0), 2.2) + 0.45 * pow(0.5 + 0.5 * cos(a + r.x * 6.0 + 2.8), 5.0);
        let core = falling(0.12, 0.5, d) * smoothstep(0.015, 0.05, d);
        out.cloud = max(out.cloud, max(arm * reach, core) * 1.1);
        out.clear = max(out.clear, reach * (1.0 - clamp(arm, 0.0, 1.0)) * 0.8);
        out.high = max(out.high, arm * falling(1.0, 2.9, d) * smoothstep(0.1, 0.6, d));
    }
    return out;
}

fn hump(x: f32, center: f32, width: f32) -> f32 {
    let d = (x - center) / width;
    return exp(-d * d);
}

fn weather(dir: vec3f, extra: i32) -> vec4f {
    let s = storms(dir);
    let bend = fbm3(s.dir * 2.6, 4);
    let q = s.dir + bend * 0.13;
    let lat = asin(clamp(dir.y, -1.0, 1.0)) + bend.y * 0.16;
    let wet = hump(lat, 0.07, 0.13);
    let dry = max(hump(lat, 0.42, 0.17), hump(lat, -0.4, 0.17));
    let stormy = smoothstep(0.55, 0.8, abs(lat));

    // Storms wind up only the broad pattern. Detail sampled in wound-up space would shear into
    // parallel streaks, so everything finer forms where it stands, folded by its own small eddies.
    let still = dir + bend * 0.13;
    let curl = fbm3(still * 9.0, 4 + extra);
    let eddy = fbm3(still * 34.0 + curl * 0.8, 4 + extra);
    let broad = fbm(q * 3.1 + 5.0, 5) * 1.25;
    let streaks = fbm((q + curl * 0.05) * vec3f(8.0, 15.0, 8.0), 4);
    let folded = still + curl * 0.03 + eddy * 0.012;
    let lumps = fbm(folded * 30.0, 6 + extra);
    // Only the fine map can hold these: clumps and lanes a few kilometres across.
    var clumps = 0.0;
    if extra > 0 { clumps = fbm(folded * 390.0, 5); }
    let front = 1.0 - abs(fbm((q + curl * 0.02) * 4.3 + 9.0, 4)) * 2.6;

    var c = 0.22 + broad * 0.8 + streaks * 0.65 + lumps * 0.5;
    c += wet * 0.2 + stormy * 0.14 - dry * 0.2;
    c += smoothstep(0.62, 1.0, front) * 0.3 * (1.0 - dry);
    c = mix(c, c * 0.45, s.clear);
    c = max(c, s.cloud * (0.78 + lumps * 0.6));

    // Cool seas under dry air grow a quilt of open and closed cells.
    let quilt = smoothstep(0.0, 0.3, dry * 0.5 + fbm(dir * 2.6 - 4.0, 4) * 1.1 - 0.42) * (1.0 - clamp(s.cloud * 2.0 + s.clear, 0.0, 1.0));
    if quilt > 0.0 {
        let k = cells((dir + curl * 0.004) * 175.0);
        let closed = smoothstep(0.02, 0.3, k.y);
        let open = falling(0.05, 0.34, k.y);
        let which = smoothstep(-0.12, 0.12, fbm(dir * 7.0 + 3.0, 4));
        c = mix(c, 0.12 + mix(open * 0.6, closed * 0.62, which) + lumps * 0.6 + broad * 0.5, quilt * 0.8);
    }

    // The first view from orbit looks across this country: keep it broken.
    let stormy_c = c;
    let away = dir - paint.site.xyz;
    let here = vec2f(dot(away, on_ground(vec2f(1.0, 0.0))), dot(away, on_ground(vec2f(0.0, 1.0))));
    let country = hump(length(here - vec2f(0.08, 0.0)), 0.0, 0.2);
    c -= country * 0.3;
    // Open water on the way in, on the left.
    c -= hump(length((here - vec2f(0.075, -0.07) + curl.xy * 0.02) / vec2f(1.3, 1.0)), 0.0, 0.05) * 0.75;
    // A front beyond the ridge: a long tall band with clean dry air behind it.
    let line = here.x + 0.052 + here.y * 0.35 + 1.3 * here.y * here.y + curl.x * 0.012 + bend.x * 0.01;
    let wall = hump(line, 0.0, 0.0085) * country;
    c = mix(c, 1.0 + streaks * 0.5 + lumps * 0.4, wall * 0.9);
    c -= hump(line, 0.03, 0.016) * country * 0.5 + hump(line, -0.026, 0.012) * country * 0.35;
    // The storm keeps its own shape.
    c = mix(c, stormy_c, clamp(s.cloud * 1.6 + s.clear, 0.0, 1.0));
    // Air is either cloudy or not: steepen what lies between, so decks end in crisp shores
    // with a few loose heaps beyond them.
    let deck = smoothstep(0.34, 0.5, c + clumps * 0.12);
    c = mix(max(c - 0.14, 0.0) * 0.9, 0.55 + 0.38 * tanh((c - 0.45) * 1.7), deck);
    // Even a full overcast has thin places and cracks.
    c += deck * ((lumps + eddy.x) * 0.3 + clumps * 0.3 - 0.3 * smoothstep(0.88, 1.0, 1.0 - abs(eddy.y + clumps * 0.2) * 1.2));

    let deep = clamp(wet * 0.75 + s.cloud * 0.45 + stormy * 0.2 + lumps * 0.8 + 0.22, 0.0, 1.0);
    // Some decks are smooth sheets, others are heaped.
    let heaped = smoothstep(-0.12, 0.22, fbm(still * 17.0 + 21.0, 4) + s.cloud * 0.3);
    let kind = max(mix(deep * heaped, 0.05, quilt * 0.8) * smoothstep(0.15, 0.7, c) + mix(0.03, 0.12, heaped), wall * (0.8 + lumps * 0.5));
    let wind = fbm((q + curl * 0.05 + eddy * 0.008) * vec3f(6.0, 11.0, 6.0) + 31.0, 6 + extra);
    let high = clamp(wind * 1.5 + broad * 0.5 + s.high * 0.55 + wet * 0.15 - dry * 0.15 - country * 0.4, 0.0, 1.0);
    let ragged = clamp(0.5 + fbm(q * 14.0 + 2.0, 4) * 0.9 + s.clear * 0.3, 0.0, 1.0);
    return vec4f(clamp(c, 0.0, 1.0), clamp(kind, 0.0, 1.0), high, ragged);
}

// The world's storms: latitude, longitude, size in planet radii and strength of the spin.
// Wide slow ones ride the westerlies, small tight ones with an eye live nearer the equator.
const LOWS: array<vec4f, 22> = array<vec4f, 22>(
    vec4f(0.86, 0.35, 0.15, 3.5), vec4f(0.98, 1.45, 0.12, 4.0), vec4f(0.76, 2.35, 0.17, 3.2),
    vec4f(1.02, 3.10, 0.13, 3.7), vec4f(0.84, 4.05, 0.16, 3.5), vec4f(0.95, 5.00, 0.12, 4.1),
    vec4f(0.78, 5.75, 0.15, 3.1),
    vec4f(-0.82, 0.10, 0.16, 3.5), vec4f(-0.98, 0.95, 0.12, 4.1), vec4f(-0.78, 1.75, 0.17, 3.3),
    vec4f(-0.94, 2.60, 0.13, 3.8), vec4f(-0.80, 3.45, 0.16, 3.5), vec4f(-1.00, 4.20, 0.12, 4.0),
    vec4f(-0.76, 4.95, 0.17, 3.2), vec4f(-0.92, 5.80, 0.14, 3.7),
    vec4f(0.29, 0.75, 0.055, 4.0), vec4f(0.33, 2.80, 0.06, 4.0), vec4f(0.27, 4.55, 0.05, 4.0),
    vec4f(-0.28, 1.30, 0.055, 4.0), vec4f(-0.33, 3.90, 0.06, 4.0), vec4f(-0.26, 5.45, 0.05, 4.0),
    vec4f(1.22, 2.20, 0.12, 2.8));

fn low_center(low: vec4f) -> vec3f {
    return vec3f(cos(low.x) * sin(low.y), sin(low.x), cos(low.x) * cos(low.y));
}

// Eddies: air slides along the contours of a slowly varying height.
fn eddy_wind(dir: vec3f, scale: f32) -> vec3f {
    let e = 0.02;
    let q = dir * scale;
    let h = noise(q);
    let slope = vec3f(noise(q + vec3f(e, 0.0, 0.0)), noise(q + vec3f(0.0, e, 0.0)), noise(q + vec3f(0.0, 0.0, e))) - h;
    return cross(dir, slope / e);
}

struct Lows { cloud: f32, share: f32, high: f32, strands: f32 };

// How far round from the middle of an arm, -pi to pi.
fn round_from(turn: f32) -> f32 {
    return (fract(turn / 6.28318 + 0.5) - 0.5) * 6.28318;
}

// The storms themselves, at the full detail of the map: one long arm that curls into a solid core,
// a shorter one across from it, and dry air drawn in between.
fn lows(dir: vec3f) -> Lows {
    var out = Lows(0.0, 0.0, 0.0, 0.0);
    for (var i = 0; i < 22; i++) {
        let center = low_center(LOWS[i]);
        let away = dir - center;
        let wide = length(away) / LOWS[i].z;
        if wide > 3.8 { continue; }
        let tight = LOWS[i].z < 0.07;
        let e = normalize(cross(vec3f(0.0, 1.0, 0.0), center));
        // The arms bend a little and fray a lot, or they would look drawn with a compass.
        let q = dir * 0.85 / LOWS[i].z + f32(i) * 3.0;
        let bent = fbm(q, 2);
        let fine = fbm(q * 4.0, 6);
        let d = max(wide + bent * 0.25, 0.001);
        let around = atan2(dot(away, cross(center, e)), dot(away, e)) * sign(center.y);
        let wound = log(d + 0.15);
        let turn = around + select(2.6, 3.6, tight) * wound + bent * 0.7 + f32(i) * 1.7;
        let long_arm = round_from(turn + fine * 0.45) / mix(1.5, 0.75, smoothstep(0.5, 2.6, d));
        let short_arm = round_from(turn + fine * 0.45 - 2.9) / 0.5;
        var cloud = exp(-long_arm * long_arm) * falling(1.7, 3.2, d + fine * 0.8);
        cloud = max(cloud, exp(-short_arm * short_arm) * falling(1.0, 2.0, d + fine * 0.8) * smoothstep(0.4, 0.9, d) * 0.7);
        cloud = max(cloud, falling(0.1, 0.55, d + fine * 0.5));
        // Tight storms are a solid disc with an eye.
        if tight { cloud = max(cloud, falling(0.5, 1.2, d + fine * 0.4)) * smoothstep(0.07, 0.17, d); }
        let reach = falling(1.9, 3.2, d + fine * 0.8);
        if reach > out.share {
            // Strands that run along the arms: fine across, long the other way.
            let s = turn + fine * 0.3;
            let strands = fbm(vec3f(cos(s) * 2.8, sin(s) * 2.8, f32(i) * 5.0) + wound, 3) * smoothstep(0.1, 0.6, d);
            out = Lows(cloud, reach, exp(-long_arm * long_arm * 0.6) * falling(1.0, 3.4, d), strands);
        }
    }
    return out;
}

// Follow the air at `dir` back to where it was before the storms wound it up.
fn follow_back(start: vec3f) -> vec4f {
    let steps = 28;
    let dt = 1.0 / f32(steps);
    var dir = start;
    for (var n = 0; n < steps; n++) {
        let lat = dir.y;
        // Trade winds blow west, higher latitudes blow east.
        let zonal = 0.55 * smoothstep(0.4, 0.75, abs(lat)) - 0.4 * falling(0.1, 0.45, abs(lat));
        var turn = vec3f(0.0, zonal, 0.0);
        for (var i = 0; i < 22; i++) {
            let c = low_center(LOWS[i]);
            let d = length(dir - c) / LOWS[i].z;
            if d > 6.0 { continue; }
            turn += c * sign(c.y) * LOWS[i].w / pow(1.0 + d * d * 1.6, 1.5);
        }
        // Little curls near the equator, where the ground turns too slowly under the air.
        let curls = mix(0.4, 1.0, smoothstep(0.15, 0.5, abs(lat)));
        let wind = cross(turn, dir) + (eddy_wind(dir, 2.4) * 0.22 + eddy_wind(dir + 7.0, 7.0) * 0.035) * curls;
        dir = normalize(dir - wind * dt);
    }
    return vec4f(dir - start, 0.0);
}

// Weather to be read from space: moist and dry air from different latitudes, wound together.
fn world_weather(dir: vec3f) -> vec4f {
    let flow = textureSampleLevel(flow_map, flow_sampler, dir, 0.0);
    let from_dir = normalize(dir + flow.xyz);
    // Where the winds have pulled the air out thinnest, only hairlines would be left of the pattern.
    let side = normalize(cross(dir, vec3f(0.31, 0.9, 0.3)));
    let gap = 0.012;
    let a = textureSampleLevel(flow_map, flow_sampler, dir + side * gap, 0.0).xyz - flow.xyz + side * gap;
    let b = textureSampleLevel(flow_map, flow_sampler, dir + cross(dir, side) * gap, 0.0).xyz - flow.xyz + cross(dir, side) * gap;
    let whole = mix(0.25, 1.0, falling(3.0, 8.0, length(vec2f(length(a), length(b))) / gap));
    let low = lows(dir);
    let lift = low.cloud * low.share;
    let bend = fbm(from_dir * 2.3 + 11.0, 4);
    let lat = asin(clamp(from_dir.y, -1.0, 1.0)) + bend * 0.22;
    let here = asin(clamp(dir.y, -1.0, 1.0));
    let tropics = hump(lat, 0.09, 0.13);
    let dry = max(hump(lat, 0.46, 0.17), hump(lat, -0.43, 0.17));
    let mild = smoothstep(0.62, 0.8, abs(lat)) * falling(1.0, 1.35, abs(lat));

    // Few octaves: winding draws the pattern out, and fine detail would turn into threads.
    let tongues = fbm(from_dir * vec3f(3.6, 6.0, 3.6) + 3.0, 4) * whole;
    let threads = fbm(from_dir * vec3f(11.0, 17.0, 11.0), 3) * whole;
    let curl = fbm3(dir * 17.0, 4);
    let still = dir + curl * 0.012;
    let lumps = fbm(still * 26.0, 7);

    var c = 0.32 + tongues * 1.15 + threads * 0.32 + lumps * mix(0.2, 0.95, smoothstep(-0.3, 0.35, fbm(dir * 4.0 + 13.0, 3)));
    c += tropics * 0.22 + mild * 0.16 - dry * 0.42;
    // Dry slots stay clean and arms stay whole, so that a storm reads as a spiral.
    c = mix(c, 0.05 + low.cloud * (0.76 + low.strands * 0.42) + lumps * 0.32, low.share * 0.95);

    // Cool seas under dry air: a loose quilt, in patches and never in rows.
    let quilt = smoothstep(0.02, 0.45, dry * 0.45 + fbm(from_dir * vec3f(2.6, 5.0, 2.6) - 4.0, 4) * 1.1 + lumps * 0.4 - 0.46) * (1.0 - low.share);
    if quilt > 0.0 {
        let k = cells((still + curl * 0.006) * 150.0);
        c = mix(c, 0.08 + smoothstep(0.02, 0.34, k.y) * 0.4 + lumps * 0.85 + tongues * 0.7, quilt * 0.75);
    }

    // Crisp shores, thin places inside.
    let deck = smoothstep(0.34, 0.52, c);
    c = mix(max(c - 0.17, 0.0) * 0.8, 0.5 + 0.4 * tanh((c - 0.44) * 1.5), deck);
    c += deck * mix(lumps * 0.42 + threads * 0.25, lumps * 0.32 + low.strands * 0.25, low.share);

    let heaped = smoothstep(-0.12, 0.22, fbm(dir * 17.0 + 21.0, 4) + tropics * 0.4);
    let kind = clamp((0.2 + tropics * 0.5 + lift * 0.3 + lumps * 0.6) * heaped, 0.0, 1.0) * smoothstep(0.15, 0.7, c) + mix(0.03, 0.12, heaped);
    let high = clamp((fbm(from_dir * vec3f(5.0, 9.0, 5.0) + 31.0, 2) * whole + fbm(still * 12.0 + 5.0, 5) * 0.55) * 1.3 + low.high * low.share * 0.35 + tropics * 0.15 - dry * 0.2, 0.0, 1.0);
    let ragged = clamp(0.5 + fbm(dir * 14.0 + 2.0, 4) * 0.9, 0.0, 1.0);
    return clamp(vec4f(c, kind, high, ragged), vec4f(0.0), vec4f(1.0));
}

// The country around the landmark keeps the weather it was given. The world's begins beyond its horizon.
fn all_weather(dir: vec3f, extra: i32) -> vec4f {
    let away = length(dir - paint.site.xyz) + fbm(dir * 6.0 - 3.0, 4) * 0.12;
    let world = smoothstep(0.42, 0.62, away);
    if world <= 0.0 { return weather(dir, extra); }
    if world >= 1.0 { return world_weather(dir); }
    return mix(weather(dir, extra), world_weather(dir), world);
}

// The clean break over the landmark. Without it the ridge could be under anything.
fn open_break(base: vec4f, dir: vec3f) -> vec4f {
    if dot(dir, paint.site.xyz) < 0.99 { return base; }
    let r = paint.mode.y;
    let at = vec2f(dot(dir, paint.east.xyz), dot(dir, paint.north.xyz)) * r / 1000.0;
    let along = paint.mode.zw;
    // Kilometres along and across the way down. The opening reaches further towards the player.
    var p = vec2f(dot(at, along), dot(at, vec2f(-along.y, along.x)));
    let w = dir * r / 1000.0;
    p += vec2f(fbm(w / 26.0, 5), fbm(w / 26.0 + 9.0, 5)) * 13.0;
    p.x += 1.0;
    let d = length(p / vec2f(36.0, 37.0));
    let bank = smoothstep(0.93, 1.07, d);
    let bands = fbm(vec3f(w.x + w.y, w.y * 2.2, w.z) / 34.0 - 7.0, 5);
    let far = smoothstep(1.5, 3.2, d + bands * 1.2);

    // A solid deck around the opening, tallest at its rim, so the edge reads from space.
    let rolls = fbm(w / 11.0 + 3.0, 5);
    var deck = base;
    deck.r = 0.9 + rolls * 0.4 + bands * 0.4;
    deck.g = 0.36 + hump(d, 1.22, 0.25) * 0.36 + rolls * 0.45 + bands * 0.5;
    // The greatest height differs from place to place, or the tallest towers get flat tops.
    let turrets = fbm(w / 4.6 + 4.0, 2);
    deck.g = min(deck.g, 0.97 + turrets * 0.45);
    // High cloud keeps to one patch beyond the ridge on the right, towards the light.
    let patch_at = vec2f(dot(at, along) + 30.0, dot(at, vec2f(-along.y, along.x)) - 42.0) / vec2f(42.0, 30.0);
    let high = 0.7 * falling(0.3, 1.0, length(patch_at));
    deck.b = high;
    deck.a = 0.35;
    // Inside: small fair-weather heaps that keep off the ridge itself
    // and never stand between it and the low sun on its right.
    let clear = smoothstep(9.0, 17.0, length(at)) * falling(-6.0, 2.0, dot(at, vec2f(-along.y, along.x)));
    let heaps = smoothstep(0.05, 0.5, fbm(w / 7.0 - 6.0, 4)) * 0.42 * clear;
    let inside = vec4f(heaps, 0.3, high, 0.5);
    var near = mix(inside, deck, bank);

    // One headland of the deck reaches in under the flight path: the way down goes
    // through its shoulder and out into the open with the ridge ahead.
    let q = vec2f(dot(at, along), dot(at, vec2f(-along.y, along.x))) - vec2f(paint.east.w + 17.0, -7.5);
    // It thins and comes down slowly towards its rim: a steep rim stands there as a straight wall.
    let lobe = 1.0 - smoothstep(0.25, 1.25, length((q + vec2f(rolls, fbm(w / 9.0, 4)) * 4.0) / vec2f(4.6, 6.5)));
    near = vec4f(max(near.r, lobe * 0.92), mix(near.g, 0.88, lobe), near.b, mix(near.a, 0.4, lobe));
    // Towers behind the summit, for the ridge to stand against from the clearing.
    let stage = vec2f(dot(at, along), dot(at, vec2f(-along.y, along.x)));
    let bent = stage + vec2f(rolls * 1.5 + fbm(w / 5.0, 4), fbm(w / 6.0 + 2.0, 5)) * 4.5;
    // Where, how wide, how tall: three peaks on a range that grows out of the deck behind.
    let spots = array<vec4f, 8>(
        vec4f(-29.0, -9.0, 7.0, 0.98), vec4f(-30.0, 6.0, 8.0, 1.0), vec4f(-28.0, 17.0, 6.0, 0.88),
        vec4f(-32.0, -20.0, 7.0, 0.9), vec4f(-37.0, 14.0, 8.5, 0.75), vec4f(-38.0, -2.0, 9.0, 0.78),
        vec4f(-39.0, -16.0, 9.0, 0.66), vec4f(-43.0, 6.0, 11.0, 0.62));
    var tower = 0.0;
    var foot = 0.0;
    for (var i = 0; i < 8; i++) {
        let r = length(bent - spots[i].xy) / spots[i].z;
        tower = max(tower, spots[i].w * (1.0 - smoothstep(0.05, 1.1, r) * 0.75));
        foot = max(foot, 1.0 - smoothstep(0.7, 1.05, r));
    }
    // Turrets, so that no peak is a plain cone.
    tower = clamp(tower * (0.88 + turrets * 0.55), 0.0, 1.0) * foot;
    near = vec4f(max(near.r, foot * (0.7 + tower * 0.25)), max(near.g, tower), near.b, mix(near.a, 0.3, foot));
    var out = mix(near, base, far);
    out.b = max(high, base.b * smoothstep(3.0, 6.0, d));
    return clamp(out, vec4f(0.0), vec4f(1.0));
}

// One great storm with an eye, wound clockwise as south of the equator. Lengths in kilometres.
fn great_storm(base: vec4f, dir: vec3f) -> vec4f {
    if dot(dir, paint.storm.xyz) < 0.99 { return base; }
    let away = dir - paint.storm.xyz;
    let at = vec2f(dot(away, paint.storm_east.xyz), dot(away, paint.storm_north.xyz)) * paint.mode.y / 1000.0;
    let r = max(length(at), 0.5);
    let w = dir * paint.mode.y / 1000.0;
    let broad = fbm(w / 95.0 + 3.0, 3);
    let lumps = fbm(w / 21.0, 5);
    let fine = fbm(w / 7.0 + 9.0, 4);
    let wound = log(r / 24.0);
    // Falls behind the further out it is: arms that trail.
    let turn = -atan2(at.y, at.x) + 2.5 * wound + broad * 0.5;
    let round = vec2f(cos(turn), sin(turn));
    // Fine across the arms, long the other way.
    let strands = fbm(vec3f(round * 4.6, 7.0) + wound * 1.3, 4);
    let arms = 0.5 + 0.5 * cos(turn * 2.0 + strands * 1.6 + 0.8);

    let rim = r + fine * 2.2 + lumps * 2.0;
    let open = smoothstep(22.0, 26.0, rim);
    // It ends in a cliff, tall all along.
    let shore = r + strands * 34.0 + lumps * 16.0 + fine * 5.0 - 122.0;
    let core = falling(-4.0, 5.0, shore);
    let cliff = hump(shore, -11.0, 13.0);
    // Clumps with gaps between them, thinning out to a veil.
    let streaks = fbm(vec3f(round * 11.0, wound * 2.4), 4);
    let clumps = streaks * 1.3 + lumps * 0.9 + fine * 0.5;
    let bands = pow(arms, 1.6) * falling(200.0, 470.0, r + strands * 60.0 + broad * 70.0) * smoothstep(12.0, 45.0, shore);
    let wall = hump(rim, 37.0, 12.0);
    var c = max(core, bands) * (0.92 + lumps * 0.35 + strands * 0.35) + wall * 0.3;
    let loose = smoothstep(4.0, 24.0, shore);
    c = mix(0.98 * smoothstep(0.18, 0.55, c + fine * 0.18) * clamp(0.55 + c * 0.5, 0.0, 1.0), smoothstep(0.08, 0.80, c * 1.45 + clumps * 0.42) * smoothstep(0.02, 0.25, c), loose);
    c = max(c * open, (1.0 - open) * smoothstep(0.0, 0.35, fine + lumps * 0.6) * 0.36);
    // Towers in the wall and along the arms, lower cloud between them.
    let towers = 0.46 + 0.34 * arms * core + strands * 0.5 + lumps * 0.45 + clumps * 0.16;
    let tall = max(wall, cliff * (0.80 + lumps * 0.5 + strands * 0.3));
    let kind = mix(clamp(towers, 0.12, 0.92), 0.98 + fine * 0.06, clamp(tall, 0.0, 1.0)) * open + (1.0 - open) * 0.2;
    // Ice blown out over the top, in long streaks.
    let veil = smoothstep(24.0, 70.0, r) * falling(230.0, 540.0, r + strands * 120.0 + broad * 60.0);
    let fringe = sqrt(arms) * falling(230.0, 500.0, r + strands * 90.0 + broad * 70.0) * loose;
    let high = clamp(veil * (0.55 + strands * 0.9) + hump(shore, 4.0, 26.0) * 0.5 + fringe * (0.75 + streaks * 0.8), 0.0, 1.0);
    let share = falling(330.0, 560.0, r + lumps * 60.0 + broad * 80.0);
    return clamp(mix(base, vec4f(c, kind, high, clamp(0.35 + lumps * 1.3 + fine * 0.7, 0.0, 1.0)), share), vec4f(0.0), vec4f(1.0));
}

fn face_dir(face: u32, uv: vec2f) -> vec3f {
    let s = uv * 2.0 - 1.0;
    switch face {
        case 0u: { return vec3f(1.0, -s.y, -s.x); }
        case 1u: { return vec3f(-1.0, -s.y, s.x); }
        case 2u: { return vec3f(s.x, 1.0, s.y); }
        case 3u: { return vec3f(s.x, -1.0, -s.y); }
        case 4u: { return vec3f(s.x, -s.y, 1.0); }
        default: { return vec3f(-s.x, -s.y, -1.0); }
    }
}

@compute @workgroup_size(8, 8, 1)
fn paint_weather(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(weather_out);
    if any(id.xy >= size) { return; }
    let uv = (vec2f(id.xy) + 0.5) / vec2f(size);
    var dir: vec3f;
    var extra = 0;
    if paint.mode.x > 0.5 {
        let at = (uv * 2.0 - 1.0) * paint.storm.w / paint.mode.y;
        let up = sqrt(max(1.0 - dot(at, at), 0.0));
        dir = paint.site.xyz * up + paint.east.xyz * at.x + paint.north.xyz * at.y;
        if paint.mode.x > 1.5 { dir = paint.storm.xyz * up + paint.storm_east.xyz * at.x + paint.storm_north.xyz * at.y; }
        extra = 3;
    } else {
        dir = normalize(face_dir(id.z, uv));
    }
    textureStore(weather_out, vec2i(id.xy), i32(id.z), great_storm(open_break(all_weather(dir, extra), dir), dir));
}

@compute @workgroup_size(8, 8, 1)
fn paint_flow(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(flow_out);
    if any(id.xy >= size) { return; }
    let dir = normalize(face_dir(id.z, (vec2f(id.xy) + 0.5) / vec2f(size)));
    textureStore(flow_out, vec2i(id.xy), i32(id.z), follow_back(dir));
}

// Share of sky a cover hides from far away, and back. Matches `hidden_by` in clouds_field.wgsl.
fn hidden_by(cover: f32) -> f32 {
    return smoothstep(0.0, 1.0, (cover - 0.2) / 0.68);
}

fn cover_hiding(share: f32) -> f32 {
    return 0.2 + 0.68 * (0.5 - sin(asin(1.0 - 2.0 * clamp(share, 0.0, 1.0)) / 3.0));
}

// The next smaller copy of a map. Averages what is hidden, not the cover, so that from further
// away the same share of the sky is cloud.
@compute @workgroup_size(8, 8, 1)
fn shrink_weather(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= textureDimensions(weather_out)) { return; }
    var sum = vec4f(0.0);
    var hidden = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let w = textureLoad(weather_in, vec2i(id.xy * 2u + vec2u(i & 1u, i >> 1u)), i32(id.z), 0);
        sum += w * 0.25;
        hidden += hidden_by(w.r) * 0.25;
    }
    // Below the threshold there is nothing to hide, but near clouds still grow from it.
    sum.r = select(cover_hiding(hidden), sum.r, hidden <= 0.0);
    textureStore(weather_out, vec2i(id.xy), i32(id.z), sum);
}
