// Darkens crevices. Only the ambient share of a pixel's light, which the opaque
// passes write to alpha, is touched, so sunlit ground stays bright.

@group(1) @binding(0) var<uniform> lens: Lens;
@group(1) @binding(1) var depth_map: texture_depth_2d;
@group(1) @binding(2) var occlusion: texture_2d<f32>;
@group(1) @binding(3) var source: texture_2d<f32>;

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let pixel = vec2i(in.pos.xy);
    let color = textureLoad(source, pixel, 0);
    let depth = textureLoad(depth_map, pixel, 0);
    if depth <= 0.0 {
        return color;
    }
    let z = lens.right.w / depth;
    let size = vec2i(textureDimensions(occlusion));
    let base = vec2i(floor(in.pos.xy * 0.5 - 0.5));
    var sum = 0.0;
    var weight = 1e-5;
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let s = textureLoad(occlusion, clamp(base + vec2i(x, y), vec2i(0), size - 1), 0).xy;
            let w = max(1.0 - abs(s.y - z) / (0.03 * z + 0.05), 0.0) + 1e-4;
            sum += s.x * w;
            weight += w;
        }
    }
    let ao = sum / weight;
    // Light that bounces out of a crevice keeps some of its surface colour.
    let tint = color.rgb / max(max(color.r, max(color.g, color.b)), 1e-5);
    let shade = mix(vec3f(ao), vec3f(sqrt(ao)), tint * 0.5);
    return vec4f(color.rgb * mix(vec3f(1.0), shade, saturate(color.a)), color.a);
}
