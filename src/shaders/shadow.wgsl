// Sun shadows. Uses bind group 1.
//
//   shadow_at(pos, normal)  soft shadow for a surface, 0 = shade, 1 = sun
//   shadow_fast(pos)        one filtered tap, for mist, water and small plants
//   sky_open(pos)           share of the sky seen past the canopy, for ambient light
//   glow_light(pos, normal) light from luminous plants nearby, before the surface colour
//
// `pos` is relative to the eye, like everything else on the GPU. The levels are
// squares of fixed world size around the eye, each five times wider than the last.

struct ShadowLevel {
    // Eye-relative metres to map uv (xy) and depth (z, 0 towards the sun).
    to_map: mat4x4f,
    // Texel size in metres, depth range in metres, layer. Last, on the widest level: 1 to leave it out for near things.
    info: vec4f,
}

struct Glow {
    // Eye-relative position, w: reach.
    pos: vec4f,
    color: vec4f,
}

struct Shadow {
    levels: array<ShadowLevel, 6>,
    // Level count, filter taps, tangent of the sun's half angle, frame noise.
    params: vec4f,
    // Direction to the sun, w: number of glows.
    sun: vec4f,
    zenith: ShadowLevel,
    glows: array<Glow, 16>,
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

// Away from the ground of whichever body `pos` is on.
fn shadow_up(pos: vec3f) -> vec3f {
    let ember = pos - frame.ember.xyz;
    if dot(ember, ember) < 9.0 * frame.ember.w * frame.ember.w { return normalize(ember); }
    let moon = pos - frame.moon.xyz;
    return normalize(select(pos - frame.planet_center, moon, dot(moon, moon) < 9.0 * frame.moon.w * frame.moon.w));
}

// The widest level reaches far enough towards the sun to catch whole ridges.
fn shadow_far(pos: vec3f, level: u32) -> f32 {
    let last = u32(shadow.params.x) - 1u;
    // Inside something built, the near maps see everything and the widest is too coarse for its windows.
    if level >= last || shadow.levels[last].info.w > 0.5 {
        return 1.0;
    }
    let texel = shadow.levels[last].info.x;
    let up = shadow_up(pos);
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

    // Past the two finest maps a texel is wider than any soft edge, so just smooth the texels.
    if level >= 2u {
        var some = 0.0;
        for (var i = 0; i < 4; i++) {
            let a = (f32(i) + noise) * 1.5707963;
            some += shadow_tap(level, p.xy + vec2f(cos(a), sin(a)) * 1.2 * info.x * scale, depth) * 0.25;
        }
        if some <= 0.0 {
            return 0.0;
        }
        return some * shadow_far(pos, level);
    }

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

// Tint for direct sunlight on surfaces. A low sun lights what faces it in gold while the sky
// keeps the shade cool. From above the air, or with the sun high, light is as physics has it.
fn warm_sun() -> vec3f {
    let low = 1.0 - smoothstep(0.35, 0.7, dot(frame.eye_up, frame.sun_dir));
    let near = 1.0 - smoothstep(12.0, 16.0, log2(max(frame.eye_height, 1.0)));
    return mix(vec3f(1.0), vec3f(1.2, 1.0, 0.64), low * near);
}

fn sky_tap(p: vec3f, away: vec2f) -> f32 {
    return textureSampleCompareLevel(shadow_map, shadow_compare, p.xy + away, i32(shadow.zenith.info.z), p.z);
}

// The deepest shade still gets a little light, from gaps too small for the map.
const DEEP_SHADE: f32 = 0.17;

fn sky_place(pos: vec3f) -> vec4f {
    let info = shadow.zenith.info;
    let p = (shadow.zenith.to_map * vec4f(pos, 1.0)).xyz;
    let edge = max(abs(p.x - 0.5), abs(p.y - 0.5));
    let inside = select(0.0, 1.0 - smoothstep(0.36, 0.46, edge), info.w > 0.5 && p.z > 0.0 && p.z < 1.0);
    return vec4f(p.xy, p.z - 0.5 / info.y, inside);
}

// Map uv per metre.
fn sky_scale() -> f32 {
    return 1.0 / (shadow.zenith.info.x * f32(textureDimensions(shadow_map).x));
}

fn sky_open(pos: vec3f) -> f32 {
    let p = sky_place(pos);
    if p.w <= 0.0 {
        return 1.0;
    }
    let spin = shadow_noise(pos) * 6.2831853;
    let scale = sky_scale();
    var open = 0.0;
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 2.3999632 + spin;
        // Most taps lie close by, some reach out to the next clearing.
        let r = 0.8 + 9.0 * f32(i) / 7.0;
        open += sky_tap(p.xyz, vec2f(cos(a), sin(a)) * r * scale);
    }
    return mix(1.0, mix(DEEP_SHADE, 1.0, open / 8.0), p.w);
}

fn sky_open_fast(pos: vec3f, noise: f32) -> f32 {
    let p = sky_place(pos);
    let a = noise * 6.2831853;
    let open = sky_tap(p.xyz, vec2f(cos(a), sin(a)) * (1.0 + 7.0 * fract(noise * 5.7)) * sky_scale());
    return mix(1.0, mix(DEEP_SHADE, 1.0, open), p.w);
}

fn glow_light(pos: vec3f, normal: vec3f) -> vec3f {
    var sum = vec3f(0.0);
    for (var i = 0u; i < u32(shadow.sun.w); i++) {
        let g = shadow.glows[i];
        let to = g.pos.xyz - pos;
        let d2 = dot(to, to);
        let fade = saturate(1.0 - d2 * d2 / pow(g.pos.w, 4.0));
        // Wrapped, because a plant glows from all over and not from one point.
        let facing = saturate(dot(to, normal) / sqrt(d2 + 1e-4) * 0.65 + 0.35);
        sum += g.color.rgb * facing * fade * fade / (d2 + 0.06);
    }
    return sum;
}
