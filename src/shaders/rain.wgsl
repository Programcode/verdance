// Rain close to the eye: drops drawn out along the way they fall, on sheets wrapped around the line of their fall.

@group(1) @binding(0) var depth_map: texture_depth_2d;

fn drop_hash(p: vec2f) -> vec3f {
    var q = fract(vec3f(p.xyx) * vec3f(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yzz) * q.zyx);
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let rain = frame.storm_here.y;
    let ray = view_ray(in.uv);
    let depth = textureLoad(depth_map, vec2i(in.pos.xy), 0);
    var reach = 1e9;
    if depth > 0.0 { reach = length(position_at(in.uv, depth)); }
    let fall = frame.storm_fall.xyz;
    let side = normalize(cross(fall, vec3f(0.31, 0.83, -0.46)));
    let other = cross(fall, side);
    let along = dot(ray, fall);
    let out = sqrt(max(1.0 - along * along, 1e-4));
    let round = atan2(dot(ray, other), dot(ray, side)) / 6.2831853 + 0.5;
    // Radians in a pixel.
    let pixel = 2.0 * length(view_ray(in.uv + vec2f(0.5 / frame.size.x, 0.0)) - ray);
    var sum = 0.0;
    var far = 1.6;
    for (var i = 0; i < 5; i++) {
        let t = far / out;
        if t < reach {
            // A tenth of a metre of blur along the fall for a drop a few millimetres wide.
            let columns = floor(6.2831853 * far / 0.16);
            let u = round * columns;
            let tall = 1.1 + 0.25 * far;
            let own = drop_hash(vec2f(floor(u), f32(i) * 57.0));
            let v = (along * t - frame.storm_fall.w + dot(frame.eye_wrapped, fall)) / tall + own.x * 7.0;
            let cell = drop_hash(vec2f(floor(u), floor(v) + f32(i) * 131.0));
            let wide = max(0.0035, pixel * t * 0.7);
            let off = (fract(u) - 0.2 - 0.6 * cell.x) * 0.16;
            let streak = exp(-off * off / (wide * wide)) * min(0.0035 / wide, 1.0);
            let length = 0.35 + 0.3 * cell.y;
            let y = fract(v);
            sum += streak * smoothstep(0.0, 0.08, y) * (1.0 - smoothstep(length - 0.1, length, y)) * step(cell.z, 0.25 + 0.6 * rain);
        }
        far *= 1.9;
    }
    // Straight up and down the sheets close in on a point.
    let seen = saturate(sum * 0.45) * rain * smoothstep(0.05, 0.35, out);
    let light = sky_irradiance(ray * 5.0, frame.eye_up) / 3.14159;
    return vec4f(light * 1.5 * seen, 1.0 - seen * 0.55);
}
