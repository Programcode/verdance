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
    // w: half width of the fine map, metres
    north: vec4f,
    // x: 1 for the fine map. y: planet radius. zw: direction of the descent in the site's east/north plane
    mode: vec4f,
};
@group(0) @binding(0) var<uniform> paint: Paint;
@group(0) @binding(1) var weather_out: texture_storage_2d_array<rgba8unorm, write>;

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
        let at = (uv * 2.0 - 1.0) * paint.north.w / paint.mode.y;
        dir = paint.site.xyz * sqrt(max(1.0 - dot(at, at), 0.0)) + paint.east.xyz * at.x + paint.north.xyz * at.y;
        extra = 3;
    } else {
        dir = normalize(face_dir(id.z, uv));
    }
    textureStore(weather_out, vec2i(id.xy), i32(id.z), open_break(weather(dir, extra), dir));
}
