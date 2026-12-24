// Air, owned by the sky work. Other passes call `sun_transmittance`, `sky_irradiance`,
// `air_between` and `apply_haze`. Positions going in are metres relative to the eye.
// Everything inside works in kilometres and in heights above sea level, never in
// distances from the planet's centre, because f32 cannot resolve a person at 6371 km.
//
// Scattering follows Hillaire 2020. Tables are filled by sky_lut.wgsl.

@group(0) @binding(1) var air_sampler: sampler;
// Sunlight left at (sun height, altitude).
@group(0) @binding(2) var transmittance_lut: texture_2d<f32>;
// Light from the whole sky: average, upward and sunward parts.
@group(0) @binding(3) var irradiance_lut: texture_2d_array<f32>;
// The sky around the eye: (azimuth from the sun, angle above the horizon).
// Layer 0 is air plus bounced light, layer 1 is haze lit by the sun, before its phase function.
@group(0) @binding(4) var sky_lut: texture_2d_array<f32>;
// The same split between the eye and a distance. The two halves are stacked in z.
@group(0) @binding(5) var air_lut: texture_3d<f32>;

const PLANET_KM: f32 = 6371.0;
const AIR_KM: f32 = 100.0;
// sqrt((R + AIR)^2 - R^2)
const AIR_CHORD_KM: f32 = 1133.2696;
const PI: f32 = 3.14159265;

const RAYLEIGH: vec3f = vec3f(5.802e-3, 13.558e-3, 33.1e-3);
const OZONE: vec3f = vec3f(0.650e-3, 1.881e-3, 0.085e-3);
const HAZE_ALBEDO: vec3f = vec3f(0.95, 0.95, 0.95);
// Haze in the shade takes its colour from the sky above it.
const HAZE_SHADE: vec3f = vec3f(0.62, 0.92, 1.2);
// Fine dust everywhere, thinning over 1.2 km. Valley haze comes on top, from frame.haze.
const DUST: f32 = 4.4e-3;

// Air, haze and ozone at an altitude. x and z scale the constants above, y is extinction per km.
fn air_density(h: f32) -> vec3f {
    let low = frame.haze.z * exp(-max(h - frame.haze.x, 0.0) * frame.haze.y);
    return vec3f(exp(-h / 8.0), DUST * exp(-h / 1.2) + low, max(0.0, 1.0 - abs(h - 25.0) / 15.0));
}

fn air_extinction(d: vec3f) -> vec3f {
    return RAYLEIGH * d.x + vec3f(d.y) + OZONE * d.z;
}

// sqrt(r^2 - R^2): how far the horizon is.
fn horizon_km(h: f32) -> f32 {
    return sqrt(max(h, 0.0) * (2.0 * PLANET_KM + max(h, 0.0)));
}

// Altitude after going `t` km from altitude h along a ray whose zenith cosine is mu.
fn height_along(h: f32, mu: f32, t: f32) -> f32 {
    let n = h * (2.0 * PLANET_KM + h) + 2.0 * (PLANET_KM + h) * mu * t + t * t;
    return n / (sqrt(max(PLANET_KM * PLANET_KM + n, 0.0)) + PLANET_KM);
}

fn eye_km() -> f32 {
    return max(frame.eye_height * 1e-3, 0.001);
}

// Altitude in km and the sun's zenith cosine at a position. Out in space the altitude is far above AIR_KM.
fn air_place(pos: vec3f) -> vec2f {
    let p = pos * 1e-3;
    let t = length(p);
    let mu = dot(p, frame.eye_up) / max(t, 1e-6);
    let h0 = frame.eye_height * 1e-3;
    let h = height_along(h0, mu, t);
    let sun = ((PLANET_KM + h0) * dot(frame.eye_up, frame.sun_dir) + dot(p, frame.sun_dir)) / (PLANET_KM + h);
    return vec2f(max(h, 0.0), clamp(sun, -1.0, 1.0));
}

