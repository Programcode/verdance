// Mist near the ground, lit by the sun through the shadow maps. This makes the
// sunbeams between leaves and the bright haze behind dark trunks.
// Prepend globals, atmosphere, shadow and lens.

@group(2) @binding(0) var<uniform> lens: Lens;
@group(2) @binding(1) var depth_map: texture_depth_2d;

fn hash3(p: vec3f) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn value_noise(p: vec3f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(hash3(i), hash3(i + vec3f(1.0, 0.0, 0.0)), u.x),
            mix(hash3(i + vec3f(0.0, 1.0, 0.0)), hash3(i + vec3f(1.0, 1.0, 0.0)), u.x), u.y),
        mix(mix(hash3(i + vec3f(0.0, 0.0, 1.0)), hash3(i + vec3f(1.0, 0.0, 1.0)), u.x),
            mix(hash3(i + vec3f(0.0, 1.0, 1.0)), hash3(i + vec3f(1.0, 1.0, 1.0)), u.x), u.y), u.z);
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

fn mist_density(p: vec3f) -> f32 {
    let above = height_of(p) - lens.mist.x - dot(p, lens.mist_slope.xyz);
    return lens.mist.z * exp(-max(above, 0.0) / lens.mist.y);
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
    let sunlight = frame.sun_illuminance * sun_transmittance(vec3f(0.0), sun) * glow;
    let skylight = sky_irradiance(vec3f(0.0), frame.eye_up) / 12.566371;

    // Clouds change slowly along a ray: look once, out where most of the mist is.
    let clouds = cloud_shadow(dir * min(end * 0.5, 600.0));

    // Steps grow with distance: fine between the nearest trunks, wide across the valley.
    let start = 0.4;
    let growth = log(max(end / start, 1.0001));
    var light = vec3f(0.0);
    var through = 1.0;
    var last = 0.0;
    for (var i = 0.0; i < steps; i += 1.0) {
        let far = start * exp(growth * (i + 1.0) / steps);
        let t = mix(last, far, noise);
        let p = dir * t;
        let density = mist_density(p);
        let pass_through = exp(-density * (far - last));
        if density > 1e-7 {
            let lit = sunlight * shadow_fast(p) * clouds + skylight;
            light += through * (1.0 - pass_through) * lit * lens.quality.z;
        }
        through *= pass_through;
        last = far;
    }
    return vec4f(light, through);
}
