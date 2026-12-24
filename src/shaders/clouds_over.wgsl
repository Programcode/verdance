// Lays the low resolution clouds over the full image without bleeding across edges.

@group(2) @binding(0) var depth_tex: texture_depth_2d;
@group(2) @binding(1) var clouds_tex: texture_2d<f32>;

fn away(depth: f32) -> f32 {
    return select(0.1 / depth, 1e7, depth <= 0.0);
}

// From thousands of kilometres up the layer is thinner than a pixel. One look at the map, drawn at
// full resolution, then says more than a march could.
fn far_layer(ray: vec3f, limit: f32) -> vec4f {
    let clear = vec4f(0.0, 0.0, 0.0, 1.0);
    let t = cross_height(ray, 4000.0);
    if t.x > t.y || t.x <= 0.0 || t.x * 0.98 > limit { return clear; }
    let p = ray * t.x;
    let up = up_at(p);
    let facing = max(-dot(ray, up), 0.02);
    // Between the pixel's size along and across the slope.
    let pixel = t.x * field.pick.w / f32(field.steps.z);
    let blur = pixel / sqrt(max(facing, 0.08));
    let w = weather_at(p, blur);
    let share = hidden_by(w.r);
    let veil = clamp(w.b * 1.2 - 0.22, 0.0, 1.0) * 0.5;
    // Slanting sight meets the sides of clouds as well as their tops.
    let hidden = 1.0 - pow(1.0 - share * 0.985, mix(1.0, 1.7, 1.0 - facing));
    let sun_up = dot(up, frame.sun_dir);
    // Unlit clouds at the rim would only bite notches out of the thin glow of the air.
    let rim = mix(smoothstep(0.05, 0.4, facing), 1.0, smoothstep(-0.15, 0.02, sun_up));
    let covered = (1.0 - (1.0 - hidden) * (1.0 - veil)) * rim;
    if covered < 0.002 { return clear; }

    // Higher banks between here and the sun give the pattern relief.
    let reach = max(blur * 1.4, 22000.0);
    let toward = weather_at(p + normalize(frame.sun_dir - up * sun_up + ray * 1e-4) * reach, blur);
    let rise = (toward.r + toward.g * 0.6) - (w.r + w.g * 0.6);
    let slant = 1.0 / max(sun_up, 0.12);
    let deep = SHADED_SIDES + max(0.25 + rise * 1.6, 0.0) * min(slant, 4.0);

    let mu = dot(ray, frame.sun_dir);
    let sun = frame.sun_illuminance * sun_transmittance(p);
    let sky = (sky_irradiance(p, up) + night_from_afar(up, up)) / 3.14159;
    // Sheets are greyer than heaps, and low sun spreads over more cloud.
    let bright = mix(0.8, 1.12, smoothstep(0.1, 0.6, w.g)) * pow(max(sun_up, 0.02), 0.35);
    let thick = sun * scattered(deep, mu) * bright + sky * 0.62;
    let thin = sun * (cloud_lobe(mu, 0.75) * 0.45 + 0.105) + sky * 0.9;
    let color = mix(thick, thin, veil * (1.0 - hidden) * rim / covered);
    return vec4f(apply_haze(color, p) * covered, 1.0 - covered);
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let far = field.far_away.x;
    var layer = vec4f(0.0);
    if far > 0.0 {
        let depth = textureLoad(depth_tex, vec2i(in.pos.xy), 0);
        var limit = 1e12;
        if depth > 0.0 { limit = length(position_at(in.uv, depth)); }
        layer = far_layer(view_ray(in.uv), limit);
        if far >= 1.0 { return layer; }
    }
    let size = vec2i(textureDimensions(clouds_tex));
    let scale = f32(field.steps.z);
    let mine = away(textureLoad(depth_tex, vec2i(in.pos.xy), 0));
    let at = in.pos.xy / scale - 0.5 - field.shift.xy;
    let corner = vec2i(floor(at));
    let f = at - floor(at);
    var sum = vec4f(0.0);
    var total = 0.0;
    for (var i = 0; i < 4; i++) {
        let o = vec2i(i & 1, i >> 1);
        let c = clamp(corner + o, vec2i(0), size - 1);
        let theirs = away(textureLoad(depth_tex, vec2i(clamp((vec2f(c) + 0.5 + field.shift.xy) * scale, vec2f(0.0), frame.size - 1.0)), 0));
        let near = mix(1.0 - f.x, f.x, f32(o.x)) * mix(1.0 - f.y, f.y, f32(o.y));
        let alike = 1.0 / (1e-3 + abs(log(mine / theirs)) * 8.0);
        let share = (near + 1e-3) * alike;
        sum += share * textureLoad(clouds_tex, c, 0);
        total += share;
    }
    return mix(sum / total, layer, far);
}
