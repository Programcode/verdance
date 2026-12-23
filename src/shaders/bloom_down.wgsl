// Halves the image, thirteen taps so small highlights do not shimmer.
@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var linear_clamp: sampler;

fn tap(uv: vec2f) -> vec3f {
    return min(textureSampleLevel(source, linear_clamp, uv, 0.0).rgb, vec3f(4000.0));
}

fn box(a: vec3f, b: vec3f, c: vec3f, d: vec3f) -> vec4f {
    let m = (a + b + c + d) * 0.25;
    let w = 1.0 / (1.0 + dot(m, vec3f(0.2126, 0.7152, 0.0722)) * 0.2);
    return vec4f(m * w, w);
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let px = 1.0 / vec2f(textureDimensions(source));
    let uv = in.uv;
    let a = tap(uv + px * vec2f(-2.0, -2.0));
    let b = tap(uv + px * vec2f(0.0, -2.0));
    let c = tap(uv + px * vec2f(2.0, -2.0));
    let d = tap(uv + px * vec2f(-2.0, 0.0));
    let e = tap(uv);
    let f = tap(uv + px * vec2f(2.0, 0.0));
    let g = tap(uv + px * vec2f(-2.0, 2.0));
    let h = tap(uv + px * vec2f(0.0, 2.0));
    let i = tap(uv + px * vec2f(2.0, 2.0));
    let inner = box(tap(uv + px * vec2f(-1.0, -1.0)), tap(uv + px * vec2f(1.0, -1.0)),
        tap(uv + px * vec2f(-1.0, 1.0)), tap(uv + px * vec2f(1.0, 1.0)));
    let sum = inner * 0.5 + (box(a, b, d, e) + box(b, c, e, f) + box(d, e, g, h) + box(e, f, h, i)) * 0.125;
    return vec4f(sum.rgb / sum.a, 1.0);
}
