// Mist near the ground, lit by the sun through the shadow maps. This makes the
// sunbeams between leaves and the bright haze behind dark trunks.
// Prepend globals, atmosphere, shadow and lens.

@group(2) @binding(0) var<uniform> lens: Lens;
@group(2) @binding(1) var depth_map: texture_depth_2d;

fn lattice(p: vec3f, period: f32) -> f32 {
    var q = fract((p - period * floor(p / period)) * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

// Smooth noise that repeats every `period` cells, so it survives the eye position wrapping.
fn value_noise(p: vec3f, period: f32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2f(0.0, 1.0);
    return mix(
        mix(mix(lattice(i, period), lattice(i + e.yxx, period), u.x),
            mix(lattice(i + e.xyx, period), lattice(i + e.yyx, period), u.x), u.y),
        mix(mix(lattice(i + e.xxy, period), lattice(i + e.yxy, period), u.x),
            mix(lattice(i + e.xyy, period), lattice(i + e.yyy, period), u.x), u.y), u.z);
}

fn phase(cosine: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (12.566371 * pow(1.0 + g2 - 2.0 * g * cosine, 1.5));
}

// Metres above sea level, without losing precision to the planet's radius.
fn height_of(p: vec3f) -> f32 {
    let along = dot(p, frame.eye_up);
    let across = max(dot(p, p) - along * along, 0.0);
    return frame.eye_height + along + across / (2.0 * frame.planet_radius);
}

// `open` is how much sky the spot sees.
fn mist_density(p: vec3f, dist: f32, open: f32) -> f32 {
    let above = height_of(p) - lens.mist.x - dot(p, lens.mist_slope.xyz);
    // Air under trees is damp to the top and its beams stand out. In the open the mist lies
    // low over water and grass, so the sky and far things keep their colour.
    var density = lens.mist.z * mix(1.0, 0.5, open) * exp(-max(above, 0.0) / mix(lens.mist.y, 7.0, open));
    // Slow drifting banks, close enough to see their shape.
    if dist < 900.0 && density > 1e-5 {
        let drift = vec3f(0.35, 0.05, 0.22) * frame.time;
        let q = p + frame.eye_wrapped + drift;
        let banks = value_noise(q / 32.0, 128.0) * 0.65 + value_noise(q / 8.0, 512.0) * 0.35;
        // Clear air between them lets one row of trees stand apart from the next.
        density *= mix(0.12 + 1.9 * smoothstep(0.35, 0.75, banks), 1.0, smoothstep(300.0, 900.0, dist));
    }
    // The haze in atmosphere.wgsl fills the far valley. This keeps only enough there for ridge shadows.
    return density * mix(0.05, 1.0, exp(-dist / 260.0));
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(depth_map));
    let depth = textureLoad(depth_map, vec2i(in.uv * size), 0);
    let ndc = in.uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let ray = lens.forward.xyz + ndc.x * lens.right.xyz + ndc.y * lens.up.xyz;
    let stretch = length(ray);
    let dir = ray / stretch;
    let reach = lens.mist.w;
    let end = min(lens.right.w / max(depth, 1e-9) * stretch, reach);

    let steps = lens.mist_slope.w;
    let noise = gradient_noise(floor(in.pos.xy));
    let sun = frame.sun_dir;
    let cosine = dot(dir, sun);
    let glow = 0.72 * phase(cosine, 0.72) + 0.28 * phase(cosine, 0.05);
    let sunlight = frame.sun_illuminance * sun_transmittance(vec3f(0.0)) * glow;
    let skylight = sky_irradiance(vec3f(0.0), frame.eye_up) / 12.566371;

    // Clouds change slowly along a ray: look once, out where most of the mist is.
    let clouds = cloud_shadow(dir * min(end * 0.5, 600.0));

    // Steps grow with distance: fine between the nearest trunks, wide across the valley.
    let start = 2.0;
    let growth = log(max(end / start, 1.0001));
    var bright = 0.0;
    var unshaded = 0.0;
    var cool = 0.0;
    var through = 1.0;
    var last = 0.0;
    for (var i = 0.0; i < steps; i += 1.0) {
        let far = start * exp(growth * (i + 1.0) / steps);
        let t = mix(last, far, noise);
        let p = dir * t;
        let open = sky_open_fast(p, fract(noise + i * 0.618));
        let density = mist_density(p, t, open);
        let pass_through = exp(-density * (far - last));
        if density > 1e-7 {
            let caught = through * (1.0 - pass_through);
            let direct = caught * mix(lens.quality.z, 1.0, open);
            unshaded += direct;
            bright += direct * shadow_fast(p);
            cool += caught * open;
        }
        through *= pass_through;
        last = far;
    }
    // A ray crosses many beams and shadows, which blur into one flat glow. Darkening the
    // mostly shaded rays brings the beams back apart.
    let share = bright / max(unshaded, 1e-6);
    let beams = bright * mix(0.3, 1.0, smoothstep(0.15, 0.75, share));
    var light = sunlight * clouds * beams + skylight * cool * 0.3;

    // Halos around luminous plants: light falling off with distance, summed along the ray.
    let air = max(mist_density(vec3f(0.0), 0.0, 0.0), 0.004);
    for (var i = 0u; i < u32(shadow.sun.w); i++) {
        let g = shadow.glows[i];
        let along = dot(g.pos.xyz, dir);
        let off = sqrt(max(dot(g.pos.xyz, g.pos.xyz) - along * along, 0.0) + 0.02);
        let swept = (atan((end - along) / off) + atan(along / off)) / off;
        light += g.color.rgb * swept * air * saturate(1.0 - off / g.pos.w) / 12.566371;
    }
    return vec4f(light, through);
}
