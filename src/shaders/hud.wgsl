struct Hud {
    size: vec2f,
    ring: vec2f,
    ring_alpha: f32,
    fill: f32,
    hint_alpha: f32,
    scale: f32,
    // Plate pixels per design pixel.
    fine: f32,
    // The ring round a place not visited yet: how far closed in, where, light in its middle, strength.
    near: f32,
    lure_x: f32,
    lure_y: f32,
    glow_r: f32,
    glow_g: f32,
    glow_b: f32,
    lure_alpha: f32,
    // Radius of both rings, and how far a ripple has closed in on the second.
    ring_wide: f32,
    lure_wide: f32,
    ripple: f32,
};
@group(0) @binding(0) var<uniform> hud: Hud;
@group(0) @binding(1) var plate: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;

struct Quad {
    @builtin(position) pos: vec4f,
    // Pixels from the middle of the quad, at 1080 lines.
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) kind: u32,
};

const PLATE = vec2f(768.0, 64.0);

@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) kind: u32) -> Quad {
    var corners = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0),
        vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    );
    var half = PLATE * 0.5 + 40.0;
    var middle = vec2f(hud.size.x * 0.5, hud.size.y - 118.0 * hud.scale);
    if kind == 0u {
        half = vec2f(hud.ring_wide + 25.0);
        middle = hud.ring;
    } else if kind == 2u {
        half = vec2f(hud.lure_wide + 82.0);
        middle = vec2f(hud.lure_x, hud.lure_y);
    }
    let at = corners[i] * half;
    let pixel = middle + at * hud.scale;
    let ndc = pixel / hud.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    return Quad(vec4f(ndc, 0.0, 1.0), at, kind);
}

// White on a soft dark edge, so it reads over snow and over forest.
fn ink(line: f32, shade: f32, alpha: f32) -> vec4f {
    let a = max(line, shade * 0.38) * alpha;
    return vec4f(vec3f(0.96, 0.95, 0.90) * line * alpha, a);
}

fn letters(at: vec2f) -> f32 {
    let inside = all(abs(at) < PLATE * 0.5);
    let uv = (at + PLATE * 0.5) * hud.fine / vec2f(textureDimensions(plate));
    return textureSampleLevel(plate, smooth_sampler, uv, 0.0).r * f32(inside);
}

@fragment
fn fs(in: Quad) -> @location(0) vec4f {
    let px = 1.0 / hud.scale;
    if in.kind == 0u {
        let r = length(in.at);
        let radius = hud.ring_wide - 3.0 * hud.fill;
        let thin = 1.0 - smoothstep(0.7, 0.7 + px, abs(r - radius));
        // Clockwise from the top.
        let turn = fract(atan2(in.at.x, -in.at.y) / 6.2831853 + 1.0);
        let thick = 1.0 - smoothstep(2.0, 2.0 + px, abs(r - radius));
        let swept = thick * step(turn, hud.fill) * step(0.001, hud.fill);
        let shade = 1.0 - smoothstep(0.0, 7.0, abs(r - radius));
        return ink(max(thin * 0.75, swept), shade * 0.7, hud.ring_alpha);
    }
    if in.kind == 2u {
        // Wide and hardly there from the side, down to the size of the other ring when looked at.
        let r = length(in.at);
        let radius = hud.lure_wide + mix(34.0, 2.0, smoothstep(0.0, 0.9, hud.near));
        // Every now and then another one closes in on it and melts into it.
        let run = saturate(hud.ripple * 2.0);
        let outer = radius + 34.0 * (1.0 - run) * (1.0 - run);
        let echo = (1.0 - smoothstep(0.6, 0.6 + px, abs(r - outer))) * run * (1.0 - run) * 3.2;
        let thin = max(1.0 - smoothstep(0.6, 0.6 + px, abs(r - radius)), echo);
        let shade = 1.0 - smoothstep(0.0, 6.0, abs(r - radius));
        let glow = vec3f(hud.glow_r, hud.glow_g, hud.glow_b) * exp(-r * r / 90.0) * 0.5 * hud.near * hud.lure_alpha;
        return ink(thin * 0.75, shade * 0.5, hud.lure_alpha) + vec4f(glow, 0.0);
    }
    let line = letters(in.at);
    var shade = 0.0;
    for (var i = 0; i < 12; i++) {
        let a = f32(i) * 2.39996;
        let o = vec2f(cos(a), sin(a)) * (1.5 + f32(i) * 0.6);
        shade += letters(in.at + o);
    }
    return ink(line, min(shade / 5.0, 1.0), hud.hint_alpha);
}
