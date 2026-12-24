// The ship: solid shapes with the pattern of plates, panels and treads laid over them here, so that there is something
// to see at every distance. Needs shadow.wgsl and solid.wgsl in front.
struct Place {
    x: vec4f, y: vec4f, z: vec4f,
    // The openings towards the planet: z, y, z, y. Both lie in the ship's side.
    panes: array<vec4f, 2>,
    // The lamp that is giving up, and its light.
    failing: vec4f,
    // Rounds of the wave and of the beacons, 0 to 1, and the strength of that lamp.
    beats: vec4f,
    // How hard the engines push, and the jets at the bow.
    drive: vec4f,
    // Rows that put every moving part in its place on the ship.
    movers: array<mat3x4f, 10>,
    // Light from the world outside the windows, and how strongly the sun shines in. Then that world, relative to the eye.
    day: vec4f,
    world: vec4f,
};
const SIDE: f32 = 64.0;
@group(2) @binding(0) var<uniform> place: Place;

struct Hull {
    @builtin(position) clip: vec4f,
    // Relative to the eye, and on the ship's own axes.
    @location(0) pos: vec3f,
    @location(1) own: vec3f,
    @location(2) normal: vec3f,
    // Colour, roughness.
    @location(3) paint: vec4f,
    // Lamp light, and how much of the planet's light gets here.
    @location(4) light: vec4f,
    // Metal, light given off, skin.
    @location(5) @interpolate(flat) finish: vec3f,
};

// `BRIGHTEST` in lamps.rs.
const BRIGHTEST: f32 = 24.0;

@vertex
fn vs(
    @location(0) pos: vec3f, @location(1) normal: vec4f, @location(2) paint: vec4f, @location(3) finish: vec4u,
    @location(4) light: vec4f, @location(5) day: vec2f,
) -> Hull {
    let mover = place.movers[finish.w & 15u];
    let own = vec4f(pos, 1.0) * mover;
    let n = vec4f(normal.xyz, 0.0) * mover;
    let p = vec4f(own, 1.0);
    let world = vec3f(dot(place.x, p), dot(place.y, p), dot(place.z, p));
    var lamps = light.rgb * light.rgb * BRIGHTEST;
    lamps += (day.x * day.x * place.day.rgb + day.y * day.y * place.day.w * vec3f(1.0, 0.80, 0.54)) * BRIGHTEST;
    // The failing lamp reaches the hall and nothing else.
    let to = place.failing.xyz - pos;
    if abs(to.z) < 9.0 && pos.x > 43.4 && pos.x < 47.2 && pos.y > -0.1 && pos.y < 3.2 {
        let d2 = max(dot(to, to), 0.04);
        lamps += vec3f(1.0, 0.58, 0.25) * place.failing.w * saturate(dot(to, normal.xyz) / sqrt(d2)) / (d2 + 0.05);
    }
    // The cabins' own lamps go up the shafts with them.
    let lift = pos.x > 40.1 && pos.x < 43.5 && pos.z > -44.7 && pos.z < -41.3;
    let car = pos.x > 47.1 && pos.x < 50.5 && pos.z > -52.3 && pos.z < -48.9;
    if (finish.w & 15u) == 0u && (lift || car) && pos.y < 50.0 {
        let to = select(vec3f(41.8, place.movers[1][1].w + 2.2, -43.0), vec3f(48.8, place.movers[6][1].w + 2.2, -50.6), car) - pos;
        let d2 = max(dot(to, to), 0.3);
        lamps += vec3f(1.0, 0.80, 0.58) * 20.0 * saturate(dot(to, normal.xyz) / sqrt(d2)) / d2;
    }
    return Hull(frame.view_proj * vec4f(world, 1.0), world, pos, n, vec4f(paint.rgb * paint.rgb, paint.a),
        vec4f(lamps, light.w * light.w),
        vec3f(f32(finish.x) / 255.0, f32(finish.y) / 8.0 * beating(finish.w >> 4u, pos.z), f32(finish.z)));
}

