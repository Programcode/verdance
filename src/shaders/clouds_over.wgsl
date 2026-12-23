// Lays the low resolution clouds over the full image without bleeding across edges.

@group(2) @binding(0) var depth_tex: texture_depth_2d;
@group(2) @binding(1) var clouds_tex: texture_2d<f32>;

fn away(depth: f32) -> f32 {
    return select(0.1 / depth, 1e7, depth <= 0.0);
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(clouds_tex));
    let scale = f32(field.steps.z);
    let mine = away(textureLoad(depth_tex, vec2i(in.pos.xy), 0));
    let at = in.pos.xy / scale - 0.5 - field.shift.xy;
    let corner = vec2i(floor(at));
    let f = at - floor(at);
    var sum = vec4f(0.0);
    var total = 0.0;
    for (var i = 0; i < 4; i++) {
        let o = vec2i(i & 1, i >> 1);
        let c = clamp(corner + o, vec2i(0), size - 1);
        let theirs = away(textureLoad(depth_tex, vec2i(clamp((vec2f(c) + 0.5 + field.shift.xy) * scale, vec2f(0.0), frame.size - 1.0)), 0));
        let near = mix(1.0 - f.x, f.x, f32(o.x)) * mix(1.0 - f.y, f.y, f32(o.y));
        let alike = 1.0 / (1e-3 + abs(log(mine / theirs)) * 8.0);
        let share = (near + 1e-3) * alike;
        sum += share * textureLoad(clouds_tex, c, 0);
        total += share;
    }
    return sum / total;
}
