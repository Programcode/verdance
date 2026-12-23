@group(1) @binding(0) var hdr_tex: texture_2d<f32>;

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let hdr = textureLoad(hdr_tex, vec2i(in.pos.xy), 0).rgb * 0.18;
    let mapped = clamp((hdr * (2.51 * hdr + 0.03)) / (hdr * (2.43 * hdr + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
    return vec4f(mapped, 1.0);
}
