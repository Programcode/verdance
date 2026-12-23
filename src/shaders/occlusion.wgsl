// Ambient occlusion at half resolution (ground truth AO).
// Writes the open share of the sky in x and distance in y.

@group(1) @binding(0) var<uniform> lens: Lens;
@group(1) @binding(1) var depth_map: texture_depth_2d;

const PI: f32 = 3.14159265;

fn depth_at(uv: vec2f) -> f32 {
    let size = vec2f(textureDimensions(depth_map));
    return textureLoad(depth_map, vec2i(clamp(uv * size, vec2f(0.0), size - 1.0)), 0);
}

// Position in view axes: x right, y up, z forward, in metres.
fn local(uv: vec2f, depth: f32) -> vec3f {
    let ndc = uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let z = lens.right.w / max(depth, 1e-12);
    return vec3f(ndc.x * length(lens.right.xyz), ndc.y * length(lens.up.xyz), 1.0) * z;
}

fn position(uv: vec2f) -> vec3f {
    return local(uv, depth_at(uv));
}

fn nearer(a: vec3f, b: vec3f) -> vec3f {
    return select(b, a, abs(a.z) < abs(b.z));
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let depth = depth_at(in.uv);
    if depth <= 0.0 {
        return vec4f(1.0, 1e9, 0.0, 0.0);
    }
    let p = local(in.uv, depth);
    let px = 1.0 / vec2f(textureDimensions(depth_map));
    let dx = nearer(position(in.uv + vec2f(px.x, 0.0)) - p, p - position(in.uv - vec2f(px.x, 0.0)));
    let dy = nearer(position(in.uv - vec2f(0.0, px.y)) - p, p - position(in.uv + vec2f(0.0, px.y)));
    var n = normalize(cross(dy, dx));
    let v = normalize(-p);
    if dot(n, v) < 0.0 {
        n = -n;
    }

    // The reach grows with distance, so roots and whole valleys both get shaded.
    let radius = 0.35 + 0.07 * p.z;
    let reach = clamp(radius / (p.z * length(lens.up.xyz)) * 0.5, 4.0 * px.y, 0.18);
    let aspect = vec2f(px.x / px.y, 1.0);
    let noise = gradient_noise(floor(in.pos.xy));
    let noise2 = fract(noise * 7.13 + 0.37 * f32(frame.frame_index % 64u));
    let slices = lens.quality.x;
    let steps = lens.quality.y;

    var open = 0.0;
    for (var s = 0.0; s < slices; s += 1.0) {
        let phi = (s + noise) * PI / slices;
        let dir = vec2f(cos(phi), sin(phi));
        let flat_dir = vec3f(dir, 0.0);
        let ortho = flat_dir - dot(flat_dir, v) * v;
        let axis = normalize(cross(ortho, v));
        let pn = n - axis * dot(n, axis);
        let len = max(length(pn), 1e-4);
        let gamma = sign(dot(ortho, pn)) * acos(clamp(dot(pn, v) / len, -1.0, 1.0));
        var horizon = vec2f(cos(gamma + PI * 0.5), cos(gamma - PI * 0.5));
        let low = horizon;
        for (var i = 0.0; i < steps; i += 1.0) {
            let t = (i + noise2) / steps;
            let offset = dir * vec2f(1.0, -1.0) * aspect * max(t * t * reach, (i + 1.0) * px.y * 1.3);
            let a = position(in.uv + offset) - p;
            let b = position(in.uv - offset) - p;
            let la = length(a);
            let lb = length(b);
            let wa = saturate(1.0 - pow(la / radius, 2.0) * 0.8);
            let wb = saturate(1.0 - pow(lb / radius, 2.0) * 0.8);
            horizon.x = max(horizon.x, mix(low.x, dot(a, v) / max(la, 1e-4), wa));
            horizon.y = max(horizon.y, mix(low.y, dot(b, v) / max(lb, 1e-4), wb));
        }
        let h = vec2f(
            gamma + clamp(acos(clamp(horizon.x, -1.0, 1.0)) - gamma, -PI * 0.5, PI * 0.5),
            gamma + clamp(-acos(clamp(horizon.y, -1.0, 1.0)) - gamma, -PI * 0.5, PI * 0.5),
        );
        let arc = 0.25 * (2.0 * cos(gamma) + 2.0 * (h.x + h.y) * sin(gamma)
            - cos(2.0 * h.x - gamma) - cos(2.0 * h.y - gamma));
        open += len * arc;
    }
    return vec4f(saturate(open / slices), p.z, 0.0, 0.0);
}

