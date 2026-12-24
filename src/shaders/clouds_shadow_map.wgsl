// Cloud shadow for any pass. Written once a frame before anything else is drawn.

struct CloudShade {
    // Axes across the sunlight. x.w: 1 once the map holds something.
    x: vec4f,
    y: vec4f,
    // xy: centre relative to the eye along those axes. zw: half widths in metres.
    levels: array<vec4f, 3>,
};
@group(1) @binding(4) var<uniform> cloud_shade: CloudShade;
@group(1) @binding(5) var cloud_shade_tex: texture_2d_array<f32>;
@group(1) @binding(6) var cloud_shade_sampler: sampler;

// Share of sunlight that gets through the clouds to an eye-relative position, and the optical depth it crossed.
fn cloud_shade_at(pos: vec3f) -> vec2f {
    let at = vec2f(dot(pos, cloud_shade.x.xyz), dot(pos, cloud_shade.y.xyz));
    let u = dot(pos, pos) - 2.0 * dot(pos, frame.planet_center);
    let r = frame.planet_radius + frame.eye_height;
    let height = (frame.eye_height + u / (length(pos - frame.planet_center) + r)) * 0.001;
    var sum = vec2f(0.0);
    var left = 1.0;
    for (var i = 0; i < 3; i++) {
        let level = cloud_shade.levels[i];
        let p = (at - level.xy) / level.zw;
        let edge = max(abs(p.x), abs(p.y));
        if edge < 0.98 {
            let s = textureSampleLevel(cloud_shade_tex, cloud_shade_sampler, p * 0.5 + 0.5, i, 0.0);
            let share = left * (1.0 - smoothstep(0.8, 0.98, edge));
            // Shade builds up steadily between the cloud's top and its base.
            let under = clamp((s.g - height) / max(s.g - s.b, 0.05), 0.0, 1.0);
            sum += share * vec2f(mix(1.0, s.r, under), s.a * under);
            left -= share;
            if left < 0.01 { break; }
        }
    }
    return mix(vec2f(1.0, 0.0), sum + vec2f(left, 0.0), cloud_shade.x.w);
}

// How overcast the sky is over an eye-relative position, averaged over the kilometres around, and the share of sunlight
// that comes down through those clouds from all sides. A few clouds in a blue sky count as none.
fn overcast_at(pos: vec3f) -> vec2f {
    // Laid out like the widest shadow map.
    let level = cloud_shade.levels[2];
    let p = (vec2f(dot(pos, cloud_shade.x.xyz), dot(pos, cloud_shade.y.xyz)) - level.xy) / level.zw;
    let edge = max(abs(p.x), abs(p.y));
    if cloud_shade.x.w < 0.5 || edge > 0.98 { return vec2f(0.0); }
    let s = textureSampleLevel(cloud_shade_tex, cloud_shade_sampler, p * 0.5 + 0.5, 3, 0.0);
    let height = height_km(pos);
    let under = clamp((s.b - height) / max(s.b - s.a, 0.3), 0.0, 1.0);
    // High mountains stand among the clouds, with open sky above them.
    let over = smoothstep(0.60, 0.88, s.r) * under * (1.0 - smoothstep(0.8, 0.98, edge)) * (1.0 - smoothstep(2.4, 3.4, height));
    if over <= 0.0 { return vec2f(0.0); }
    // Where the sun gets through all the same, as on a mountain that stands above the clouds around it, the sky is as ever.
    let own = textureSampleLevel(cloud_shade_tex, cloud_shade_sampler, p * 0.5 + 0.5, 2, 0.0);
    let shaded = (1.0 - own.r) * clamp((own.g - height) / max(own.g - own.b, 0.05), 0.0, 1.0);
    return vec2f(over * smoothstep(0.05, 0.45, shaded), s.g);
}

// Light from the whole sky, clouds included, on a surface facing `normal`. Under a grey sky the clouds are the lamp:
// what they take from the sun comes down from everywhere, brightest overhead and a little cooler than sunlight.
fn sky_light(pos: vec3f, normal: vec3f) -> vec3f {
    let clear = sky_irradiance(pos, normal);
    let over = overcast_at(pos);
    if over.x <= 0.0 { return clear; }
    let up = up_at(pos);
    let sun = sun_transmittance(pos);
    let grey = mix(sun, vec3f(luminance(sun)), 0.6) * vec3f(0.94, 1.0, 1.08);
    let down = frame.sun_illuminance * grey * max(dot(up, frame.sun_dir), 0.0) * over.y;
    let light = (down + luminance(clear) * 0.4) * (0.62 + 0.38 * dot(normal, up));
    return mix(clear, light, over.x * (1.0 - storm_gloom(pos)));
}

fn cloud_depth_to_sun(pos: vec3f) -> f32 {
    return cloud_shade_at(pos).y;
}

fn cloud_shadow(pos: vec3f) -> f32 {
    return cloud_shade_at(pos).x;
}
