// The lie and colour of whole countries, for a world that is worth looking at from thousands of kilometres up.
// Ice and colour belong to a place and are the same from any height: what you see from above is what
// you land on. Only mountains are made to stand out more from far away.

struct Afar {
    // 0 in the country around the landmark, which has colours and snow of its own, to 1.
    own: f32,
    ice: f32,
    // How much mountains are made to stand out.
    bold: f32,
    // Around 0: whole countries, and what lies within them.
    broad: f32,
    mid: f32,
    // Mountain chains, crests around 0.4 and valleys below 0.
    ridge: f32,
    // How those lean, rise over run on the planet's axes.
    lean: vec3f,
};

fn globe_hash(p: vec3f) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

// Noise over the whole globe, without the seams that maps of one face would have: which way it
// climbs, and its value around 0.
fn globe_noise(p: vec3f) -> vec4f {
    let c = floor(p);
    let f = p - c;
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    var low: vec4f;
    var high: vec4f;
    for (var i = 0; i < 4; i++) {
        let o = c + vec3f(0.0, f32(i & 1), f32(i >> 1)) + 200.0;
        low[i] = globe_hash(o);
        high[i] = globe_hash(o + vec3f(1.0, 0.0, 0.0));
    }
    let x = mix(low, high, u.x);
    let y = mix(x.xz, x.yw, u.y);
    let along = mix(mix(high.xz - low.xz, high.yw - low.yw, u.y).x, mix(high.xz - low.xz, high.yw - low.yw, u.y).y, u.z);
    return vec4f(vec3f(along, mix(x.y - x.x, x.w - x.z, u.z), y.y - y.x) * du, mix(y.x, y.y, u.z) - 0.5);
}

fn afar(pos: vec3f, landmark: vec3f, up: vec3f, footprint: f32) -> Afar {
    let away = distance(pos, landmark) / frame.planet_radius;
    var out = Afar(smoothstep(0.37, 0.50, away), smoothstep(0.30, 0.33, away), 0.0, 0.0, 0.0, 0.0, vec3f(0.0));
    let climbed = smoothstep(900000.0, 1900000.0, frame.eye_height);
    out.bold = max(climbed, out.own * smoothstep(12.0, 14.5, log(length(pos))));
    if max(out.bold, out.ice) <= 0.0 {
        return out;
    }
    let bend = vec3f(globe_noise(up * 9.0).w, globe_noise(up * 9.0 + 40.0).w, globe_noise(up * 9.0 + 80.0).w) * 0.12;
    let p = up + bend;
    out.broad = globe_noise(p * 5.0).w + globe_noise(p * 12.0 + 7.0).w * 0.6;
    var size = 30.0;
    var weight = 0.75;
    var steep = 0.5;
    for (var i = 0; i < 5; i++) {
        let seen = 1.0 - smoothstep(0.25, 0.7, footprint * size / frame.planet_radius);
        if seen <= 0.0 {
            break;
        }
        let n = globe_noise(p * size + f32(i) * 13.0);
        out.mid += n.w * weight * seen;
        // Folded in the middle, noise makes crests that branch. Small ones run off the big ones.
        let bent = sqrt(n.w * n.w + 0.0012);
        let own = seen * (0.5 + 2.0 * max(out.ridge + 0.15, 0.0));
        out.ridge += (0.17 - bent) * 1.7 * weight * own;
        out.lean -= n.xyz * (n.w / bent) * steep * own;
        steep *= 0.80;
        size *= 2.3;
        weight *= 0.68;
    }
    return out;
}

// How cold a place looks: the edges of ice and snow break up along the mountains, and crests stand out of it.
fn cold_country(cold: f32, a: Afar, up: vec3f) -> f32 {
    let polar = smoothstep(0.80, 0.97, abs(up.y));
    return 0.09 + cold * (0.42 + 0.24 * polar) + a.mid * 0.50 + a.broad * 0.12 - a.ridge * 0.80;
}

// `slope` is the real lie of the land, `high` metres above the sea, the rest 0..1.
fn seen_from_afar(ground: Matter, a: Afar, slope: vec2f, fold: vec2f, high: f32, moisture: f32, snow: f32, sand: f32, crown: f32, sun_up: f32, dist: f32) -> Matter {
    var g = ground;
    // Spread over a whole pixel mountains lean by a degree or two. Drawn as they are they would vanish.
    // Low sun brings them out by itself.
    let low = mix(0.30, 1.0, smoothstep(0.0, 0.45, sun_up));
    let gain = clamp(2.2 * log2(dist / 550000.0), 1.0, 13.0) * low;
    let rugged = saturate(high / 2600.0 + 0.12) * low * (1.0 - 0.45 * snow);
    g.n = normalize(g.n - vec3f(clamp(slope * gain + fold * rugged, vec2f(-1.1), vec2f(1.1)) * a.bold, 0.0));

    // Deserts run from pale sand to rust, green country from deep forest to olive and straw.
    let dry = 1.0 - smoothstep(0.18, 0.55, moisture + a.mid * 0.35);
    let desert = mix(vec3f(1.12, 0.80, 0.56), vec3f(0.98, 0.98, 0.92), saturate(0.5 + a.broad * 1.6 + a.mid * 0.7));
    let living = mix(vec3f(0.42, 0.66, 0.56), vec3f(1.20, 1.02, 0.72), saturate(0.45 + a.broad * 1.1 + a.mid * 1.2));
    let tint = mix(living, desert, dry) * exp2(a.mid * mix(1.1, 0.8, sand));
    // Closer in, trees with colours of their own stand on it.
    var c = g.color * mix(tint, vec3f(1.0), crown * (1.0 - 0.7 * smoothstep(9000.0, 90000.0, dist)));
    // High ground is bare rock, darker than the plains around it.
    let bare = smoothstep(800.0, 3000.0, high + a.ridge * 3000.0 + a.mid * 900.0) * 0.7;
    c = mix(c, vec3f(0.150, 0.122, 0.100) * exp2(a.mid - a.ridge) * (0.5 + g.height), bare);
    // Old ice is blue and grey, fresh snow lies on it in drifts hundreds of kilometres long.
    let ice = g.color * mix(vec3f(0.28, 0.42, 0.58), vec3f(0.70, 0.78, 0.90), saturate(0.52 + a.mid * 1.9 + a.broad * 0.5 - a.ridge * 1.2));
    g.color = mix(g.color, mix(c, ice, snow), mix(a.own, a.ice, snow));
    return g;
}
