// Winged animals, and motes, leaves and fireflies in the air near the eye.

struct Drift {
    // Share of motes, leaves and fireflies present, then the ground's height relative to the eye.
    amount: vec4f,
    wind: vec4f,
};
@group(2) @binding(0) var<uniform> drift: Drift;

struct BirdOut {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) thin: f32,
};

@vertex
fn bird_vs(
    @location(0) at: vec4f,
    @location(1) normal: vec4f,
    @location(2) color: vec4f,
    @location(3) place: vec4f,
    @location(4) ahead: vec4f,
    @location(5) over: vec4f,
) -> BirdOut {
    let beat = ahead.w;
    let effort = over.w;
    var p = at.xyz;
    var n = normal.xyz;
    let side = sign(p.x);
    if at.w == 1.0 || at.w == 2.0 {
        let s = abs(p.x);
        // The arm leads and the tip follows, so the wing bends like something soft.
        let hind = at.w == 2.0;
        let phase = select(beat - 1.5 * s, beat + 2.6, hind);
        let swing = mix(0.05, select(0.62, 0.45, hind), effort);
        let rest = mix(0.16, 0.05, effort) - 0.12 * s;
        let angle = swing * (sin(phase) + 0.12 * sin(2.0 * phase)) * (0.65 + 0.5 * s) + rest;
        // Wings fold a little on the way up.
        let fold = 1.0 - 0.16 * effort * s * max(cos(phase), 0.0);
        p = vec3f(side * s * cos(angle) * fold, p.y + s * sin(angle), p.z + 0.10 * effort * s * cos(phase));
        n = vec3f(-side * sin(angle), cos(angle), n.z + 0.5 * effort * cos(phase) * s);
    } else {
        // The body rises as the wings go down.
        p.y -= 0.035 * effort * sin(beat);
        if at.w == 3.0 {
            let t = p.z - 0.5;
            p.y += t * 0.16 * sin(beat - t * 5.0) - 0.05 * t;
            p.x += t * 0.10 * sin(beat - t * 4.0 + side);
        }
    }
    let right = cross(ahead.xyz, over.xyz);
    let turn = mat3x3f(right, over.xyz, -ahead.xyz);
    var out: BirdOut;
    out.pos = place.xyz + turn * p * place.w;
    out.normal = turn * n;
    // The great ones are nearly black, so they stand out against sunlit rock.
    out.color = color.rgb * mix(1.0, 0.22, smoothstep(5.0, 8.0, place.w));
    out.thin = normal.w * mix(1.0, 0.35, smoothstep(5.0, 9.0, place.w));
    out.clip = frame.view_proj * vec4f(out.pos, 1.0);
    return out;
}

@fragment
fn bird_fs(in: BirdOut) -> @location(0) vec4f {
    let to_eye = normalize(-in.pos);
    var n = normalize(in.normal);
    // Wings are thin: light the side we see.
    n = select(n, -n, dot(n, to_eye) < 0.0);
    let facing = dot(n, frame.sun_dir);
    let sun = frame.sun_illuminance * sun_transmittance(in.pos) * shadow_fast(in.pos) * cloud_shadow(in.pos);
    let glow = pow(in.color, vec3f(0.75)) * vec3f(1.3, 0.95, 0.6) * in.thin * max(-facing, 0.0);
    let direct = (in.color * max(facing, 0.0) + glow) * sun;
    let sky = in.color * sky_irradiance(in.pos, n);
    return vec4f((direct + sky) / 3.14159, luminance(sky) / max(luminance(direct + sky), 1e-6));
}

struct DriftOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    // Centre of the thing, for one light lookup per piece.
    @location(1) @interpolate(flat) center: vec3f,
    @location(2) @interpolate(flat) normal: vec3f,
    // x: kind, y: opacity, z: random, w: brightness.
    @location(3) @interpolate(flat) info: vec4f,
};

fn hash3(i: u32, k: f32) -> vec3f {
    let p = vec2f(f32(i % 128u) + 0.5 + k * 211.0, f32((i % 100000u) / 128u) + 0.5 + f32(i / 100000u) * 131.0);
    return vec3f(hash12(p), hash12(p + 31.7), hash12(p + 71.3));
}