fn transmittance_uv(h: f32, mu: f32) -> vec2f {
    let size = vec2f(256.0, 128.0);
    let r = PLANET_KM + h;
    let rho = horizon_km(h);
    let to_top = max((AIR_KM - h) * (2.0 * PLANET_KM + AIR_KM + h), 0.0);
    let d = max(-r * mu + sqrt(max(r * r * mu * mu + to_top, 0.0)), 0.0);
    let near = AIR_KM - h;
    let x = vec2f((d - near) / (rho + AIR_CHORD_KM - near), rho / AIR_CHORD_KM);
    return (clamp(x, vec2f(0.0), vec2f(1.0)) * (size - 1.0) + 0.5) / size;
}

// How much of the sun's disc is above the horizon seen from altitude h.
fn sun_above_horizon(h: f32, mu: f32) -> f32 {
    let r = PLANET_KM + h;
    return smoothstep(-0.0047, 0.0047, (mu + horizon_km(h) / r) * r / PLANET_KM);
}

fn sunlight_at(h: f32, mu: f32) -> vec3f {
    return textureSampleLevel(transmittance_lut, air_sampler, transmittance_uv(h, mu), 0.0).rgb * sun_above_horizon(h, mu);
}

// Above the air sunlight is white, unless it has to pass the planet's edge first.
fn sunlight_in_space(h: f32, mu: f32) -> vec3f {
    let r = PLANET_KM + h;
    let low = r * sqrt(max(1.0 - mu * mu, 0.0)) - PLANET_KM;
    if mu > 0.0 || low > AIR_KM { return vec3f(1.0); }
    let across = (PLANET_KM + low) / (PLANET_KM + AIR_KM);
    let enter = -sqrt(max(1.0 - across * across, 0.0));
    let soft = 0.0047 * r * -mu + 1e-3;
    return textureSampleLevel(transmittance_lut, air_sampler, transmittance_uv(AIR_KM, enter), 0.0).rgb
        * smoothstep(-soft, soft, low);
}

// Sunlight colour reaching an eye-relative position, 0..1, before shadows.
fn sun_transmittance(pos: vec3f) -> vec3f {
    let at = air_place(pos);
    if at.x > AIR_KM { return sunlight_in_space(at.x, at.y); }
    return sunlight_at(at.x, at.y);
}

// Tables over (sun height, altitude) spend their texels around sunset and near the ground.
fn sun_table_uv(h: f32, mu: f32, size: vec2f) -> vec2f {
    let x = vec2f(0.5 + 0.5 * sign(mu) * sqrt(abs(mu)), sqrt(clamp(h / AIR_KM, 0.0, 1.0)));
    return (x * (size - 1.0) + 0.5) / size;
}

// Starlight and airglow, so night is dark but not black.
const NIGHT: vec3f = vec3f(0.9e-4, 1.3e-4, 2.2e-4);

// Sunlight sent back by the moon, strongest when it is full. Casts no shadows.
fn moonlight(normal: vec3f) -> vec3f {
    let to_moon = normalize(frame.moon.xyz);
    let full = 0.5 - 0.5 * dot(to_moon, frame.sun_dir);
    return vec3f(5.5e-4, 6.0e-4, 6.8e-4) * full * full * (0.35 + 0.65 * max(dot(normal, to_moon), 0.0));
}

// The same from thousands of kilometres up. Really it is far too dim to see beside the sunlit half,
// but without it the night side is a hole among the stars.
fn night_from_afar(up: vec3f, normal: vec3f) -> vec3f {
    // Low orbit over the great storm needs it too, or only its lightning would show.
    let far = max(smoothstep(9.0e5, 5.0e6, frame.eye_height), frame.storm.w * smoothstep(1.5e5, 4.5e5, frame.eye_height));
    if far <= 0.0 { return vec3f(0.0); }
    let to_moon = normalize(frame.moon.xyz - frame.planet_center);
    let night = 1.0 - smoothstep(-0.12, 0.10, dot(up, frame.sun_dir));
    return frame.sun_illuminance * vec3f(0.013, 0.018, 0.028) * far * night * (0.14 + 1.25 * pow(max(dot(normal, to_moon), 0.0), 1.4));
}

