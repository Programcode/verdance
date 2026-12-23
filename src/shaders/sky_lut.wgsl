// Fills the tables atmosphere.wgsl reads. The first three only depend on what the air is
// made of. The last two follow the eye and the sun every frame.

@group(1) @binding(0) var bounce_lut: texture_2d<f32>;
@group(1) @binding(1) var out_flat: texture_storage_2d<rgba16float, write>;
@group(1) @binding(2) var out_layers: texture_storage_2d_array<rgba16float, write>;
@group(1) @binding(3) var out_volume: texture_storage_3d<rgba16float, write>;

const BOUNCE_SIZE: vec2f = vec2f(64.0, 32.0);
const GROUND_ALBEDO: vec3f = vec3f(0.12, 0.14, 0.12);

// Sun zenith cosine and altitude of a texel, undoing sun_table_uv.
fn sun_table_texel(id: vec2u, size: vec2f) -> vec2f {
    let x = vec2f(id) / (size - 1.0);
    let s = x.x * 2.0 - 1.0;
    return vec2f(sign(s) * s * s, x.y * x.y * AIR_KM);
}

@compute @workgroup_size(8, 8)
fn transmittance(@builtin(global_invocation_id) id: vec3u) {
    let x = vec2f(id.xy) / vec2f(255.0, 127.0);
    let rho = x.y * AIR_CHORD_KM;
    let h = rho * rho / (sqrt(PLANET_KM * PLANET_KM + rho * rho) + PLANET_KM);
    let near = AIR_KM - h;
    let d = near + x.x * (rho + AIR_CHORD_KM - near);
    var mu = 1.0;
    if d > 0.0 {
        mu = clamp((AIR_CHORD_KM * AIR_CHORD_KM - rho * rho - d * d) / (2.0 * (PLANET_KM + h) * d), -1.0, 1.0);
    }
    // Steps bunch up where the ray is lowest, at its start or its closest approach.
    let low = clamp(-(PLANET_KM + h) * mu, 0.0, d);
    var depth = vec3f(0.0);
    let n = 40.0;
    for (var side = 0; side < 2; side++) {
        let reach = select(d - low, -low, side == 0);
        if abs(reach) < 1e-5 { continue; }
        for (var i = 0.0; i < n; i += 1.0) {
            let a = i / n;
            let b = (i + 1.0) / n;
            let t = low + reach * 0.5 * (a * a + b * b);
            depth += air_extinction(air_density(max(height_along(h, mu, t), 0.0))) * abs(reach) * (b * b - a * a);
        }
    }
    textureStore(out_flat, id.xy, vec4f(exp(-depth), 1.0));
}

// Three colours of scattering come out short of red next to the full spectrum, which
// turns blue skies violet. This puts it back.
fn spectral(c: vec3f) -> vec3f {
    return c + vec3f(0.045 * c.b, 0.0, 0.0);
}

struct Lit {
    // Air plus light that has bounced more than once.
    main: vec3f,
    // Haze lit straight by the sun, waiting for its phase function.
    haze: vec3f,
};
fn light_at(h: f32, sun: f32, d: vec3f, mu_sun: f32) -> Lit {
    let sunlight = sunlight_at(h, sun);
    let bounce = textureSampleLevel(bounce_lut, air_sampler, sun_table_uv(h, sun, BOUNCE_SIZE), 0.0).rgb;
    let air = RAYLEIGH * d.x;
    let haze = HAZE_ALBEDO * d.y;
    return Lit(sunlight * air * rayleigh_phase(mu_sun) + bounce * (air + haze * HAZE_SHADE), sunlight * haze);
}

