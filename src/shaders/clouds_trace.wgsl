// Marches the cloud layer at low resolution.

@group(2) @binding(0) var depth_tex: texture_depth_2d;
@group(2) @binding(1) var blue_noise: texture_2d<f32>;
// rgb: light added, a: background left
@group(2) @binding(2) var light_out: texture_storage_2d<rgba16float, write>;
// Metres to the middle of the cloud
@group(2) @binding(3) var distance_out: texture_storage_2d<r32float, write>;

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
        if at > 400.0 { wq = weather_at(q, blur); }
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
    let w = weather_at(p, t * field.pick.w);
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

// The weather a tower's length towards the sun.
fn toward_sun(p: vec3f, blur: f32) -> vec4f {
    let up = up_at(p);
    return weather_at(p + normalize(frame.sun_dir - up * dot(up, frame.sun_dir) + up * 1e-4) * max(12000.0, blur * 1.5), blur);
}

// Curtains of rain under the great storm: light they add, and what they leave of the background.
fn rain_shafts(ray: vec3f, limit: f32, jitter: f32) -> vec4f {
    // From outside it is seen up into the rags the clouds end in.
    let outside = 1.0 - frame.storm_here.x;
    let top = CLOUD_BASE + 900.0 * outside;
    let base = cross_height(ray, top);
    var start = 0.0;
    var to = min(limit, 90000.0);
    if frame.eye_height > top {
        if base.x > base.y || base.x <= 0.0 { return vec4f(0.0, 0.0, 0.0, 1.0); }
        start = base.x;
        to = min(limit, base.y);
    } else if base.y > 0.0 {
        to = min(to, base.y);
    }
    // Only as far as the ray runs through the circle where it rains.
    let level = ray - frame.eye_up * dot(ray, frame.eye_up);
    let across = max(dot(level, level), 1e-4);
    let nearest = dot(frame.storm.xyz, level) / across;
    let aside = frame.storm.xyz - frame.eye_up * dot(frame.storm.xyz, frame.eye_up) - level * nearest;
    let chord = 1.35e5 * 1.35e5 - dot(aside, aside);
    if chord <= 0.0 { return vec4f(0.0, 0.0, 0.0, 1.0); }
    start = max(start, nearest - sqrt(chord / across));
    to = min(min(to, nearest + sqrt(chord / across)), start + 90000.0);
    if start >= to { return vec4f(0.0, 0.0, 0.0, 1.0); }
    var light = vec3f(0.0);
    var left = 1.0;
    var reached = 0.0;
    let count = 9.0;
    let first = mix(250.0, 2500.0, outside);
    let grow = pow(max((to - start) / first, 1.01), 1.0 / count);
    var near = 0.0;
    for (var i = 0.0; i < count; i += 1.0) {
        let far = min(first * pow(grow, i + 1.0), to - start);
        let p = ray * (start + mix(near, far, jitter));
        let dt = far - near;
        near = far;
        let fall = storm_rain(p);
        if fall <= 0.01 { continue; }
        let up = up_at(p);
        // The same all the way down, leaning a little: curtains.
        let foot = p - up * height_at(p) * 0.93;
        let w = weather_at(foot, 2500.0);
        let veil = textureSampleLevel(big_noise, tiled, field.broad.xyz + foot.zxy * field.broad.w * 2.0, 1.0);
        let hard = fall * smoothstep(0.46, 0.66, veil.r + (w.g - 0.5) * 0.25) * smoothstep(0.3, 0.7, w.r);
        // Its upper end is torn.
        let ragged = mix(1.0, falling(top - 900.0, top - 100.0, height_at(p) + (veil.r - 0.5) * 1800.0), outside);
        let through = exp(-dt * ragged * (mix(0.000016, 0.00011, outside) + 0.00034 * hard) * fall);
        light += left * (1.0 - through) * steady_irradiance(p, up) * mix(0.32, 0.26 - 0.20 * hard, outside);
        reached += left * (1.0 - through) * (start + near);
        left *= through;
    }
    // The air before it, as for the clouds.
    if outside > 0.0 && left < 0.999 {
        let share = 1.0 - left;
        light = mix(light, apply_haze(light / share, ray * (reached / share)) * share, outside * 0.4);
    }
    return vec4f(light, left);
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
            let blur = max(t * field.pick.w, 0.2);
            let w = weather_at(p, blur);
            let stormy_here = stormy;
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
                // The great storm is dark and heavy below, white only high up. Its arms are lighter.
                var dark = 0.0;
                if stormy_here > 0.0 { dark = falling(125.0, 170.0, storm_away(p)); }
                let heavy = mix(1.0, mix(max(mix(0.16, 0.8, frame.storm_here.x), 0.5 * smoothstep(1.0e4, 1.2e5, frame.eye_height)), 1.0, smoothstep(1800.0, 8500.0, h + (w.a - 0.4) * 4500.0)), stormy_here * dark);
                sunlit += share * scattered(deep, mu) * powder * heavy;
                let open = (1.0 - 0.55 * d) * heavy;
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
        var sun = frame.sun_illuminance * sun_transmittance(p);
        if frame.storm.w > 0.0 && frame.eye_height > 6.0e4 {
            // Banks between here and the sun give the storm relief from orbit.
            let blur = middle * field.pick.w;
            let here = weather_at(p, blur);
            let there = toward_sun(p, blur);
            let rise = (there.g + there.r * 0.5) - (here.g + here.r * 0.5);
            sun *= mix(1.0, clamp(0.92 - rise * 1.5, 0.35, 1.15), smoothstep(6.0e4, 2.0e5, frame.eye_height) * stormy);
        }
        var sky = steady_irradiance(p, up) / 3.14159;
        if frame.storm.w > 0.0 && frame.eye_height > 1.5e5 && dot(up, frame.sun_dir) < 0.1 {
            // The moon on the storm from orbit: brighter where its banks rise towards it.
            let to_moon = normalize(frame.moon.xyz);
            let blur = middle * field.pick.w;
            let beyond = weather_at(p + normalize(to_moon - up * dot(to_moon, up)) * max(blur * 2.0, 9000.0), blur);
            let here = weather_at(p, blur);
            let rise = (here.g + here.r) - (beyond.g + beyond.r);
            sky += night_from_afar(up, to_moon) * (clamp(1.0 + rise * 1.2, 0.5, 1.8) * 0.16 + 0.5 * smoothstep(0.1, 0.5, rise));
        }
        // Bouncing around inside greys the sky's blue.
        sky = mix(sky, vec3f(dot(sky, vec3f(0.25, 0.6, 0.15))), 0.15);
        let bounce = (sun * max(dot(up, frame.sun_dir), 0.0) * 0.1 + steady_irradiance(p, up) * 0.1) / 3.14159;
        let color = (sun * sunlit + sky * above + bounce * below) / seen;
        added = apply_haze(color, p) * seen;
    }

    let high = high_cloud(ray, limit);
    if high.y > 0.0 {
        let p = ray * high.x;
        let phase = cloud_lobe(mu, 0.75) * 0.45 + 0.105;
        let color = frame.sun_illuminance * sun_transmittance(p) * phase + steady_irradiance(p, up_at(p)) * 0.3;
        let lit = apply_haze(color, p) * high.y;
        if high.x < middle || seen <= 0.0 {
            added = lit + added * (1.0 - high.y);
        } else {
            added += lit * left;
        }
        left *= 1.0 - high.y;
        if seen < 0.05 { middle = high.x; }
    }
    if frame.storm.w > 0.0 {
        // From orbit its shadow on the sea is thinner than the shadow map can show.
        let orbit = smoothstep(6.0e4, 2.0e5, frame.eye_height);
        if orbit > 0.0 && left > 0.05 && ground.x < ground.y && ground.x > 0.0 {
            let p = ray * ground.x;
            left *= 1.0 - 0.5 * orbit * smoothstep(0.25, 0.8, toward_sun(p, ground.x * field.pick.w).r) * smoothstep(0.0, 0.2, dot(up_at(p), frame.sun_dir));
        }
        // Rain hangs in front of whatever cloud is seen through it.
        let shafts = rain_shafts(ray, mix(middle, min(limit, 1.0e5), select(left * left, 1.0, middle <= 0.0)), jitter);
        added = shafts.rgb + added * shafts.a;
        left *= shafts.a;
    }
    // What little the march left behind it is cloud too.
    if left < 0.03 { added /= 1.0 - left; left = 0.0; }
    textureStore(light_out, vec2i(id.xy), vec4f(added, left));
    textureStore(distance_out, vec2i(id.xy), vec4f(select(middle, 1e6, middle <= 0.0), 0.0, 0.0, 0.0));
}