@vertex
fn drift_vs(@builtin(vertex_index) v: u32, @builtin(instance_index) instance: u32) -> DriftOut {
    // Matches the counts in life.rs: 170 fireflies, 45 leaves, then motes.
    var kind = 0u;
    var i = instance - 215u;
    if instance < 170u {
        kind = 2u;
        i = 200000u + instance;
    } else if instance < 215u {
        kind = 1u;
        i = 100000u + instance - 170u;
    }
    let a = hash3(i, 1.0);
    let b = hash3(i, 2.0);
    let t = frame.time;
    let up = frame.eye_up;
    // Wide enough to reach the next sunbeam.
    let box = 32.0;
    // Slow eddies on top of the breeze.
    let eddy = sin(t * (0.13 + 0.25 * b) + a * 40.0) * (0.35 + 0.5 * b.x);
    var fall = up * (0.04 * (b.y - 0.35)) * t;
    if kind == 1u {
        fall = -up * (0.55 + 0.35 * b.y) * t;
    }
    // Pieces belong to the world: the box wraps around the eye as it moves.
    var p = (fract(a + (drift.wind.xyz * t * (0.6 + b.z) + fall - frame.eye_wrapped) / box) - 0.5) * box + eddy;
    if kind == 2u {
        // Fireflies keep low over ground and water.
        let h = drift.amount.w + 0.25 + 2.2 * b.x * b.x + 0.2 * eddy.y;
        p += up * (h - dot(p, up));
    }
    let far = length(p);
    let edge = (1.0 - smoothstep(box * 0.32, box * 0.5, far)) * smoothstep(0.35, 0.9, far);

    // Metres to pixels at this distance.
    let clip = frame.view_proj * vec4f(p, 1.0);
    let q = frame.view_proj * vec4f(p + cross(up, normalize(p)), 1.0);
    let scale = length((q.xy / max(q.w, 0.01) - clip.xy / max(clip.w, 0.01)) * frame.size * 0.5);

    let corner = array(vec2f(-1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0))[v];
    var out: DriftOut;
    var x = normalize(cross(up, p));
    var y = normalize(cross(p, x));
    var size: f32;
    var alpha = edge;
    if kind == 1u {
        // Rock and spin on the way down.
        let s = sin(t * (1.6 + b.x) + a.x * 40.0);
        let w = t * (0.7 + b.z) + a.y * 40.0;
        let e = normalize(cross(up, vec3f(0.31, 0.77, 0.55)));
        let f = cross(e, up);
        let flat_way = e * cos(w) + f * sin(w);
        x = normalize(cross(flat_way, up) + up * s * 0.8);
        y = normalize(flat_way - up * 0.45 * cos(t * 2.1 + a.z * 9.0));
        y = normalize(y - x * dot(x, y));
        size = 0.028 + 0.030 * b.y;
        p += x * s * 0.25;
    } else {
        // Mostly dust, now and then a downy seed.
        size = select(0.0030 + 0.0035 * b.y, 0.0110, kind == 0u && b.z > 0.95);
        size = select(size, 0.007, kind == 2u);
        // Never thinner than a pixel; fade instead.
        let wide = max(size, 0.9 / max(scale, 1e-3));
        alpha *= select(size / wide, (size * size) / (wide * wide), kind == 2u);
        size = wide;
    }
    out.normal = cross(x, y);
    out.center = p;
    out.uv = corner;
    let blink = pow(max(sin(t * (0.9 + b.y) + a.x * 60.0), 0.0), 5.0);
    out.info = vec4f(f32(kind), alpha, b.x, select(1.0, blink, kind == 2u));
    out.clip = frame.view_proj * vec4f(p + (x * corner.x + y * corner.y) * size, 1.0);
    let out_there = ceil(drift.amount.zy * vec2f(170.0, 45.0));
    let hidden = (kind == 2u && f32(instance) >= out_there.x) || (kind == 1u && f32(instance - 170u) >= out_there.y);
    if hidden || alpha <= 0.002 || clip.w < 0.1 {
        out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    }
    return out;
}

@fragment
fn drift_fs(in: DriftOut) -> @location(0) vec4f {
    let kind = in.info.x;
    if kind > 1.5 {
        let r = length(in.uv);
        let glow = exp(-r * r * 5.0) * (1.0 - smoothstep(0.7, 1.0, r));
        return vec4f(vec3f(0.75, 1.0, 0.22) * glow * in.info.w * in.info.y * 6.0, 0.0);
    }
    let sun = frame.sun_illuminance * sun_transmittance(in.center) * shadow_fast(in.center) * cloud_shadow(in.center);
    let mu = dot(normalize(in.center), frame.sun_dir);
    if kind > 0.5 {
        // Pointed leaf with a fold along the middle.
        let along = in.uv.y * 0.5 + 0.5;
        let half = 0.52 * pow(sin(3.14159 * pow(along, 0.8)), 0.8);
        if abs(in.uv.x) > half {
            discard;
        }
        let rib = 1.0 - smoothstep(0.0, 0.05, abs(in.uv.x));
        let color = mix(vec3f(0.16, 0.17, 0.03), vec3f(0.32, 0.10, 0.02), in.info.z) * (1.0 + 0.4 * rib);
        let n = select(in.normal, -in.normal, dot(in.normal, in.center) > 0.0);
        let facing = dot(n, frame.sun_dir);
        let light = color * sun * (max(facing, 0.0) + 0.7 * max(-facing, 0.0)) + color * sky_irradiance(in.center, n) * 0.6;
        return vec4f(light / 3.14159, 1.0) * in.info.y;
    }
    // Dust and down scatter light forward, so they show against the sun and vanish in shade.
    let r = dot(in.uv, in.uv);
    let shape = saturate(1.0 - r);
    let ahead = 0.22 + 3.2 * pow(saturate(mu * 0.5 + 0.5), 7.0);
    let light = sun * vec3f(0.9, 0.84, 0.72) * ahead * 0.7 + sky_irradiance(in.center, frame.eye_up) * 0.02;
    return vec4f(light / 3.14159, 0.6) * shape * in.info.y;
}