// Light that has scattered twice or more, assumed even in all directions.
@compute @workgroup_size(8, 8)
fn bounce(@builtin(global_invocation_id) id: vec3u) {
    let at = sun_table_texel(id.xy, BOUNCE_SIZE);
    let h = clamp(at.y, 0.002, AIR_KM - 0.01);
    let sun_dir = vec3f(sqrt(max(1.0 - at.x * at.x, 0.0)), 0.0, at.x);
    var second = vec3f(0.0);
    var again = vec3f(0.0);
    let n = 64;
    for (var i = 0; i < n; i++) {
        let mu = 1.0 - 2.0 * (f32(i) + 0.5) / f32(n);
        let a = f32(i) * 2.399963;
        let dir = vec3f(sqrt(1.0 - mu * mu) * vec2f(cos(a), sin(a)), mu);
        let ground = mu < -horizon_km(h) / (PLANET_KM + h);
        let end = air_span(h, mu, ground).end;
        var through = vec3f(1.0);
        var last = 0.0;
        let steps = 24.0;
        for (var s = 1.0; s <= steps; s += 1.0) {
            let t = end * (s / steps) * (s / steps);
            let dt = t - last;
            let mid = 0.5 * (t + last);
            last = t;
            let ph = max(height_along(h, mu, mid), 0.0);
            let d = air_density(ph);
            let ext = air_extinction(d);
            let sca = RAYLEIGH * d.x + HAZE_ALBEDO * d.y;
            let sun = clamp(((PLANET_KM + h) * at.x + mid * dot(dir, sun_dir)) / (PLANET_KM + ph), -1.0, 1.0);
            let step_through = exp(-ext * dt);
            let part = through * (1.0 - step_through) / max(ext, vec3f(1e-9)) * sca;
            second += part * sunlight_at(ph, sun) / (4.0 * PI);
            again += part;
            through *= step_through;
        }
        if ground {
            let sun = clamp(((PLANET_KM + h) * at.x + end * dot(dir, sun_dir)) / PLANET_KM, -1.0, 1.0);
            second += through * sunlight_at(0.0, sun) * max(sun, 0.0) * GROUND_ALBEDO / PI;
        }
    }
    let k = 1.0 / f32(n);
    textureStore(out_flat, id.xy, vec4f(second * k / (1.0 - min(again * k, vec3f(0.98))), 1.0));
}

// One ray for the irradiance table.
fn sky_ray(h: f32, sun0: f32, mu: f32, nu: f32) -> vec3f {
    let ground = mu < -horizon_km(h) / (PLANET_KM + h);
    let span = air_span(h, mu, ground);
    var light = vec3f(0.0);
    var through = vec3f(1.0);
    var last = 0.0;
    let steps = 20.0;
    for (var s = 1.0; s <= steps; s += 1.0) {
        let t = span.end * (s / steps) * (s / steps);
        let dt = t - last;
        let mid = 0.5 * (t + last);
        last = t;
        let ph = max(height_along(h, mu, mid), 0.0);
        let d = air_density(ph);
        let ext = air_extinction(d);
        let sun = clamp(((PLANET_KM + h) * sun0 + mid * nu) / (PLANET_KM + ph), -1.0, 1.0);
        let lit = light_at(ph, sun, d, nu);
        let step_through = exp(-ext * dt);
        light += through * (1.0 - step_through) / max(ext, vec3f(1e-9)) * (lit.main + lit.haze * haze_phase(nu));
        through *= step_through;
    }
    if ground {
        let sun = clamp(((PLANET_KM + h) * sun0 + span.end * nu) / PLANET_KM, -1.0, 1.0);
        light += through * sunlight_at(0.0, sun) * max(sun, 0.0) * GROUND_ALBEDO / PI;
    }
    return light;
}

@compute @workgroup_size(8, 8)
fn irradiance(@builtin(global_invocation_id) id: vec3u) {
    let at = sun_table_texel(id.xy, vec2f(64.0, 16.0));
    let h = clamp(at.y, 0.002, AIR_KM - 0.01);
    let sun_flat = sqrt(max(1.0 - at.x * at.x, 0.0));
    var even = vec3f(0.0);
    var upward = vec3f(0.0);
    var sunward = vec3f(0.0);
    let n = 192;
    for (var i = 0; i < n; i++) {
        let mu = 1.0 - 2.0 * (f32(i) + 0.5) / f32(n);
        let a = f32(i) * 2.399963;
        let dir = vec3f(sqrt(1.0 - mu * mu) * vec2f(cos(a), sin(a)), mu);
        let light = sky_ray(h, at.x, mu, dir.x * sun_flat + dir.z * at.x);
        even += light;
        upward += light * dir.z;
        sunward += light * dir.x;
    }
    // Light seen by a tilted surface, from the first two bands of the sky's light.
    let k = 4.0 * PI / f32(n);
    textureStore(out_layers, id.xy, 0, vec4f(spectral(even) * k * 0.25, 1.0));
    textureStore(out_layers, id.xy, 1, vec4f(spectral(upward) * k * 0.5, 1.0));
    textureStore(out_layers, id.xy, 2, vec4f(spectral(sunward) * k * 0.5, 1.0));
}