// How bright a lamp that beats is right now, by the kind of beat in build.rs.
fn beating(kind: u32, z: f32) -> f32 {
    switch kind {
        case 1u: { return 0.02 + pow(0.5 + 0.5 * cos(6.28319 * (z / 620.0 + place.beats.x)), 9.0); }
        case 2u: { return place.beats.z; }
        case 4u: { return 1.0 + 11.0 * place.drive.x; }
        case 3u: { return 0.12 + 1.1 * pow(0.5 + 0.5 * cos(6.28319 * place.beats.y), 5.0); }
        default: { return 1.0; }
    }
}

fn turned(n: vec3f) -> vec3f {
    return vec3f(dot(place.x.xyz, n), dot(place.y.xyz, n), dot(place.z.xyz, n));
}

struct Plate {
    // A number of its own, 0 to 1.
    shade: f32,
    // How much of a seam this is.
    seam: f32,
    // Which way the edge of the plate falls off, for catching light.
    lean: vec2f,
    // Metres to the nearest edge.
    edge: f32,
};

// Every square of a grid cut into a few plates, no two squares the same way. `wide` is the width of a seam and `pixel`
// that of a pixel, metres.
fn plates(at: vec2f, size: vec2f, wide: f32, pixel: f32) -> Plate {
    let cell = floor(at / size);
    var low = vec2f(0.0);
    var high = vec2f(1.0);
    let f = at / size - cell;
    var seed = cell + size;
    for (var i = 0; i < 3; i++) {
        let r = hash12(seed + f32(i) * 17.3);
        let s = (high - low) * size;
        // Long pieces are cut across, and some are left whole.
        if r < 0.22 { break; }
        let t = mix(0.3, 0.7, fract(r * 13.7));
        if s.x * fract(r * 5.1 + 0.5) > s.y * 0.5 {
            let cut = mix(low.x, high.x, t);
            if f.x < cut { high.x = cut; } else { low.x = cut; seed += 3.7; }
        } else {
            let cut = mix(low.y, high.y, t);
            if f.y < cut { high.y = cut; } else { low.y = cut; seed += 9.1; }
        }
    }
    let shade = hash12(seed + 40.0 + floor((low.x + low.y * 7.0) * 91.0));
    let near = min(f - low, high - f) * size;
    let edge = min(near.x, near.y);
    let seen = saturate(wide / pixel);
    let seam = (1.0 - smoothstep(wide * 0.5, wide * 0.5 + pixel, edge)) * seen;
    let middle = (low + high) * 0.5;
    let way = select(vec2f(0.0, sign(f.y - middle.y)), vec2f(sign(f.x - middle.x), 0.0), near.x < near.y);
    let slope = (1.0 - smoothstep(wide * 0.5, wide * 1.6 + pixel, edge)) * seen;
    return Plate(shade, seam, way * slope, edge);
}

// The world outside mirrored in a smooth deck, through whichever opening the ray leaves by. `rough` blurs the edges.
fn through_panes(own: vec3f, dir_own: vec3f, dir: vec3f, rough: f32) -> vec3f {
    // Only the rooms behind them.
    if dir_own.x < 0.02 || own.z < -100.0 { return vec3f(0.0); }
    let t = (SIDE - own.x) / dir_own.x;
    if t <= 0.0 { return vec3f(0.0); }
    let hit = own.zy + dir_own.zy * t;
    let blur = 0.05 + t * rough * rough * 0.9;
    var open = 0.0;
    for (var i = 0; i < 2; i++) {
        let p = place.panes[i];
        let in_z = smoothstep(p.x - blur, p.x + blur, hit.x) * (1.0 - smoothstep(p.z - blur, p.z + blur, hit.x));
        open += in_z * smoothstep(p.y - blur, p.y + blur, hit.y) * (1.0 - smoothstep(p.w - blur, p.w + blur, hit.y));
    }
    if open <= 0.0 { return vec3f(0.0); }
    let to = place.world.xyz;
    let far = length(to);
    let edge = sqrt(max(1.0 - pow(place.world.w / far, 2.0), 0.0));
    let soft = 0.01 + 0.5 * rough * rough;
    return open * place.day.rgb * smoothstep(edge - soft, edge + soft, dot(dir, to / far));
}