// What the planet's day side sends out into space, `h` km up along `up`. Real planetshine
// far away is too dim to see beside sunlit dust, so it is helped along with distance.
fn planetshine(up: vec3f, h: f32, normal: vec3f) -> vec3f {
    let size = pow(PLANET_KM / (PLANET_KM + h), 2.0);
    let seen = clamp(dot(up, frame.sun_dir), -1.0, 1.0);
    let angle = acos(seen);
    let day = (sqrt(1.0 - seen * seen) + (PI - angle) * seen) / PI;
    let facing = dot(normal, -up);
    let lit = mix(max(facing, 0.0), 0.5 + 0.5 * facing, sqrt(size));
    return vec3f(0.11, 0.17, 0.27) * size * day * lit * mix(PLANETSHINE_FAR, 1.0, size);
}
const PLANETSHINE_FAR: f32 = 38.0;

// Sunlit moon dust lights what stands on it from below.
fn moon_bounce(pos: vec3f, normal: vec3f) -> vec3f {
    let away = pos - frame.moon.xyz;
    let far = length(away);
    let up = away / far;
    let size = min(pow(frame.moon.w / far, 2.0), 1.0);
    return vec3f(0.20, 0.185, 0.165) * size * max(dot(up, frame.sun_dir), 0.0) * (0.5 - 0.5 * dot(normal, up));
}

fn ember_glow_color() -> vec3f { return vec3f(1.0, 0.30, 0.055); }

// Light from the burning world's lake of fire on a surface facing `normal`.
fn ember_glow(pos: vec3f, normal: vec3f) -> vec3f {
    let to = frame.fire.xyz - pos;
    let far = length(to);
    let r2 = frame.fire.w * frame.fire.w;
    // From its shore it fills half of what lies below the horizon.
    let size = r2 / (r2 + far * far) * exp(-far / 90000.0);
    // Tall things in it are lit at the foot and black at the top.
    let high = max(-dot(to, normalize(frame.fire.xyz - frame.ember.xyz)), 0.0);
    let low = 0.16 + 0.84 / (1.0 + high * high / 3.2e6);
    return ember_glow_color() * 13.0 * size * low * (0.15 + 0.85 * max(dot(normal, to / far), 0.0));
}

// The moon's light and colours. The moon painted in the sky and the ground you land on
// both use these, so nothing changes where one takes over from the other.

// `lowland`, `rust` and `fresh` are 0..1. From the planet the highlands look paler and warmer.
fn moon_albedo(lowland: f32, rust: f32, fresh: f32) -> vec3f {
    let away = smoothstep(10.0, 20.0, length(frame.moon.xyz) / frame.moon.w);
    let highland = mix(vec3f(0.285, 0.285, 0.282), vec3f(0.40, 0.365, 0.315), away);
    let young = mix(vec3f(0.44, 0.44, 0.44), vec3f(0.56, 0.55, 0.53), away);
    let lava = mix(vec3f(0.118, 0.121, 0.127), vec3f(0.105, 0.125, 0.15), away);
    var c = mix(highland, lava, lowland);
    c = mix(c, vec3f(0.36, 0.235, 0.165), rust);
    return mix(c, young, fresh * 0.75);
}

// Sunlight on dust: `n` is the fine shape, `broad` the lie of the land under it.
fn moon_sunlight(n: vec3f, broad: vec3f, v: vec3f) -> vec3f {
    let lit = max(dot(n, frame.sun_dir), 0.0) * smoothstep(-0.05, 0.09, dot(broad, frame.sun_dir));
    // Dust sends light back the way it came, so the lit face stays bright to its rim, but
    // enough plain shading is left to see that it is round.
    let toward_eye = max(dot(broad, v), 0.02);
    return vec3f(1.0, 0.98, 0.95) * 0.72 * mix(lit, 1.4 * lit / (lit + toward_eye), 0.4);
}

