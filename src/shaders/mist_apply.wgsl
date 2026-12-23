// Lays the half-resolution mist over the image without bleeding across edges.

@group(1) @binding(0) var depth_map: texture_depth_2d;
@group(1) @binding(1) var mist: texture_2d<f32>;

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let full = vec2i(textureDimensions(depth_map));
    let half = vec2i(textureDimensions(mist));
    let ratio = vec2f(full) / vec2f(half);
    let z = 1.0 / max(textureLoad(depth_map, vec2i(in.pos.xy), 0), 1e-7);
    let at = in.uv * vec2f(half) - 0.5;
    let base = vec2i(floor(at));
    var sum = vec4f(0.0);
    var weight = 0.0;
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let texel = clamp(base + vec2i(x, y), vec2i(0), half - 1);
            let there = vec2i((vec2f(texel) + 0.5) * ratio);
            let s = 1.0 / max(textureLoad(depth_map, there, 0), 1e-7);
            let away = (vec2f(texel) - at) / 1.6;
            let w = exp(-dot(away, away)) * (exp(-8.0 * abs(s - z) / min(s, z)) + 1e-4);
            sum += textureLoad(mist, texel, 0) * w;
            weight += w;
        }
    }
    return sum / weight;
}