// Worn, streaked and stained: smooth noise from a few hashes.
fn stain(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2f(1.0, 0.0)), w.x), mix(hash12(i + vec2f(0.0, 1.0)), hash12(i + 1.0), w.x), w.y);
}

// The same on a ball.
fn stains(n: vec3f, size: f32) -> f32 {
    let w = pow(abs(n), vec3f(3.0));
    return (w.z * stain(n.xy * size + 3.0) + w.x * stain(n.yz * size + 17.0) + w.y * stain(n.zx * size + 41.0)) / (w.x + w.y + w.z);
}

// The three worlds over the table at the helm. They turn, and the sun stands where it really does. `facing` is 1 in the
// middle of the ball and 0 at its edge.
fn little_world(skin: f32, own: vec3f, facing: f32) -> vec3f {
    let a = frame.time * 0.05;
    let n = vec3f(own.x * cos(a) - own.z * sin(a), own.y, own.x * sin(a) + own.z * cos(a));
    let day = 0.07 + 0.93 * smoothstep(-0.12, 0.5, dot(turned(own), frame.sun_dir));
    let rim = pow(1.0 - saturate(facing), 3.0);
    let fine = stains(n, 11.0);
    if skin < 5.5 {
        let land = smoothstep(0.50, 0.54, stains(n, 2.6) * 0.68 + stains(n, 6.5) * 0.24 + fine * 0.08);
        let snow = smoothstep(0.80, 0.90, abs(n.y) + 0.12 * (fine - 0.5));
        let ground = mix(vec3f(0.035, 0.17, 0.045), vec3f(0.20, 0.17, 0.07), smoothstep(0.45, 0.75, stains(n, 5.0)));
        let cloud = smoothstep(0.52, 0.80, stains(n * vec3f(1.0, 2.2, 1.0), 4.2) * 0.65 + fine * 0.35);
        let base = mix(mix(vec3f(0.01, 0.11, 0.21), ground, land), vec3f(0.6, 0.65, 0.7), max(snow, cloud * 0.85));
        return (base * 3.4 + vec3f(0.10, 0.45, 0.95) * rim * 2.2) * day;
    }
    if skin < 6.5 {
        let lava = smoothstep(0.50, 0.62, stains(n, 2.8));
        return (mix(vec3f(0.40, 0.38, 0.35), vec3f(0.12, 0.13, 0.15), lava) * (0.6 + 0.7 * fine) * 2.8 + rim * 0.12) * day;
    }
    let crack = pow(1.0 - abs(2.0 * stains(n, 5.0) - 1.0), 7.0) * (0.4 + fine);
    return vec3f(0.13, 0.085, 0.07) * day * (0.5 + fine) + vec3f(1.0, 0.24, 0.035) * (crack * 6.0 + rim * 0.5);
}

