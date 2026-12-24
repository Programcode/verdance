// The shallow shelf of sand and reef off the bay: turquoise from far above, with a line of surf where it ends. The same
// shape as the sea floor in cove.rs, whose numbers `SHELF_EAST` and the like are written in front of this. The meshes are
// far too coarse to show it from where it is meant to be seen.

struct Shelf {
    // Metres in from the edge, negative in the open sea.
    inside: f32,
    // Metres of water over it.
    depth: f32,
    // 0 to 1, how much of it is here at all.
    own: f32,
    // 1 where a channel cuts through the reef.
    gap: f32,
    // 1 in the deep bowl of the bay, which has a floor and waves of its own.
    bowl: f32,
    at: vec2f,
};

fn shelf_at(up: vec3f) -> Shelf {
    var out = Shelf(-1e6, 1e3, 0.0, 0.0, 0.0, vec2f(dot(up, SHELF_EAST), dot(up, SHELF_NORTH)) * frame.planet_radius);
    let q = out.at;
    if max(abs(q.x + 4000.0), abs(q.y)) > 14000.0 || dot(up, SHELF_UP) < 0.9 {
        return out;
    }
    let coast = -200.0 - 0.32 * (sqrt(q.y * q.y + 9.0e6) - q.y);
    let u = (q.y - 700.0) / 12600.0;
    let reach = 7200.0 * (1.0 - u * u) + 560.0 * sin(q.y / 2900.0 + 0.4) + 250.0 * sin(q.y / 1130.0 + 2.1 + 1.5 * sin(q.y / 2300.0)) + 80.0 * sin(q.y / 310.0 + 1.0);
    out.inside = (q.x - coast + reach) * 0.86;
    let g = (vec3f(q.y) - vec3f(-5200.0, 2100.0, 6900.0)) / 190.0;
    out.gap = max(exp(-g.x * g.x), max(exp(-g.y * g.y), exp(-g.z * g.z)));
    let patches = sin(q.x / 410.0 + 1.3 * sin(q.y / 530.0)) * sin(q.y / 370.0 + 1.1 * sin(q.x / 620.0));
    let i = out.inside;
    out.depth = select(mix(1.4 + 9.0 * out.gap, 3.6 + 1.6 * patches, smoothstep(180.0, 900.0, i)), 1.4 + 9.0 * out.gap - 0.11 * i, i < 0.0);
    out.bowl = 1.0 - smoothstep(3300.0, 4500.0, distance(q, vec2f(-600.0, -300.0)));
    out.depth += 9.0 * out.bowl;
    out.own = smoothstep(-500.0, -300.0, i) * (1.0 - smoothstep(2500.0, 5000.0, q.x - coast));
    return out;
}
