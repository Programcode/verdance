@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let air = paint(in);
    return vec4f(air.light, dot(air.through, vec3f(0.3, 0.5, 0.2)));
}
