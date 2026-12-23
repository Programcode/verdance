// Halves an atlas page for its next mip. Everything is stored multiplied by coverage, so plain
// averages stay right.
@group(1) @binding(0) var from_albedo: texture_2d<f32>;
@group(1) @binding(1) var from_detail: texture_2d<f32>;

struct Shrunk {
    @location(0) albedo: vec4f,
    @location(1) detail: vec4f,
};

@fragment
fn fs(in: Screen) -> Shrunk {
    let p = vec2i(in.pos.xy) * 2;
    var out = Shrunk(vec4f(0.0), vec4f(0.0));
    for (var i = 0; i < 4; i++) {
        let q = p + vec2i(i & 1, i >> 1u);
        out.albedo += textureLoad(from_albedo, q, 0) * 0.25;
        out.detail += textureLoad(from_detail, q, 0) * 0.25;
    }
    return out;
}