// What reaches dust the sun does not. `up` is away from the moon's centre.
fn moon_shade(pos: vec3f, n: vec3f, up: vec3f, bright: f32) -> vec3f {
    let to_planet = frame.planet_center - pos;
    let far = length(to_planet);
    let planet = planetshine(-to_planet / far, far * 1e-3 - PLANET_KM, n);
    // By day the ground around throws light back too. Really it is grey and faint. Blue and
    // stronger, it keeps shadows deep but lets shapes show in them.
    let bounce = saturate(dot(up, frame.sun_dir) * 2.0) * (0.5 - 0.35 * dot(n, up)) * bright;
    return planet + bounce * vec3f(1.25, 2.3, 3.5);
}

// Kilometres from the great storm's middle along the ground.
fn storm_away(pos: vec3f) -> f32 {
    let up = up_at(pos);
    let away = pos - frame.storm.xyz;
    return length(away - up * dot(away, up)) * 1e-3;
}

// How dark its clouds make a place, 0 to 1. Both shapes match storm.rs.
fn storm_gloom(pos: vec3f) -> f32 {
    if frame.storm.w <= 0.0 { return 0.0; }
    let away = storm_away(pos);
    return smoothstep(20.0, 36.0, away) * (1.0 - smoothstep(106.0, 146.0, away)) * (1.0 - smoothstep(2.2, 8.5, height_km(pos)));
}

fn storm_rain(pos: vec3f) -> f32 {
    if frame.storm.w <= 0.0 { return 0.0; }
    let away = storm_away(pos);
    return smoothstep(23.0, 31.0, away) * (1.0 - smoothstep(95.0, 135.0, away)) * (1.0 - smoothstep(1.2, 3.2, height_km(pos)));
}

fn height_km(pos: vec3f) -> f32 {
    let u = dot(pos, pos) - 2.0 * dot(pos, frame.planet_center);
    return (frame.eye_height + u / (length(pos - frame.planet_center) + frame.planet_radius + frame.eye_height)) * 0.001;
}

const BOLT_COLOR: vec3f = vec3f(0.78, 0.86, 1.15);

// Lightning on a surface: from above, through the clouds.
fn bolt_light(pos: vec3f, normal: vec3f) -> vec3f {
    var sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let bolt = frame.bolts[i];
        if bolt.w <= 0.0 { continue; }
        let to = bolt.xyz - pos;
        let d2 = dot(to, to);
        sum += bolt.w * (0.6 + 0.4 * dot(to, normal) / sqrt(d2 + 1.0)) / (1.0 + d2 / 1.0e8);
    }
    return BOLT_COLOR * sum * 1.3;
}

// Light from the whole sky on a surface facing `normal`, including light bounced off the ground.
fn sky_irradiance(pos: vec3f, normal: vec3f) -> vec3f {
    let sky = steady_irradiance(pos, normal);
    if frame.storm.w <= 0.0 || frame.storm_here.z <= 0.0 { return sky; }
    return sky + frame.sun_illuminance * bolt_light(pos, normal) * (0.25 + 0.75 * storm_gloom(pos));
}

// The same without lightning, for what is averaged over several frames.
fn steady_irradiance(pos: vec3f, normal: vec3f) -> vec3f {
    let sky = clear_irradiance(pos, normal);
    let gloom = storm_gloom(pos);
    if gloom <= 0.0 { return sky; }
    // Under kilometres of cloud little is left of the sky's light, and none of its blue.
    let grey = dot(sky, vec3f(0.25, 0.6, 0.15)) * vec3f(0.80, 1.0, 1.02);
    return mix(sky, grey * 0.24 * (0.75 + 0.25 * dot(normal, up_at(pos))), gloom);
}

