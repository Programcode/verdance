// Cloud shadow for any pass. Written once a frame before anything else is drawn.

struct CloudShade {
    // Axes across the sunlight. x.w: 1 once the map holds something.
    x: vec4f,
    y: vec4f,
    // xy: centre relative to the eye along those axes. z: half width in metres.
    levels: array<vec4f, 3>,
};
@group(1) @binding(4) var<uniform> cloud_shade: CloudShade;
@group(1) @binding(5) var cloud_shade_tex: texture_2d_array<f32>;
@group(1) @binding(6) var cloud_shade_sampler: sampler;

// How much cloud the sun crosses to reach an eye-relative position, in optical depths.
fn cloud_depth_to_sun(pos: vec3f) -> f32 {
    let at = vec2f(dot(pos, cloud_shade.x.xyz), dot(pos, cloud_shade.y.xyz));
    let u = dot(pos, pos) - 2.0 * dot(pos, frame.planet_center);
    let r = frame.planet_radius + frame.eye_height;
    let height = (frame.eye_height + u / (length(pos - frame.planet_center) + r)) * 0.001;
    var sum = 0.0;
    var left = 1.0;
    for (var i = 0; i < 3; i++) {
        let level = cloud_shade.levels[i];
        let p = (at - level.xy) / level.z;
        let edge = max(abs(p.x), abs(p.y));
        if edge < 0.98 {
            let s = textureSampleLevel(cloud_shade_tex, cloud_shade_sampler, p * 0.5 + 0.5, i, 0.0);
            let share = left * (1.0 - smoothstep(0.8, 0.98, edge));
            // Depth builds up steadily between the cloud's top and its base.
            sum += share * s.r * clamp((s.g - height) / max(s.g - s.b, 0.05), 0.0, 1.0);
            left -= share;
            if left < 0.01 { break; }
        }
    }
    return sum * cloud_shade.x.w;
}

// Share of sunlight that gets through the clouds to an eye-relative position, 0..1.
fn cloud_shadow(pos: vec3f) -> f32 {
    let depth = cloud_depth_to_sun(pos);
    // Thick cloud still passes some light, scattered many times on the way.
    return max(exp(-depth), 0.55 * exp(-depth * 0.22));
}
