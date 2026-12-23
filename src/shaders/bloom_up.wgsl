// Doubles a blurred level with a soft tent and adds it to the finer one.
@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var linear_clamp: sampler;

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let px = 1.0 / vec2f(textureDimensions(source));
    var sum = vec3f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let w = f32((2 - abs(x)) * (2 - abs(y))) / 16.0;
            sum += textureSampleLevel(source, linear_clamp, in.uv + vec2f(vec2i(x, y)) * px, 0.0).rgb * w;
        }
    }
    // Blended as sum * a + existing * (1 - a).
    return vec4f(sum, 0.55);
}