@fragment
fn fs(in: Hull) -> @location(0) vec4f {
    let far = length(in.pos);
    let v = -in.pos / max(far, 1e-4);
    let own = normalize(in.normal);
    var color = in.paint.rgb;
    var rough = in.paint.a;
    var given = in.finish.y;
    // Lay the pattern along the ship and up its sides.
    let a = abs(own);
    var at = in.own.zy;
    var u = vec3f(0.0, 0.0, 1.0);
    var w = vec3f(0.0, 1.0, 0.0);
    if a.y > a.x && a.y > a.z { at = in.own.zx; w = vec3f(1.0, 0.0, 0.0); }
    if a.z > a.x && a.z >= a.y { at = in.own.xy; u = vec3f(1.0, 0.0, 0.0); }
    // Seen edge-on a pixel covers more.
    let pixel = max(far * 1.1 / frame.size.y / max(sqrt(abs(dot(in.normal, vec3f(dot(v, place_x()), dot(v, place_y()), dot(v, place_z()))))), 0.2), 2e-4);
    let skin = in.finish.z;
    var lean = vec2f(0.0);
    var shown = vec3f(0.0);
    if skin > 0.5 && skin < 1.5 || skin > 3.5 && skin < 4.5 {
        let big = plates(at, vec2f(22.0, 14.0), 0.14, pixel);
        let mid = plates(at + 3.1, vec2f(5.2, 3.9), 0.035, pixel);
        let worn = stain(at * vec2f(0.05, 0.4)) * 0.6 + stain(at * vec2f(0.4, 1.9)) * 0.4;
        color *= (0.70 + 0.55 * big.shade) * (0.86 + 0.28 * mid.shade) * (0.78 + 0.44 * worn);
        color *= (1.0 - 0.75 * big.seam) * (1.0 - 0.6 * mid.seam);
        rough += 0.22 * (mid.shade - 0.5) + 0.12 * (worn - 0.5);
        lean = big.lean * 0.5 + mid.lean * 0.4;
        if pixel < 0.05 {
            // Bolts along the edges of the plates.
            let near = 1.0 - smoothstep(0.02, 0.05, pixel);
            let b = fract(at / 0.42) * 0.42 - 0.21;
            let bolt = (1.0 - smoothstep(0.022, 0.03 + pixel, length(b))) * step(mid.edge, 0.42) * step(0.1, mid.edge);
            color *= 1.0 - 0.45 * bolt * near;
        }
    }
    if skin > 4.5 {
        shown = little_world(skin, own, dot(own, vec3f(dot(v, place_x()), dot(v, place_y()), dot(v, place_z()))));
        color = vec3f(0.02);
        given = 0.0;
    } else if skin > 3.5 {
        // Cabin windows in rows. Whole stretches are asleep.
        let size = vec2f(3.0, 4.1);
        let cell = floor(at / size);
        let f = fract(at / size) * size;
        let block = hash12(floor(cell / vec2f(9.0, 2.0)) + 3.0);
        // Rows are broken up: no windows at all along some stretches.
        let some = step(0.45, hash12(floor((cell + vec2f(4.0, 0.0)) / vec2f(13.0, 1.0)) + 51.0));
        let lit = step(0.42, hash12(cell + 7.0)) * step(0.42, block);
        let blur = pixel * 0.7;
        let hole = smoothstep(0.9 - blur, 0.9 + blur, f.x) * (1.0 - smoothstep(2.1 - blur, 2.1 + blur, f.x))
            * some * smoothstep(1.4 - blur, 1.4 + blur, f.y) * (1.0 - smoothstep(2.9 - blur, 2.9 + blur, f.y));
        let warmth = 0.6 + 0.8 * hash12(cell + 31.0);
        color = mix(color, mix(color * 0.35, vec3f(1.0, 0.55, 0.23), lit), hole);
        given = hole * lit * 5.0 * warmth;
        rough = mix(rough, 0.12, hole);
        lean *= 1.0 - hole;
    } else if skin > 2.5 {
        // Deck: strips across the way, with raised ribs near the feet and paths worn smooth.
        let strip = plates(at, vec2f(4.0, 3.0), 0.014, pixel);
        let worn = stain(at * 0.6) * 0.6 + stain(at * 2.7) * 0.4;
        color *= (0.80 + 0.4 * strip.shade) * (0.7 + 0.6 * worn) * (1.0 - 0.6 * strip.seam);
        rough += 0.24 * (worn - 0.55) + 0.1 * (strip.shade - 0.5);
        lean = strip.lean * 0.3;
        let near = 1.0 - smoothstep(0.004, 0.012, pixel);
        if near > 0.0 {
            let turn = select(at, at.yx, (i32(floor(at.x / 0.075)) + i32(floor(at.y / 0.075))) % 2 == 0);
            let r = fract(turn / 0.075) - 0.5;
            let bump = 1.0 - smoothstep(0.6, 1.0, length(r * vec2f(1.15, 3.4)) * 2.0);
            color *= 1.0 + 0.35 * near * (bump - 0.35);
            lean += near * bump * r * vec2f(0.5, 1.6);
        }
    } else if skin > 1.5 {
        let panel = plates(at, vec2f(4.8, 5.2), 0.016, pixel);
        let worn = stain(at * vec2f(0.9, 1.7)) * 0.5 + stain(at * vec2f(3.0, 6.0)) * 0.5;
        // Hands and boots leave the lower walls darker.
        let low = select(1.0, 0.72 + 0.28 * smoothstep(0.0, 1.1, in.own.y + 0.4 * worn), a.y < 0.5);
        color *= (0.93 + 0.14 * panel.shade) * (0.80 + 0.36 * worn) * (1.0 - 0.8 * panel.seam) * low;
        rough += 0.2 * (panel.shade - 0.5) + 0.15 * (worn - 0.5);
        lean = panel.lean * 0.5;
        if pixel < 0.012 {
            let b = fract(at / 0.31) * 0.31 - 0.155;
            let screw = (1.0 - smoothstep(0.007, 0.009 + pixel, length(b))) * step(panel.edge, 0.14) * step(0.02, panel.edge);
            color *= 1.0 - 0.6 * screw;
        }
    }
    let n = turned(normalize(own + u * lean.x + w * lean.y));
    rough = clamp(rough, 0.08, 1.0);
    // Lamps show as gleams on whatever is smooth. Their soft light is already in the corners.
    var gleam = vec3f(0.0);
    if in.light.w < 0.2 && rough < 0.75 {
        let mirror = reflect(-v, n);
        let sharp = 2.0 / pow(rough, 4.0);
        for (var i = 0u; i < u32(shadow.sun.w); i++) {
            let g = shadow.glows[i];
            let to = g.pos.xyz - in.pos;
            let d2 = dot(to, to);
            let l = to / sqrt(d2 + 1e-4);
            let spot = pow(saturate(dot(mirror, l)), sharp * 0.25) * saturate(dot(n, l) * 4.0);
            gleam += g.color.rgb * spot * sharp * 0.0125 / (d2 + 0.5);
        }
        let own_mirror = vec3f(dot(mirror, place_x()), dot(mirror, place_y()), dot(mirror, place_z()));
        gleam += through_panes(in.own, own_mirror, mirror, rough);
        gleam *= mix(vec3f(0.04) + 0.5 * pow(1.0 - saturate(dot(n, v)), 5.0), color, in.finish.x);
    }
    return solid_light(in.pos, n, v, color, rough, in.finish.x, color * given + gleam + shown, in.light.w, in.light.w, in.light.rgb);
}

