struct Painted {
    @location(0) @blend_src(0) light: vec4f,
    @location(0) @blend_src(1) through: vec4f,
};

@fragment
fn fs(in: Screen) -> Painted {
    let air = paint(in);
    return Painted(vec4f(air.light, 1.0), vec4f(air.through, 1.0));
}
