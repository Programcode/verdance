@group(1) @binding(0) var depth_tex: texture_depth_2d;

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let depth = textureLoad(depth_tex, vec2i(in.pos.xy), 0);
    let ray = view_ray(in.uv);
    if depth > 0.0 {
        return air_between(position_at(in.uv, depth));
    }
    // Where the ray leaves the air, or nothing to draw at all.
    let top = frame.planet_radius + 100000.0;
    let b = dot(frame.planet_center, ray);
    let c = dot(frame.planet_center, frame.planet_center) - top * top;
    let disc = b * b - c;
    let sun = smoothstep(0.99998, 0.99999, dot(ray, frame.sun_dir)) * 4000.0;
    if disc < 0.0 || b + sqrt(max(disc, 0.0)) < 0.0 {
        return vec4f(vec3f(sun), 0.0);
    }
    let air = air_between(ray * (b + sqrt(disc)));
    return vec4f(air.rgb + sun * air.a, 0.0);
}
