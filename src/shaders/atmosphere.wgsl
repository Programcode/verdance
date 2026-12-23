// Rough stand-in, owned by the sky work. Other passes call these three functions.

const HAZE_HEIGHT: f32 = 8000.0;
const RAYLEIGH: vec3f = vec3f(5.8e-6, 13.5e-6, 33.1e-6);

// Sunlight colour reaching an eye-relative position, 0..1, before shadows.
fn sun_transmittance(pos: vec3f) -> vec3f {
    let up = up_at(pos);
    let h = max(length(pos - frame.planet_center) - frame.planet_radius, 0.0);
    let mu = dot(up, frame.sun_dir);
    let air = exp(-h / HAZE_HEIGHT) * HAZE_HEIGHT / (max(mu, 0.0) + 0.05);
    return exp(-(RAYLEIGH + 4e-6) * air) * smoothstep(-0.08, 0.02, mu);
}

// Light from the whole sky on a surface facing `normal`.
fn sky_irradiance(pos: vec3f, normal: vec3f) -> vec3f {
    let up = up_at(pos);
    let day = smoothstep(-0.15, 0.3, dot(up, frame.sun_dir));
    return frame.sun_illuminance * day * vec3f(0.07, 0.11, 0.18) * (0.6 + 0.4 * dot(normal, up));
}

// Air between the eye and `pos`: rgb is light added, a is how much of the background is left.
fn air_between(pos: vec3f) -> vec4f {
    let dist = length(pos);
    let ray = pos / max(dist, 1e-3);
    var light = vec3f(0.0);
    var depth = 0.0;
    let steps = 12;
    let dt = dist / f32(steps);
    for (var i = 0; i < steps; i++) {
        let p = ray * dt * (f32(i) + 0.5);
        let h = max(length(p - frame.planet_center) - frame.planet_radius, 0.0);
        let d = exp(-h / HAZE_HEIGHT) * dt;
        depth += d;
        light += exp(-RAYLEIGH * depth) * d * sun_transmittance(p) * RAYLEIGH;
    }
    let mu = dot(ray, frame.sun_dir);
    let phase = 0.0597 * (1.0 + mu * mu) + 0.02 * pow(max(mu, 0.0), 8.0);
    return vec4f(light * phase * frame.sun_illuminance * 1.6, exp(-dot(RAYLEIGH, vec3f(0.333)) * depth));
}

fn apply_haze(color: vec3f, pos: vec3f) -> vec3f {
    let air = air_between(pos);
    return color * air.a + air.rgb;
}
