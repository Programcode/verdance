// Light on the moon's ground and what lies on it, from the shared moon functions in atmosphere.wgsl.

fn body_up(p: vec3f) -> vec3f { return normalize(p - frame.moon.xyz); }

fn brightness(c: vec3f) -> f32 { return dot(c, vec3f(0.3, 0.6, 0.1)); }

// `ground` is the way the surface faces and `n` that with its grain. `far` is 0 close by and 1 from space.
fn moon_light(pos: vec3f, v: vec3f, ground: vec3f, n: vec3f, albedo: vec3f, open: f32, sunny: f32, far: f32) -> vec4f {
    let up = body_up(pos);
    // Dust is rough at every size, so on its small shapes light fades out and doesn't stop at an edge.
    let s = dot(n, frame.sun_dir);
    let soft = n + frame.sun_dir * (0.5 * (s + sqrt(s * s + 0.012 * (1.0 - far))) - s);
    // Close by the ground itself decides where the sun reaches, from space the round of the moon.
    let broad = normalize(mix(ground, up, far));
    let direct = moon_sunlight(soft, broad, v) * shadow_at(pos, ground) * mix(sunny, 1.0, far);
    // No sky to light the shade. Only the planet's day side, what sunlit ground around throws back, and lamps.
    var around = (moon_shade(pos, n, up, brightness(albedo)) + glow_light(pos, n) / frame.sun_illuminance) * mix(open, 1.0, far);
    // On foot, light from the ground around fills the shade. From the air shadows are nearly black.
    around *= mix(1.0, 0.27, smoothstep(2500.0, 14000.0, length(frame.moon.xyz) - frame.moon.w) * (1.0 - far));

    let total = albedo * frame.sun_illuminance / 3.14159 * (direct + around);
    return vec4f(total, brightness(around) / max(brightness(direct + around), 1e-6));
}

// A boulder: `grain` is how high the stone's own surface stands here, `dusty` how much dust lies on it.
fn stone_light(pos: vec3f, v: vec3f, lie: vec3f, n: vec3f, grain: f32, dusty: f32, open: f32) -> vec4f {
    let albedo = mix(moon_albedo(0.45, 0.0, 0.35) * (0.60 + 0.80 * grain), moon_albedo(0.65, 0.0, 0.0), dusty);
    return moon_light(pos, v, lie, n, albedo, open, 1.0, 0.0);
}