fn clear_irradiance(pos: vec3f, normal: vec3f) -> vec3f {
    let up = up_at(pos);
    let at = air_place(pos);
    let space = smoothstep(AIR_KM, 3.0 * AIR_KM, at.x);
    if space >= 1.0 {
        return frame.sun_illuminance * (planetshine(up, at.x, normal) + moon_bounce(pos, normal)) + ember_glow(pos, normal);
    }
    let uv = sun_table_uv(at.x, at.y, vec2f(64.0, 16.0));
    let even = textureSampleLevel(irradiance_lut, air_sampler, uv, 0, 0.0).rgb;
    let upward = textureSampleLevel(irradiance_lut, air_sampler, uv, 1, 0.0).rgb;
    let sunward = textureSampleLevel(irradiance_lut, air_sampler, uv, 2, 0.0).rgb;
    let side = frame.sun_dir - up * at.y;
    let toward = dot(normal, side) / max(length(side), 1e-3);
    let light = max(even + upward * dot(normal, up) + sunward * toward, even * 0.1);
    let on_ground = light + NIGHT + moonlight(normal);
    if space <= 0.0 { return frame.sun_illuminance * on_ground; }
    return frame.sun_illuminance * mix(on_ground, planetshine(up, at.x, normal), space);
}

fn rayleigh_phase(mu: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + mu * mu);
}

fn lobe(mu: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * mu, 1e-4), 1.5));
}

// Haze throws light forward: a tight gold glow around the sun and a wide, cooler one, so
// air is warm towards the sun and blue away from it.
fn haze_phase(mu: f32) -> vec3f {
    return 0.6 * lobe(mu, 0.8) * vec3f(1.08, 0.94, 0.72) + 0.4 * lobe(mu, 0.45) * vec3f(0.78, 0.96, 1.12);
}

// Where a ray from the eye runs through the air, km. `ground` is true for rays that end on it.
struct AirSpan { start: f32, end: f32 };
fn air_span(h: f32, mu: f32, ground: bool) -> AirSpan {
    let r = PLANET_KM + h;
    let b = r * mu;
    let over = (h - AIR_KM) * (2.0 * PLANET_KM + h + AIR_KM);
    let root = sqrt(max(b * b - over, 0.0));
    let start = select(0.0, max(-b - root, 0.0), h > AIR_KM);
    if ground {
        let rho = horizon_km(h);
        return AirSpan(start, max(rho * rho / max(-b + sqrt(max(b * b - rho * rho, 0.0)), 1e-6), start));
    }
    return AirSpan(start, max(-b + root, start));
}

const SKY_SIZE: vec2f = vec2f(64.0, 96.0);
const AIR_SIZE: vec3f = vec3f(48.0, 32.0, 32.0); // y and z are each stored twice

// The horizon's zenith angle, and the zenith angle where air ends above it.
fn sky_angles(h: f32) -> vec2f {
    let horizon = 0.5 * PI + atan2(horizon_km(h), PLANET_KM);
    if h <= AIR_KM { return vec2f(horizon, 0.0); }
    let over = sqrt((h - AIR_KM) * (2.0 * PLANET_KM + h + AIR_KM));
    return vec2f(horizon, 0.5 * PI + atan2(over, PLANET_KM + AIR_KM));
}

// A direction as (azimuth from the sun 0..1, 0..1 away from the horizon, 1 if it meets the ground).
// y passes 1 where a ray misses the air.
fn sky_coord(dir: vec3f) -> vec3f {
    let mu = clamp(dot(dir, frame.eye_up), -1.0, 1.0);
    let flat_dir = dir - frame.eye_up * mu;
    let flat_sun = frame.sun_dir - frame.eye_up * dot(frame.eye_up, frame.sun_dir);
    let azimuth = acos(clamp(dot(flat_dir, flat_sun) / max(length(flat_dir) * length(flat_sun), 1e-6), -1.0, 1.0)) / PI;
    let angles = sky_angles(eye_km());
    let above = angles.x - acos(mu);
    if above < 0.0 {
        return vec3f(azimuth, sqrt(-above / (PI - angles.x)), 1.0);
    }
    return vec3f(azimuth, sqrt(above / (angles.x - angles.y)), 0.0);
}

