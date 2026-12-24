struct Solid {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    // Colour, roughness.
    @location(2) paint: vec4f,
    // Metal, light given off.
    @location(3) finish: vec2f,
};

@vertex
fn vs(
    @location(0) pos: vec3f, @location(1) normal: vec3f, @location(2) paint: vec4f, @location(3) finish: vec2f,
    @location(4) x: vec4f, @location(5) y: vec4f, @location(6) z: vec4f, @location(7) tint: vec4f,
) -> Solid {
    let p = vec4f(pos, 1.0);
    let world = vec3f(dot(x, p), dot(y, p), dot(z, p));
    let turned = vec3f(dot(x.xyz, normal), dot(y.xyz, normal), dot(z.xyz, normal));
    return Solid(frame.view_proj * vec4f(world, 1.0), world, turned, vec4f(paint.rgb * tint.rgb, paint.a), vec2f(finish.x, finish.y * tint.w));
}

@fragment
fn fs(in: Solid) -> @location(0) vec4f {
    let v = -normalize(in.pos);
    // Either side of a triangle may be seen, whichever way it winds. The triangle itself tells which, because a
    // smooth normal can lean away from the eye at the edge of a round shape.
    let flat = cross(dpdx(in.pos), dpdy(in.pos));
    var n = normalize(in.normal);
    n *= select(1.0, -1.0, dot(n, flat) * dot(flat, v) < 0.0);
    let open = 0.45 + 0.55 * saturate(dot(n, up_at(in.pos)) * 0.5 + 0.5);
    return solid_light(in.pos, n, v, in.paint.rgb, clamp(in.paint.a, 0.05, 1.0), in.finish.x, in.paint.rgb * in.finish.y,
        open, sky_open(in.pos), glow_light(in.pos, n));
}
