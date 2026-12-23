// Sun shadows. Uses bind group 1.
//
//   shadow_at(pos, normal)  soft shadow for a surface, 0 = shade, 1 = sun
//   shadow_fast(pos)        one filtered tap, for mist, water and small plants
//
// `pos` is relative to the eye, like everything else on the GPU. The levels are
// squares of fixed world size around the eye, each five times wider than the last.

struct ShadowLevel {
    // Eye-relative metres to map uv (xy) and depth (z, 0 towards the sun).
    to_map: mat4x4f,
    // Texel size in metres, depth range in metres, layer, unused.
    info: vec4f,
}

struct Shadow {
    levels: array<ShadowLevel, 6>,
    // Level count, filter taps, tangent of the sun's half angle, frame noise.
    params: vec4f,
    // Normalized direction to the sun the maps were made for.
    sun: vec4f,
}

@group(1) @binding(0) var<uniform> shadow: Shadow;
@group(1) @binding(1) var shadow_map: texture_depth_2d_array;
@group(1) @binding(2) var shadow_compare: sampler_comparison;
@group(1) @binding(3) var shadow_point: sampler;

fn shadow_noise(pos: vec3f) -> f32 {
    let clip = frame.view_proj * vec4f(pos, 1.0);
    let pixel = floor((clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5) * frame.size);
    return fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715))) + shadow.params.w);
}

fn shadow_project(level: u32, pos: vec3f) -> vec3f {
    return (shadow.levels[level].to_map * vec4f(pos, 1.0)).xyz;
}

// The finest level that holds `pos`. Levels swap over a dithered band, so the
// change of sharpness never shows as a line.
fn shadow_level(pos: vec3f, noise: f32) -> u32 {
    let count = u32(shadow.params.x);
    for (var i = 0u; i < count; i++) {
        let p = shadow_project(i, pos);
        let edge = max(abs(p.x - 0.5), abs(p.y - 0.5));
        if edge < 0.49 - 0.06 * noise && p.z > 0.0 && p.z < 1.0 {
            return i;
        }
    }
    return count;
}

fn shadow_tap(level: u32, uv: vec2f, depth: f32) -> f32 {
    return textureSampleCompareLevel(shadow_map, shadow_compare, uv, i32(shadow.levels[level].info.z), depth);
}

// The widest level reaches far enough towards the sun to catch whole ridges.
fn shadow_far(pos: vec3f, level: u32) -> f32 {
    let last = u32(shadow.params.x) - 1u;
    if level >= last {
        return 1.0;
    }
    let texel = shadow.levels[last].info.x;
    let up = normalize(pos - frame.planet_center);
    let p = shadow_project(last, pos + (up + shadow.sun.xyz) * texel * 2.0);
    if any(p < vec3f(0.0)) || any(p > vec3f(1.0)) {
        return 1.0;
    }
    return shadow_tap(last, p.xy, p.z);
}

fn shadow_fast(pos: vec3f) -> f32 {
    let level = shadow_level(pos, 0.5);
    if level >= u32(shadow.params.x) {
        return 1.0;
    }
    let p = shadow_project(level, pos);
    let near = shadow_tap(level, p.xy, p.z - shadow.levels[level].info.x * 1.5 / shadow.levels[level].info.y);
    if near <= 0.0 {
        return 0.0;
    }
    return near * shadow_far(pos, level);
}

fn shadow_at(pos: vec3f, normal: vec3f) -> f32 {
    let noise = shadow_noise(pos);
    let level = shadow_level(pos, noise);
    if level >= u32(shadow.params.x) {
        return 1.0;
    }
    let info = shadow.levels[level].info;
    let slope = sqrt(saturate(1.0 - pow(dot(normal, shadow.sun.xyz), 2.0)));
    let p = shadow_project(level, pos + normal * info.x * (0.6 + 1.8 * slope));
    let depth = p.z - 0.6 * info.x / info.y;
    // Map uv per metre, and the angle that spins the sample disc per pixel.
    let scale = 1.0 / (info.x * f32(textureDimensions(shadow_map).x));
    let spin = noise * 6.2831853;
    let taps = i32(shadow.params.y);

    // How far away is whatever blocks the sun? Distant leaves cast soft shadows,
    // near ones crisp shadows, and gaps in the canopy become round spots of light.
    let search = clamp(12.0 * shadow.params.z, 1.5 * info.x, 14.0 * info.x) * scale;
    let search_taps = max(taps / 2, 4);
    var blockers = 0.0;
    var blocked = 0.0;
    for (var i = 0; i < search_taps; i++) {
        let r = sqrt((f32(i) + noise) / f32(search_taps));
        let a = f32(i) * 2.3999632 + spin;
        let d = textureSampleLevel(shadow_map, shadow_point, p.xy + vec2f(cos(a), sin(a)) * r * search, i32(info.z), 0);
        if d < depth {
            blockers += 1.0;
            blocked += d;
        }
    }
    if blockers < 0.5 {
        return shadow_far(pos, level);
    }
    let gap = max(depth - blocked / blockers, 0.0) * info.y;
    let radius = clamp(gap * shadow.params.z, 0.9 * info.x, 16.0 * info.x) * scale;
    var lit = 0.0;
    for (var i = 0; i < taps; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(taps));
        let a = f32(i) * 2.3999632 + spin;
        lit += shadow_tap(level, p.xy + vec2f(cos(a), sin(a)) * r * radius, depth);
    }
    lit /= f32(taps);
    if lit <= 0.0 {
        return 0.0;
    }
    return lit * shadow_far(pos, level);
}
