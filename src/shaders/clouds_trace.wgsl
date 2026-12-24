// Marches the cloud layer at low resolution.

@group(2) @binding(0) var depth_tex: texture_depth_2d;
@group(2) @binding(1) var blue_noise: texture_2d<f32>;
// rgb: light added, a: background left
@group(2) @binding(2) var light_out: texture_storage_2d<rgba16float, write>;
// Metres to the middle of the cloud
@group(2) @binding(3) var distance_out: texture_storage_2d<r32float, write>;

const SHADED_SIDES: f32 = 1.2;

fn cloud_lobe(mu: f32, g: f32) -> f32 {
    let k = 1.0 + g * g - 2.0 * g * mu;
    return (1.0 - g * g) / (12.566 * k * sqrt(k));
}

// Sunlight scattered towards the eye after crossing `depth` of cloud. Each round
// stands for light bounced more often: dimmer, deeper-reaching, less directional.
fn scattered(depth: f32, mu: f32) -> f32 {
    var sum = 0.0;
    var gain = 1.0;
    var reach = 1.0;
    var g = 1.0;
    for (var i = 0; i < 4; i++) {
        let phase = mix(cloud_lobe(mu, -0.18 * g), cloud_lobe(mu, 0.8 * g), 0.62);
        sum += gain * phase * exp(-depth * reach);
        gain *= 0.8;
        reach *= 0.32;
        g *= 0.45;
    }
    return sum;
}

fn depth_to_sun(p: vec3f, h: f32, w: vec4f, d: f32, blur: f32, jitter: f32) -> f32 {
    var sum = 0.0;
    var start = 0.0;
    var width = 45.0 + blur * 0.3;
    var count = i32(field.steps.y);
    // Small steps can't be told apart from far away. Two wide ones reach further for less.
    if blur > 90.0 {
        width = 120.0 + blur * 0.5;
        count = min(count, 2);
    }
    for (var i = 0; i < count; i++) {
        let at = start + width * (0.3 + 0.4 * jitter);
        let q = p + frame.sun_dir * at;
        let hq = height_at(q);
        if hq > CLOUD_TOP { break; }
        var wq = w;
        if at > 400.0 { wq = weather_at(q); }
        let cover = envelope(wq, hq);
        if cover > 0.0 {
            let l = layer_of(wq);
            let close = i < 2 && blur < 60.0;
            let e = density(q, wq, cover, (hq - l.base) / (l.top - l.base), select(max(blur, width * 0.5), max(blur, 25.0), close), close);
            sum += e * width;
        }
        start += width;
        width *= 2.1;
    }
    // Shade from further off: other towers, whole banks when the sun is low.
    return sum * THICKNESS + cloud_depth_to_sun(p + frame.sun_dir * start);
}

// Ice cloud far above the rest: one thin sheet.
fn high_cloud(ray: vec3f, limit: f32) -> vec2f {
    let c = cross_height(ray, HIGH_CLOUD);
    if c.x > c.y { return vec2f(0.0); }
    let t = select(c.y, c.x, c.x > 0.0);
    if t <= 0.0 || t > limit { return vec2f(0.0); }
    let p = ray * t;
    let w = weather_at(p);
    if w.b < 0.03 { return vec2f(0.0); }
    // Squeezing the noise's coordinates along the wind draws it out into streaks.
    let along = field.wind.xyz;
    let lod = max(log2(t * field.pick.w * field.high.w * 128.0), 0.0);
    // Slow swirls bend the streaks and tear gaps in them.
    let swirl = textureSampleLevel(big_noise, tiled, field.broad.xyz + p.yzx * field.broad.w, max(lod - 1.5, 0.0));
    let q = (p - along * dot(p, along) * field.wind.w) * field.high.w + (swirl.arb - 0.5) * 0.7;
    let n = textureSampleLevel(big_noise, tiled, field.high.xyz + q, lod).a;
    let m = textureSampleLevel(fine_noise, tiled, field.high.xyz * 3.0 + q * 3.0, max(lod + 0.6, 0.0)).a;
    let gaps = smoothstep(0.35, 0.65, swirl.a);
    let fade = smoothstep(0.0, 900.0, abs(frame.eye_height - HIGH_CLOUD)) * smoothstep(0.0, 1500.0, t);
    let thin = clamp(w.b * 1.2 - 0.3 + (n - 0.5) * 0.8 + (m - 0.5) * 0.5, 0.0, 1.0) * gaps;
    let slant = 1.0 / max(abs(dot(ray, up_at(p))), 0.12);
    return vec2f(t, (1.0 - exp(-thin * thin * 0.7 * min(slant, 1.6))) * fade);
}

