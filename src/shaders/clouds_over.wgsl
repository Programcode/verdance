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
    let sky = (steady_irradiance(p, up) + night_from_afar(up, up)) / 3.14159;
    // Sheets are greyer than heaps, and low sun spreads over more cloud.
    let bright = mix(0.8, 1.12, smoothstep(0.1, 0.6, w.g)) * pow(max(sun_up, 0.02), 0.35);
    let thick = sun * scattered(deep, mu) * bright + sky * 0.62;
    let thin = sun * (cloud_lobe(mu, 0.75) * 0.45 + 0.105) + sky * 0.9;
    let color = mix(thick, thin, veil * (1.0 - hidden) * rim / covered);
    return vec4f(apply_haze(color, p) * covered, 1.0 - covered);
}

// Lightning inside the clouds. Laid over the finished picture, because it is gone before the next few frames.
fn lit_within(cloud: vec4f, uv: vec2f) -> vec4f {
    if frame.storm_here.z <= 0.0 || cloud.a > 0.98 { return cloud; }
    let ray = view_ray(uv);
    let level = select(CLOUD_BASE, 7000.0, frame.eye_height > 7000.0);
    let shell = cross_height(ray, level);
    var t = 5000.0;
    if abs(frame.eye_height - 4200.0) > 2900.0 && shell.x <= shell.y { t = select(shell.y, shell.x, shell.x > 0.0); }
    if t <= 0.0 { return cloud; }
    let p = ray * t;
    // From very far away a flash fills at least a pixel or two.
    // At night from orbit the whole tower around it glows.
    let night = 1.0 - smoothstep(-0.12, 0.05, dot(up_at(p), frame.sun_dir));
    let high = smoothstep(4.0e4, 3.0e5, frame.eye_height);
    let wide = max(11000.0 * (1.0 + 1.4 * high * night), t * field.pick.w * 0.6);
    var sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let bolt = frame.bolts[i];
        if bolt.w <= 0.0 { continue; }
        var off = p - bolt.xyz;
        if frame.storm.w > 0.0 && high * night > 0.0 {
            // From orbit it runs along the arm it struck, and leaves the others dark.
            let up = up_at(bolt.xyz);
            let out = bolt.xyz - frame.storm.xyz;
            let level = normalize(out - up * dot(out, up));
            let arm = normalize(level + 2.5 * cross(up, level));
            off -= arm * dot(off, arm) * 0.62 * high * night;
        }
        let d = length(off) / wide;
        sum += bolt.w * (exp(-d * d) + 0.10 * (1.0 - 0.8 * high * night) / (1.0 + d * d * 0.5));
    }
    // Under a dark sky it blinds, against sunlit cloud or the lit half of the globe it has to compete.
    let bright = mix(0.36, 0.11, frame.storm_here.x) * mix(1.0, 0.25 + 1.0 * night, high);
    // Brighter where the cloud is tall, so its shape shows.
    let w = weather_at(p, max(t * field.pick.w, 800.0));
    let shape = 0.15 + 0.85 * w.g * smoothstep(0.35, 0.8, w.r);
    return vec4f(cloud.rgb + BOLT_COLOR * frame.sun_illuminance * sum * bright * shape * (1.0 - cloud.a), cloud.a);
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
        if far >= 1.0 { return lit_within(layer, in.uv); }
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
    return lit_within(mix(sum / total, layer, far), in.uv);
}
