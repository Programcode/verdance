// Boulders on ground without air.

struct RockOut {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    // On the stone itself, metres, so its grain turns with it.
    @location(1) own: vec3f,
    @location(2) own_normal: vec3f,
    @location(3) @interpolate(flat) turn: vec4f,
    // How far below its middle, 1 at the foot.
    @location(4) low: f32,
};

@vertex
fn rock_vs(s: Stone) -> RockOut {
    var out: RockOut;
    let away = turned_by(s.turn, s.pos) * s.at_size.w;
    out.pos = s.at_size.xyz + away;
    out.clip = frame.view_proj * vec4f(out.pos, 1.0);
    out.own = s.pos * s.at_size.w + s.turn.xyz * 37.0;
    out.own_normal = s.normal;
    out.turn = s.turn;
    out.low = -dot(away, body_up(out.pos)) / (0.5 * s.at_size.w);
    return out;
}

@fragment
fn rock_fs(in: RockOut) -> @location(0) vec4f {
    let v = normalize(-in.pos);
    let own = normalize(in.own_normal);
    let s = Spot(in.own, dpdx(in.own), dpdy(in.own), own, own, own, 0.0);
    let g = matter(s, ROCK, 2.6);
    let up = body_up(in.pos);
    let shape = normalize(turned_by(in.turn, own));
    let n = normalize(turned_by(in.turn, g.n));
    // Dust settles on top and splashes up the foot.
    let dusty = saturate(smoothstep(0.55, 0.95, dot(shape, up)) + smoothstep(0.1, 0.5, in.low) * 0.6 - g.height * 0.4);
    let albedo = mix(moon_albedo(0.45, 0.0, 0.35) * (0.60 + 0.80 * g.height), moon_albedo(0.65, 0.0, 0.0), dusty);
    let lie = normalize(mix(shape, up, 0.35 * dusty));
    return moon_light(in.pos, v, lie, n, albedo, g.open * (1.0 - 0.5 * smoothstep(-0.2, 0.5, in.low)), 1.0, 0.0);
}
