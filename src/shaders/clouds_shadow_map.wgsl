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

fn cloud_depth_to_sun(pos: vec3f) -> f32 {
    return cloud_shade_at(pos).y;
}

fn cloud_shadow(pos: vec3f) -> f32 {
    return cloud_shade_at(pos).x;
}
