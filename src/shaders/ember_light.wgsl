// Light on the burning world's ground and what lies on it. The sun is mostly down, and the fire lights things from below.

fn body_up(p: vec3f) -> vec3f { return normalize(p - frame.ember.xyz); }

fn brightness(c: vec3f) -> f32 { return dot(c, vec3f(0.3, 0.6, 0.1)); }

// The colour of rock at a heat of 0 to 1, from the last dull red to almost white.
fn heat_color(heat: f32) -> vec3f {
    let h = saturate(heat);
    return vec3f(1.0, 0.055 + 0.42 * h * h, 0.004 + 0.16 * h * h * h * h) * 26.0 * h * h * h;
}

// The sun over the curve of this small world, which hides it from low ground before it leaves the peaks.
fn ember_sun(pos: vec3f, up: vec3f) -> f32 {
    let height = max(length(pos - frame.ember.xyz) - frame.ember.w, 0.0);
    return smoothstep(-0.035, 0.03, dot(up, frame.sun_dir) + sqrt(2.0 * height / frame.ember.w));
}

// `ground` is the way the surface faces and `n` that with its grain. `near_fire` is metres to the nearest crack, `gloss`
// how glassy the rock is, `given` what it gives off itself.
fn ember_light(pos: vec3f, v: vec3f, ground: vec3f, n: vec3f, albedo: vec3f, open: f32, sunny: f32, near_fire: f32, gloss: f32, given: vec3f) -> vec4f {
    let up = body_up(pos);
    let s = max(dot(n, frame.sun_dir), 0.0) * smoothstep(-0.05, 0.09, dot(ground, frame.sun_dir));
    var direct = vec3f(0.0);
    if s > 0.0 {
        // Reddened by the smoke when it is low.
        direct = mix(vec3f(2.3, 0.80, 0.27), vec3f(0.42, 0.39, 0.35), smoothstep(-0.02, 0.38, dot(up, frame.sun_dir))) * frame.sun_illuminance * s * sunny * ember_sun(pos, up) * shadow_at(pos, ground);
    }
    // Slopes lean towards the crack they lead down to.
    let crack = exp(-max(near_fire, 0.0) / 70.0) * (0.35 + 0.9 * min(length(ground - up * dot(ground, up)), 0.8));
    // From high up you also see it fill the country on both sides.
    let wide = 0.8 * exp(-max(near_fire, 0.0) / 480.0) * smoothstep(1500.0, 12000.0, length(pos)) * (0.5 + 0.5 * dot(n, up));
    let fire = ember_glow(pos, n) + ember_glow_color() * (crack + wide) * 2.2;
    // The planet's light is the only cool one. Really it is as faint as earthshine, here it draws the tops of things.
    let home = moon_shade(pos, n, up, 0.0) * frame.sun_illuminance * 5.0 * exp(-length(pos) / 60000.0);
    let around = (fire + home + glow_light(pos, n) + vec3f(0.012, 0.014, 0.022)) * open;
    // Black glass mirrors the lake along the ground.
    let mirror = reflect(-v, n);
    let fresnel = 0.04 + 0.22 * pow(1.0 - saturate(dot(n, v)), 4.0);
    let shine = gloss * fresnel * ember_glow(pos, mirror) * 0.45 * pow(saturate(1.0 - abs(dot(mirror, up)) * 2.0), 2.0);
    let total = albedo / 3.14159 * (direct + around) + shine + given;
    return vec4f(total, brightness(albedo / 3.14159 * around) / max(brightness(total), 1e-6));
}

// A boulder: `grain` is how high the stone's own surface stands here, `dusty` how much ash lies on it.
fn stone_light(pos: vec3f, v: vec3f, lie: vec3f, n: vec3f, grain: f32, dusty: f32, open: f32) -> vec4f {
    let albedo = mix(vec3f(0.105, 0.098, 0.10) * (0.35 + 1.1 * grain), vec3f(0.12, 0.112, 0.11), dusty * 0.7);
    return ember_light(pos, v, lie, n, albedo, open, 1.0, 1e5, 0.7 * (1.0 - dusty), vec3f(0.0));
}
