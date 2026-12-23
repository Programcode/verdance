// The first thing on screen, drawn from nothing while the planet loads. The
// horizon sits exactly where the first orbit view puts it, so one fades into the other.
struct Opening {
    size: vec2f,
    // Seconds on screen.
    time: f32,
    // 1 while loading, falling to 0 as the real view takes over.
    alpha: f32,
};
@group(0) @binding(0) var<uniform> opening: Opening;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

fn hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn stars(dir: vec3f) -> vec3f {
    let sky = vec2f(atan2(dir.x, -dir.z), asin(dir.y)) * 90.0;
    let cell = floor(sky);
    let own = hash(cell);
    let at = fract(sky) - 0.2 - 0.6 * vec2f(hash(cell + 7.3), hash(cell + 19.1));
    let bright = pow(own, 14.0);
    let flicker = 0.9 + 0.1 * sin(opening.time * (1.0 + own * 2.0) + own * 40.0);
    let tint = mix(vec3f(1.0, 0.82, 0.66), vec3f(0.72, 0.84, 1.0), hash(cell + 3.7));
    return tint * bright * flicker * smoothstep(0.075, 0.0, length(at)) * 1.6;
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let half = 0.5206; // tan(0.96 / 2)
    let p = (pos.xy / opening.size * 2.0 - 1.0) * vec2f(opening.size.x / opening.size.y, -1.0) * half;
    let pitch = -0.599;
    let dir = normalize(vec3f(p.x, sin(pitch) + p.y * cos(pitch), -cos(pitch) + p.y * sin(pitch)));
    // Degrees above the edge of the planet, seen from 400 km up.
    let above = degrees(asin(dir.y)) + 19.78;
    let dawn = 1.0 - exp(-opening.time / 9.0);
    let sun = vec3f(0.60, -0.335, -0.73);
    let near = max(dot(dir, normalize(sun)), 0.0);
    let glow = pow(near, 7.0) * dawn;

    let blue = vec3f(0.10, 0.28, 0.95);
    let gold = vec3f(1.0, 0.50, 0.16);
    var color = vec3f(0.0);
    if above > 0.0 {
        color = stars(dir) * smoothstep(0.2, 2.5, above) * (1.0 - glow * 0.6);
        color += blue * (0.05 + 0.75 * glow + 0.10 * dawn) * exp(-above / 0.75);
        color += gold * glow * 1.5 * exp(-above / 0.28);
    } else {
        // The night side, with air brightening towards its rim.
        color = blue * vec3f(0.5, 0.75, 1.0) * (0.03 + 0.55 * glow + 0.05 * dawn) * exp(above / 2.4);
        color += gold * glow * 1.2 * exp(above / 0.5);
        color += vec3f(0.0015, 0.003, 0.007);
    }
    color += gold * pow(near, 900.0) * 3.0 * dawn;
    color = 1.0 - exp(-color * 1.3);
    // A little grain keeps the dark gradients from banding.
    color += (hash(pos.xy + fract(opening.time) * 61.0) - 0.5) / 400.0;
    return vec4f(max(color, vec3f(0.0)) * opening.alpha, opening.alpha);
}