// The ship's axes in the world.
fn place_x() -> vec3f { return vec3f(place.x.x, place.y.x, place.z.x); }
fn place_y() -> vec3f { return vec3f(place.x.y, place.y.y, place.z.y); }
fn place_z() -> vec3f { return vec3f(place.x.z, place.y.z, place.z.z); }

// From far off the ship is a point of light. Even by day, from under the trees: an amber star that beats.
struct Spark {
    @builtin(position) clip: vec4f,
    @location(0) at: vec2f,
};

@vertex
fn spark_vs(@builtin(vertex_index) i: u32) -> Spark {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let middle = frame.view_proj * vec4f(place.x.w, place.y.w, place.z.w, 1.0);
    let wide = 7.0 / frame.size * frame.size.y / 540.0;
    return Spark(vec4f(middle.xy + corner * wide * middle.w * 2.0, middle.zw), corner);
}

@fragment
fn spark_fs(in: Spark) -> @location(0) vec4f {
    let far = length(vec3f(place.x.w, place.y.w, place.z.w));
    // Gone once the ship itself can be seen.
    let shown = smoothstep(30000.0, 90000.0, far) * mix(1.0, 0.5, smoothstep(2.0e6, 9.0e6, far));
    // Down in the air it has the bright sky to beat.
    let strong = mix(3.0, 1.0, smoothstep(10000.0, 90000.0, frame.eye_height));
    let beat = 0.5 + 0.5 * pow(0.5 + 0.5 * cos(frame.time * 2.4), 4.0);
    // A round middle and four short rays that come and go with the beat.
    let a = abs(in.at);
    let rays = exp(-min(a.x, a.y) * 14.0 - max(a.x, a.y) * 2.6) * (beat - 0.4);
    let spot = exp(-dot(in.at, in.at) * 9.0) + rays;
    // It counts as something solid, or the sky would be painted over it.
    if spot * shown < 0.12 { discard; }
    return vec4f(vec3f(1.0, 0.46, 0.13) * 6.0 * strong * spot * beat * shown, 0.0);
}
