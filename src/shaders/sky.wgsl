// Air over the finished image, and the sky where nothing was drawn.
// `fs` is in sky_tinted.wgsl or sky_plain.wgsl.
@group(2) @binding(0) var depth_tex: texture_depth_2d;

const SUN_RADIUS: f32 = 0.00465;

fn hash33(p: vec3f) -> vec3f {
    var q = fract(p * vec3f(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}

fn noise3(p: vec3f) -> f32 {
    let i = floor(p);
    let f = p - i;
    let w = f * f * (3.0 - 2.0 * f);
    var v = 0.0;
    for (var c = 0; c < 8; c++) {
        let o = vec3f(vec3i(c & 1, (c >> 1) & 1, c >> 2));
        let k = mix(1.0 - w, w, o);
        v += k.x * k.y * k.z * hash33(i + o).x;
    }
    return v;
}

// One layer of stars: at most one per cell of a grid laid over a cube around the eye.
fn star_layer(dir: vec3f, cells: f32, seed: f32, pixel: f32) -> vec3f {
    let a = abs(dir);
    var face = vec3f(dir.y, dir.z, select(0.0, 1.0, dir.x > 0.0));
    var m = a.x;
    if a.y > a.x && a.y >= a.z { face = vec3f(dir.x, dir.z, select(2.0, 3.0, dir.y > 0.0)); m = a.y; }
    else if a.z > a.x { face = vec3f(dir.x, dir.y, select(4.0, 5.0, dir.z > 0.0)); m = a.z; }
    let p = (face.xy / m * 0.5 + 0.5) * cells;
    let cell = floor(p);
    let r = hash33(vec3f(cell, face.z * 17.0 + seed));
    let size = max(pixel * 0.6, 0.0003);
    let away = (p - cell - 0.15 - 0.7 * r.xy) * 2.0 * m / cells;
    let spot = exp(-dot(away, away) / (size * size));
    // Like the real sky: for every bright star there are hundreds of faint ones.
    let brightness = min(0.004 * pow(max(1.0 - r.z, 1e-4), -0.67), 1.6);
    let warm = hash33(vec3f(cell, face.z + seed + 90.0));
    let tint = mix(vec3f(1.0, 0.78, 0.58), vec3f(0.68, 0.82, 1.0), warm.x);
    let twinkle = 1.0 + 0.35 * exp(-eye_km() / 12.0) * sin(frame.time * (3.0 + 5.0 * warm.y) + warm.z * 40.0);
    return tint * brightness * twinkle * spot * step(warm.z, 0.4);
}

// The ground stands still in world space, so stars turn over it along with the sun.
fn star_frame(dir: vec3f) -> vec3f {
    let turn = normalize(frame.sun_dir.xz + vec2f(1e-6, 0.0));
    return vec3f(dot(dir.xz, turn), dir.y, dir.z * turn.x - dir.x * turn.y);
}

fn stars(world: vec3f) -> vec3f {
    let dir = star_frame(world);
    let pixel = 2.0 / (frame.size.y * 2.0);
    var light = star_layer(dir, 48.0, 0.0, pixel) + star_layer(dir, 130.0, 7.0, pixel) * 0.35;
    // Between bodies the eye is set for sunlight. Lift the stars so space is not empty.
    let far_out = 0.3 * smoothstep(70.0, 110.0, eye_km()) + 0.7 * smoothstep(600.0, 3000.0, eye_km());
    light *= 1.0 + 9.0 * far_out;
    // The galaxy edge-on: a band of stars too faint to tell apart, torn by dust.
    let across = dot(dir, vec3f(0.42, 0.35, 0.837));
    let band = exp(-across * across * 38.0);
    if band > 0.02 {
        let warp = noise3(dir * 6.0) - 0.5;
        let q = dir + warp * 0.12;
        let cloud = noise3(q * 14.0) * 0.4 + noise3(q * 33.0) * 0.27 + noise3(q * 75.0) * 0.19 + noise3(q * 170.0) * 0.14;
        let lane = 1.0 - 0.75 * exp(-pow((across + warp * 0.09) * 22.0, 2.0)) * smoothstep(0.35, 0.6, noise3(q * 9.0 + 3.0));
        let dense = band * lane * smoothstep(0.32, 0.72, cloud);
        light += dense * vec3f(0.0021, 0.0019, 0.0022) * (1.0 + 4.0 * far_out);
        light += star_layer(dir, 330.0, 21.0, pixel) * dense * (0.9 + 8.0 * far_out);
    }
    return light;
}

// How much sunlight is left along a view ray that leaves the air.
fn sun_through_air(dir: vec3f) -> vec3f {
    let h = eye_km();
    let mu = dot(dir, frame.eye_up);
    if h <= AIR_KM { return textureSampleLevel(transmittance_lut, air_sampler, transmittance_uv(h, mu), 0.0).rgb; }
    let span = air_span(h, mu, false);
    if span.end <= span.start { return vec3f(1.0); }
    let enter = (h * (2.0 * PLANET_KM + h) + PLANET_KM * PLANET_KM);
    let at_edge = ((PLANET_KM + h) * mu + span.start) / (PLANET_KM + AIR_KM);
    return textureSampleLevel(transmittance_lut, air_sampler, transmittance_uv(AIR_KM, at_edge), 0.0).rgb;
}

fn haze_dither(pixel: vec2f) -> f32 {
    let p = pixel + 5.588238 * f32(frame.frame_index % 64u);
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

// Sunlight reaching open air, past ridges and clouds.
fn sun_in_air(pos: vec3f) -> f32 {
    let last = u32(shadow.params.x) - 1u;
    // From high up its texels are so wide that ground would shade the air right above it. Step clear of that,
    // and let the map run out softly: its border must not show as a line in the haze.
    let p = shadow_project(last, pos + (shadow_up(pos) + shadow.sun.xyz) * shadow.levels[last].info.x * 2.0);
    let edge = max(abs(p.x - 0.5), abs(p.y - 0.5));
    var lit = 1.0;
    if edge < 0.5 && p.z > 0.0 && p.z < 1.0 {
        lit = mix(shadow_tap(last, p.xy, p.z), 1.0, smoothstep(0.38, 0.5, edge));
    }
    if lit <= 0.0 { return 0.0; }
    return lit * cloud_shadow(pos);
}

// 1 where something close by, mostly leaves, stands between the air and the sun.
fn under_leaves(pos: vec3f) -> f32 {
    let level = shadow_level(pos, 0.5);
    if level + 1u >= u32(shadow.params.x) { return 0.0; }
    let p = shadow_project(level, pos);
    return 1.0 - shadow_tap(level, p.xy, p.z);
}

struct Shade {
    // Sunlit haze to take back out of the air.
    haze: vec3f,
    // How much of the nearby air is under leaves, where the sky does not reach either.
    leaves: f32,
};

// The table knows how much light each stretch of haze adds when nothing is in the way.
// This asks whether the sun really gets there.
fn shade_along(dir: vec3f, reach: f32, pixel: vec2f) -> Shade {
    let h = eye_km();
    let at = sky_coord(dir);
    if h > 40.0 || at.y > 1.0 { return Shade(vec3f(0.0), 0.0); }
    let glow = haze_phase(dot(dir, frame.sun_dir)) * frame.sun_illuminance;
    let span = air_volume_span(h, dot(dir, frame.eye_up), at.z > 0.5);
    let size = AIR_SIZE * vec3f(1.0, 2.0, 2.0);
    let texel = vec3f(at.x, at.y, 0.0) * (AIR_SIZE - 1.0) + 0.5 + vec3f(0.0, at.z * AIR_SIZE.y, AIR_SIZE.z);
    let end = slice_of(reach / span.end);
    let dither = haze_dither(pixel);
    var shaded = vec3f(0.0);
    var leaves = 0.0;
    var before = vec3f(0.0);
    // Laptops take fewer shadow samples everywhere. The temporal filter hides the difference.
    let steps = select(6.0, 4.0, shadow.params.y < 10.0);
    for (var i = 0.0; i < steps; i += 1.0) {
        let w = end * (i + 1.0) / steps;
        let sum = textureSampleLevel(air_lut, air_sampler, (texel + vec3f(0.0, 0.0, w * (AIR_SIZE.z - 1.0))) / size, 0.0).rgb;
        let added = max(sum - before, vec3f(0.0));
        before = sum;
        if added.g * glow.g < 1e-5 { continue; }
        let t = slice_distance(end * (i + dither) / steps) * span.end;
        let pos = dir * t * 1000.0;
        var lit = sun_in_air(pos);
        if t < 0.6 {
            let leafy = under_leaves(pos);
            lit *= 1.0 - leafy;
            leaves += added.g * leafy;
        }
        shaded += added * (1.0 - lit);
    }
    return Shade(shaded * glow, leaves / max(before.g, 1e-7));
}

fn in_shade(air: Air, dir: vec3f, reach: f32, pixel: vec2f) -> Air {
    let shade = shade_along(dir, reach, pixel);
    return Air(max(air.light - shade.haze, vec3f(0.0)) * (1.0 - 0.85 * shade.leaves), air.through);
}

fn paint(in: Screen) -> Air {
    let depth = textureLoad(depth_tex, vec2i(in.pos.xy), 0);
    if depth > 0.0 {
        let pos = position_at(in.uv, depth);
        let far = length(pos);
        var air = in_shade(air_to(pos), pos / far, far * 1e-3, in.pos.xy);
        // From far off, the planet's night side glows just enough to show that it is round.
        let away = smoothstep(1500.0, 6000.0, eye_km());
        if away > 0.0 && air_place(pos).x < AIR_KM {
            let rim = 1.0 - max(dot(up_at(pos), -pos / far), 0.0);
            air.light += away * vec3f(0.006, 0.013, 0.027) * (0.6 + 2.4 * rim * rim * rim);
        }
        return air;
    }
    let dir = view_ray(in.uv);
    var air = in_shade(sky_air(dir), dir, 60.0, in.pos.xy);
    let moon = moon_in_sky(dir, length(view_ray(in.uv + vec2f(0.0, 1.0 / frame.size.y)) - dir));
    air.light += moon.rgb * moon.a * air.through;
    air.through *= 1.0 - moon.a;
    let from_sun = length(dir - frame.sun_dir);
    let edge = 1.0 / frame.size.y;
    if from_sun < SUN_RADIUS + edge {
        let x = min(from_sun / SUN_RADIUS, 1.0);
        let limb = 0.4 + 0.6 * sqrt(1.0 - x * x);
        let disc = 1.0 - smoothstep(SUN_RADIUS - edge, SUN_RADIUS + edge, from_sun);
        air.light += sun_through_air(dir) * disc * limb * frame.sun_illuminance * 600.0;
    }
    let glare = dot(air.light, vec3f(0.3, 0.5, 0.2));
    if glare < 0.4 {
        air.light += stars(dir) * air.through * exp(-glare * 25.0);
    }
    air.light += NIGHT * frame.sun_illuminance * 0.3 * exp(-eye_km() / 30.0);
    air.through = vec3f(0.0);
    return air;
}
