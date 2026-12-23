// Fills the tiling 3D noise that shapes clouds. Runs once at startup.

struct Fill {
    size: u32,
    // 0 big shapes, 1 fine edges
    kind: u32,
    pad: vec2u,
};
@group(0) @binding(0) var<uniform> fill: Fill;
@group(0) @binding(1) var noise_out: texture_storage_3d<rgba8unorm, write>;
@group(0) @binding(2) var noise_in: texture_3d<f32>;

fn scramble(v: vec3u) -> vec3u {
    var p = v * 1664525u + 1013904223u;
    p.x += p.y * p.z; p.y += p.z * p.x; p.z += p.x * p.y;
    p ^= p >> vec3u(16u);
    p.x += p.y * p.z; p.y += p.z * p.x; p.z += p.x * p.y;
    return p;
}

fn cell_random(cell: vec3i, period: i32, seed: u32) -> vec3f {
    let c = ((cell % period) + period) % period;
    return vec3f(scramble(vec3u(c) + vec3u(seed, seed * 7u, seed * 13u)) >> vec3u(8u)) / 16777216.0;
}

// 1 at a cell's centre, 0 far from any.
fn worley(p: vec3f, period: i32, seed: u32) -> f32 {
    let q = p * f32(period);
    let c = vec3i(floor(q));
    let f = fract(q);
    var best = 1.0;
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let o = vec3i(x, y, z);
                let d = vec3f(o) + cell_random(c + o, period, seed) - f;
                best = min(best, dot(d, d));
            }
        }
    }
    return 1.0 - sqrt(best);
}

fn gradient_dot(cell: vec3i, period: i32, seed: u32, d: vec3f) -> f32 {
    return dot(cell_random(cell, period, seed) * 2.0 - 1.0, d);
}

fn perlin(p: vec3f, period: i32, seed: u32) -> f32 {
    let q = p * f32(period);
    let c = vec3i(floor(q));
    let f = fract(q);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    var v: array<f32, 8>;
    for (var i = 0; i < 8; i++) {
        let o = vec3i(i & 1, (i >> 1) & 1, i >> 2);
        v[i] = gradient_dot(c + o, period, seed, f - vec3f(o));
    }
    let x0 = mix(vec4f(v[0], v[2], v[4], v[6]), vec4f(v[1], v[3], v[5], v[7]), u.x);
    let y0 = mix(x0.xz, x0.yw, u.y);
    return mix(y0.x, y0.y, u.z);
}

fn worley_fbm(p: vec3f, period: i32, seed: u32) -> f32 {
    return worley(p, period, seed) * 0.625 + worley(p, period * 2, seed + 1u) * 0.25
        + worley(p, period * 4, seed + 2u) * 0.125;
}

fn perlin_fbm(p: vec3f, period: i32, seed: u32) -> f32 {
    var sum = 0.0;
    var amp = 1.0;
    var f = period;
    for (var i = 0u; i < 5u; i++) {
        sum += perlin(p, f, seed + i) * amp;
        amp *= 0.55;
        f *= 2;
    }
    return sum;
}

fn stretch(v: f32, lo: f32, hi: f32) -> f32 {
    return clamp((v - lo) / (hi - lo), 0.0, 1.0);
}

@compute @workgroup_size(4, 4, 4)
fn fill_noise(@builtin(global_invocation_id) id: vec3u) {
    let p = (vec3f(id) + 0.5) / f32(fill.size);
    var c: vec4f;
    if fill.kind == 0u {
        let billow = worley_fbm(p, 4, 11u);
        let soft = perlin_fbm(p, 4, 31u) * 0.5 + 0.5;
        // Soft masses with cauliflower tops: rounded cells pushed up through smooth noise.
        let shape = stretch(soft, billow - 1.0, 1.0);
        let broad = worley_fbm(p, 6, 71u);
        c = vec4f(stretch(shape, 0.42, 0.88), stretch(billow, 0.25, 0.85), stretch(broad, 0.25, 0.85),
            stretch(perlin_fbm(p, 3, 91u) * 0.5 + 0.5, 0.2, 0.8));
    } else {
        let puffs = worley_fbm(p, 4, 131u);
        // Thin strands, for the undersides and the parts that are drying out.
        let ridge = 1.0 - abs(perlin_fbm(p, 4, 151u)) * 1.6;
        let fine = worley_fbm(p, 8, 171u);
        c = vec4f(stretch(puffs, 0.25, 0.85), clamp(ridge, 0.0, 1.0), stretch(fine, 0.25, 0.85),
            stretch(perlin_fbm(p, 5, 191u) * 0.5 + 0.5, 0.2, 0.8));
    }
    textureStore(noise_out, vec3i(id), c);
}

@compute @workgroup_size(4, 4, 4)
fn halve_noise(@builtin(global_invocation_id) id: vec3u) {
    var sum = vec4f(0.0);
    for (var i = 0u; i < 8u; i++) {
        sum += textureLoad(noise_in, vec3i(id * 2u + vec3u(i & 1u, (i >> 1u) & 1u, i >> 2u)), 0);
    }
    textureStore(noise_out, vec3i(id), sum / 8.0);
}