@compute @workgroup_size(8, 8, 1)
fn trace(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(light_out);
    if any(id.xy >= size) { return; }
    let scale = f32(field.steps.z);
    let pixel = (vec2f(id.xy * field.steps.w) + field.pick.xy + 0.5 + field.shift.xy) * scale;
    let uv = pixel / frame.size;
    let ray = view_ray(uv);
    let depth = textureLoad(depth_tex, vec2i(clamp(pixel, vec2f(0.0), frame.size - 1.0)), 0);
    var limit = 1e9;
    if depth > 0.0 { limit = length(position_at(uv, depth)); }
    let ground = cross_height(ray, 0.0);
    if ground.x < ground.y && ground.x > 0.0 { limit = min(limit, ground.x); }

    let tile = textureDimensions(blue_noise);
    let blue = textureLoad(blue_noise, vec2i((id.xy * field.steps.w + vec2u(field.pick.xy)) % tile), 0).r;
    let jitter = fract(blue + f32(frame.frame_index % 64u) * 0.61803399);

    var added = vec3f(0.0);
    var left = 1.0;
    var seen = 0.0;
    var seen_at = 0.0;
    let mu = dot(ray, frame.sun_dir);

    // The part of the ray inside the cloud shell.
    let top = cross_height(ray, CLOUD_TOP);
    let base = cross_height(ray, CLOUD_BASE);
    var start = max(top.x, 0.0);
    var to = min(top.y, limit);
    if top.x > top.y { to = -1.0; }
    let under = base.x < base.y;
    if under && base.x <= 0.0 && base.y > 0.0 { start = base.y; }
    if under && base.x > 0.0 && ground.x < ground.y { to = min(to, base.x); }

    var sunlit = 0.0;
    var above = 0.0;
    var below = 0.0;
    if start < to {
        let count = f32(field.steps.x);
        var t = max(start, 4.0);
        var i = 0.0;
        var skipping = false;
        // Clear air before this distance has been skipped once already.
        var hit = 0.0;
        var deep = 0.0;
        var fresh = true;
        t += jitter * min(max(t * (pow(max(to / t, 1.0), 1.0 / count) - 1.0), 14.0), (to - t) / count);
        loop {
            if i >= count || t >= to || left < 0.03 { break; }
            // Even steps from far away, growing steps when the eye is near or inside.
            // The random start counts as part of a step, or all pixels would close in on the same distances.
            let remaining = max(count - i - jitter, 0.05);
            let even = (to - t) / remaining;
            let growing = max(t * (pow(max(to / t, 1.0), 1.0 / remaining) - 1.0), 14.0);
            let dt = min(even, growing);
            if under && t > base.x && t < base.y { t = base.y + dt * jitter; i += 1.0; continue; }
            i += 1.0;
            let p = ray * t;
            let h = height_at(p);
            let w = weather_at(p);
            let cover = envelope(w, h);
            if cover <= 0.0 {
                skipping = t >= hit;
                t += dt * select(1.0, 1.6, skipping);
                continue;
            }
            if skipping {
                // Go back to the last clear place and on in whole steps from a random part of one. Then the
                // cloud's edge is met evenly. Anything less even shows as level lines on it.
                skipping = false;
                fresh = true;
                hit = t;
                t -= dt * (1.6 - jitter);
                continue;
            }
            let blur = max(t * field.pick.w, 0.2);
            steepness = clamp(abs(dot(ray, up_at(p))), 0.1, 1.0);
            let l = layer_of(w);
            let y = (h - l.base) / (l.top - l.base);
            let d = density(p, w, cover, y, blur, true);
            let blurred = merged;
            if d > 0.0 {
                let extinction = d * THICKNESS;
                let through = exp(-extinction * dt);
                let share = left * (1.0 - through);
                // An even layer has lost the shaded sides its clouds had: put their average back.
                // Light changes slowly inside a cloud, so work it out for every other sample.
                if fresh { deep = depth_to_sun(p, h, w, d, blur, jitter) + blurred * SHADED_SIDES; }
                fresh = !fresh;
                // Freshly lit edges look dark from the sun's side.
                let powder = mix(1.0, 1.0 - exp(-(deep * 1.4 + d * 1.6)), 0.55 * clamp(0.6 - mu * 0.6, 0.0, 1.0));
                sunlit += share * scattered(deep, mu) * powder;
                let open = 1.0 - 0.55 * d;
                above += share * mix(0.2, 0.9, y) * open;
                below += share * mix(0.8, 0.1, y) * open;
                seen += share;
                seen_at += share * t;
                left *= through;
            }
            t += dt;
        }
    }

    var middle = 0.0;
    if seen > 0.0 {
        middle = seen_at / seen;
        let p = ray * middle;
        let up = up_at(p);
        let sun = frame.sun_illuminance * sun_transmittance(p);
        var sky = sky_irradiance(p, up) / 3.14159;
        // Bouncing around inside greys the sky's blue.
        sky = mix(sky, vec3f(dot(sky, vec3f(0.25, 0.6, 0.15))), 0.15);
        let bounce = (sun * max(dot(up, frame.sun_dir), 0.0) * 0.1 + sky_irradiance(p, up) * 0.1) / 3.14159;
        let color = (sun * sunlit + sky * above + bounce * below) / seen;
        added = apply_haze(color, p) * seen;
    }

    let high = high_cloud(ray, limit);
    if high.y > 0.0 {
        let p = ray * high.x;
        let phase = cloud_lobe(mu, 0.75) * 0.45 + 0.105;
        let color = frame.sun_illuminance * sun_transmittance(p) * phase + sky_irradiance(p, up_at(p)) * 0.3;
        let lit = apply_haze(color, p) * high.y;
        if high.x < middle || seen <= 0.0 {
            added = lit + added * (1.0 - high.y);
        } else {
            added += lit * left;
        }
        left *= 1.0 - high.y;
        if seen < 0.05 { middle = high.x; }
    }
    // What little the march left behind it is cloud too.
    if left < 0.03 { added /= 1.0 - left; left = 0.0; }
    textureStore(light_out, vec2i(id.xy), vec4f(added, left));
    textureStore(distance_out, vec2i(id.xy), vec4f(select(middle, 1e6, middle <= 0.0), 0.0, 0.0, 0.0));
}