// Low down, distances near the eye get the most slices. Higher up both ends do, so that
// looking down still resolves the haze on the ground.
const LOW_EYE: f32 = 3000.0;
fn slice_of(x: f32) -> f32 {
    let t = clamp(x, 0.0, 1.0);
    return select(acos(1.0 - 2.0 * t) / PI, pow(t, 1.0 / 3.0), frame.eye_height < LOW_EYE);
}
fn slice_distance(w: f32) -> f32 {
    return select(0.5 - 0.5 * cos(w * PI), w * w * w, frame.eye_height < LOW_EYE);
}

// Slices stop well past anything solid instead of running out to space.
fn air_volume_span(h: f32, mu: f32, ground: bool) -> AirSpan {
    let span = air_span(h, mu, ground);
    return AirSpan(span.start, min(span.end, span.start + 1.5 * horizon_km(min(h, AIR_KM)) + 250.0 + 2.0 * max(h - AIR_KM, 0.0)));
}

// How much blue air to leave out looking down from high up. 0 is what physics says.
const CLEAR_AIR: f32 = 0.6;

struct Air {
    // Light the air adds in front.
    light: vec3f,
    // How much of the background survives, per colour.
    through: vec3f,
};

fn air_from(main: vec4f, haze: vec4f, mu_sun: f32) -> Air {
    return Air(
        (main.rgb + haze.rgb * haze_phase(mu_sun)) * frame.sun_illuminance * (1.0 - 0.85 * frame.storm_here.x),
        exp(-RAYLEIGH * main.a - vec3f(haze.a)),
    );
}

// Air between the eye and a position.
fn air_to(pos: vec3f) -> Air {
    return air_along(pos, CLEAR_AIR);
}

fn air_along(pos: vec3f, clear_air: f32) -> Air {
    let t = length(pos);
    let dir = pos / max(t, 1e-3);
    let at = sky_coord(dir);
    if at.y > 1.0 { return Air(vec3f(0.0), vec3f(1.0)); }
    let span = air_volume_span(eye_km(), dot(dir, frame.eye_up), at.z > 0.5);
    let w = slice_of((t * 1e-3 - span.start) / max(span.end - span.start, 1e-6));
    let texel = vec3f(at.x, at.y, w) * (AIR_SIZE - 1.0) + 0.5 + vec3f(0.0, at.z * AIR_SIZE.y, 0.0);
    let size = AIR_SIZE * vec3f(1.0, 2.0, 2.0);
    let main = textureSampleLevel(air_lut, air_sampler, texel / size, 0.0);
    let haze = textureSampleLevel(air_lut, air_sampler, (texel + vec3f(0.0, 0.0, AIR_SIZE.z)) / size, 0.0);
    // From high up, real air veils the ground in blue. Let more of the ground through
    // straight down, and leave the horizon and its glow as they are.
    let clear = 1.0 - clear_air * at.z * smoothstep(0.1, 0.6, at.y) * smoothstep(4000.0, 25000.0, frame.eye_height);
    return air_from(main * clear, haze, dot(dir, frame.sun_dir));
}

// The open sky in a direction, without sun disc or stars. Good for reflections.
// Below the horizon it returns the horizon.
fn sky_air(dir: vec3f) -> Air {
    let at = sky_coord(dir);
    if at.z < 0.5 && at.y > 1.0 { return Air(vec3f(0.0), vec3f(1.0)); }
    let uv = (vec2f(at.x, at.y * (1.0 - at.z)) * (SKY_SIZE - 1.0) + 0.5) / SKY_SIZE;
    let main = textureSampleLevel(sky_lut, air_sampler, uv, 0, 0.0);
    let haze = textureSampleLevel(sky_lut, air_sampler, uv, 1, 0.0);
    return air_from(main, haze, dot(dir, frame.sun_dir));
}

fn sky_radiance(dir: vec3f) -> vec3f {
    return sky_air(dir).light;
}

// Air between the eye and `pos`: rgb is light added, a is how much of the background is left.
fn air_between(pos: vec3f) -> vec4f {
    let air = air_to(pos);
    return vec4f(air.light, dot(air.through, vec3f(0.3, 0.5, 0.2)));
}

fn apply_haze(color: vec3f, pos: vec3f) -> vec3f {
    let air = air_to(pos);
    return color * air.through + air.light;
}
