// Air over the finished image, and the sky where nothing was drawn.
// `fs` is in sky_tinted.wgsl or sky_plain.wgsl.
@group(1) @binding(0) var depth_tex: texture_depth_2d;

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
    let size = max(pixel * 0.75, 0.0004);
    let away = (p - cell - 0.15 - 0.7 * r.xy) * 2.0 * m / cells;
    let spot = exp(-dot(away, away) / (size * size));
    let brightness = pow(r.z, 14.0) * 1.6 + 0.03;
    let warm = hash33(vec3f(cell, face.z + seed + 90.0));
    let tint = mix(vec3f(1.0, 0.78, 0.58), vec3f(0.68, 0.82, 1.0), warm.x);
    let twinkle = 1.0 + 0.35 * exp(-eye_km() / 12.0) * sin(frame.time * (3.0 + 5.0 * warm.y) + warm.z * 40.0);
    return tint * brightness * twinkle * spot * step(warm.z, 0.6);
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
    // The galaxy edge-on.
    let across = dot(dir, vec3f(0.42, 0.35, 0.837));
    let band = exp(-across * across * 26.0);
    let clumps = noise3(dir * 5.0) * 0.55 + noise3(dir * 13.0) * 0.3 + noise3(dir * 31.0) * 0.15;
    light += band * smoothstep(0.35, 0.75, clumps) * vec3f(0.020, 0.018, 0.021);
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

fn paint(in: Screen) -> Air {
    let depth = textureLoad(depth_tex, vec2i(in.pos.xy), 0);
    if depth > 0.0 {
        return air_to(position_at(in.uv, depth));
    }
    let dir = view_ray(in.uv);
    var air = sky_air(dir);
    let from_sun = length(dir - frame.sun_dir);
    let edge = 1.0 / frame.size.y;
    if from_sun < SUN_RADIUS + edge {
        let x = min(from_sun / SUN_RADIUS, 1.0);
        let limb = 0.4 + 0.6 * sqrt(1.0 - x * x);
        let disc = smoothstep(SUN_RADIUS + edge, SUN_RADIUS - edge, from_sun);
        air.light += sun_through_air(dir) * disc * limb * frame.sun_illuminance * 600.0;
    }
    let glare = dot(air.light, vec3f(0.3, 0.5, 0.2));
    if glare < 0.4 {
        air.light += stars(dir) * air.through * exp(-glare * 25.0);
    }
    air.light += NIGHT * frame.sun_illuminance * 0.3;
    air.through = vec3f(0.0);
    return air;
}
