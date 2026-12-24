// Stretches the finished picture over a window with more pixels than it was made with. A Catmull-Rom
// filter in five bilinear taps keeps edges crisp where plain bilinear would smear them.
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var linear_clamp: sampler;

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(picture));
    let at = in.uv * size;
    let mid = floor(at - 0.5) + 0.5;
    let f = at - mid;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let p0 = (mid - 1.0) / size;
    let p3 = (mid + 2.0) / size;
    let p12 = (mid + w2 / w12) / size;
    var sum = textureSampleLevel(picture, linear_clamp, p12, 0.0).rgb * w12.x * w12.y;
    sum += textureSampleLevel(picture, linear_clamp, vec2f(p12.x, p0.y), 0.0).rgb * w12.x * w0.y;
    sum += textureSampleLevel(picture, linear_clamp, vec2f(p0.x, p12.y), 0.0).rgb * w0.x * w12.y;
    sum += textureSampleLevel(picture, linear_clamp, vec2f(p3.x, p12.y), 0.0).rgb * w3.x * w12.y;
    sum += textureSampleLevel(picture, linear_clamp, vec2f(p12.x, p3.y), 0.0).rgb * w12.x * w3.y;
    let total = w12.x * w12.y + w12.x * w0.y + w0.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return vec4f(max(sum / total, vec3f(0.0)), 1.0);
}