// A running sum along one ray from the eye.
struct March { main: vec3f, haze: vec3f, through: vec3f, depth: vec2f };
struct Ray { h: f32, mu: f32, sun: f32, nu: f32 };

fn advance(m: ptr<function, March>, ray: Ray, t0: f32, t1: f32) {
    let dt = t1 - t0;
    let mid = 0.5 * (t0 + t1);
    let h = max(height_along(ray.h, ray.mu, mid), 0.0);
    let d = air_density(h);
    let ext = air_extinction(d);
    let sun = clamp(((PLANET_KM + ray.h) * ray.sun + mid * ray.nu) / (PLANET_KM + h), -1.0, 1.0);
    let lit = light_at(h, sun, d, ray.nu);
    let step_through = exp(-ext * dt);
    let part = (*m).through * (1.0 - step_through) / max(ext, vec3f(1e-9));
    (*m).main += part * lit.main;
    (*m).haze += part * lit.haze;
    (*m).through *= step_through;
    (*m).depth += d.xy * dt;
}

// The ray behind a texel. `away` is 0..1 from the horizon.
fn table_ray(azimuth: f32, away: f32, ground: bool) -> Ray {
    let h = eye_km();
    let angles = sky_angles(h);
    let angle = select(angles.x - away * away * (angles.x - angles.y), angles.x + away * away * (PI - angles.x), ground);
    let sun = clamp(dot(frame.eye_up, frame.sun_dir), -1.0, 1.0);
    let mu = cos(angle);
    let nu = clamp(mu * sun + sin(angle) * sqrt(1.0 - sun * sun) * cos(azimuth * PI), -1.0, 1.0);
    return Ray(h, mu, sun, nu);
}

@compute @workgroup_size(8, 8)
fn sky(@builtin(global_invocation_id) id: vec3u) {
    let x = vec2f(id.xy) / (SKY_SIZE - 1.0);
    let ray = table_ray(x.x, x.y, false);
    let span = air_span(ray.h, ray.mu, false);
    // The lowest point of the ray, where the air is thickest, gets the shortest steps.
    let low = clamp(-(PLANET_KM + ray.h) * ray.mu, span.start, span.end);
    var m = March(vec3f(0.0), vec3f(0.0), vec3f(1.0), vec2f(0.0));
    let before = select(0.0, 16.0, low > span.start + 1e-4);
    for (var i = 0.0; i < before; i += 1.0) {
        let a = 1.0 - i / before;
        let b = 1.0 - (i + 1.0) / before;
        advance(&m, ray, low - (low - span.start) * a * a, low - (low - span.start) * b * b);
    }
    let after = 32.0 - before;
    for (var i = 0.0; i < after; i += 1.0) {
        let a = i / after;
        let b = (i + 1.0) / after;
        advance(&m, ray, low + (span.end - low) * a * a, low + (span.end - low) * b * b);
    }
    textureStore(out_layers, id.xy, 0, vec4f(spectral(m.main), m.depth.x));
    textureStore(out_layers, id.xy, 1, vec4f(m.haze, m.depth.y));
}

@compute @workgroup_size(8, 8)
fn air(@builtin(global_invocation_id) id: vec3u) {
    let half_rows = u32(AIR_SIZE.y);
    let slices = i32(AIR_SIZE.z);
    let ground = id.y >= half_rows;
    let ray = table_ray(f32(id.x) / (AIR_SIZE.x - 1.0), f32(id.y % half_rows) / (AIR_SIZE.y - 1.0), ground);
    let span = air_volume_span(ray.h, ray.mu, ground);
    let reach = span.end - span.start;
    var m = March(vec3f(0.0), vec3f(0.0), vec3f(1.0), vec2f(0.0));
    var t = span.start;
    for (var z = 0; z < slices; z++) {
        if z > 0 {
            let next = span.start + reach * slice_distance(f32(z) / (AIR_SIZE.z - 1.0));
            let mid = 0.5 * (t + next);
            advance(&m, ray, t, mid);
            advance(&m, ray, mid, next);
            t = next;
        }
        textureStore(out_volume, vec3i(vec2i(id.xy), z), vec4f(spectral(m.main), m.depth.x));
        textureStore(out_volume, vec3i(vec2i(id.xy), z + slices), vec4f(m.haze, m.depth.y));
    }
}
