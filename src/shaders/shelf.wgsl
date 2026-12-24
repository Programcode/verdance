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

// How far east the shelf begins, `y` metres north along the coast.
fn shelf_edge(y: f32) -> f32 {
    let coast = -200.0 - 0.32 * (sqrt(y * y + 9.0e6) - y);
    let u = (y - 700.0) / 12600.0;
    return coast - 7200.0 * (1.0 - u * u) - 560.0 * sin(y / 2900.0 + 0.4) - 250.0 * sin(y / 1130.0 + 2.1 + 1.5 * sin(y / 2300.0)) - 80.0 * sin(y / 310.0 + 1.0);
}

fn shelf_at(pos: vec3f) -> Shelf {
    // Taken from the eye, so that neighbouring points agree to the centimetre.
    let from_eye = vec2f(dot(pos, SHELF_EAST), dot(pos, SHELF_NORTH));
    var out = Shelf(-1e6, 1e3, 0.0, 0.0, 0.0, from_eye - vec2f(dot(frame.planet_center, SHELF_EAST), dot(frame.planet_center, SHELF_NORTH)));
    let q = out.at;
    if max(abs(q.x + 4000.0), abs(q.y)) > 14000.0 || dot(pos - frame.planet_center, SHELF_UP) < 0.0 {
        return out;
    }
    let coast = -200.0 - 0.32 * (sqrt(q.y * q.y + 9.0e6) - q.y);
    out.inside = (q.x - shelf_edge(q.y)) * 0.86;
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

// Metres from one breaker on the reef to the next, and seconds between them.
const ROLLER: f32 = 62.0;
const ROLLER_BEAT: f32 = 10.5;

struct Roller {
    // Metres above the still sea.
    lift: f32,
    // 0 behind a crest to 1 at the foot of its front.
    phase: f32,
    // How much of the swell runs here at all, and how much of it is broken.
    here: f32,
    broken: f32,
};

// The swell rises where the wall of the reef comes up, breaks on its edge and rolls in ever lower.
fn roller(s: Shelf) -> Roller {
    let along = s.at.y;
    let i = s.inside - 20.0 + 22.0 * sin(along / 143.0 + 1.2 * sin(along / 61.0));
    // Crests lean across the reef, each stretch of it at its own moment.
    let clock = i / ROLLER - frame.time / ROLLER_BEAT + 0.55 * sin(along / 410.0 + 1.0) + 0.30 * sin(along / 173.0);
    let wave = floor(clock);
    var out: Roller;
    out.phase = clock - wave;
    // No wave is as high everywhere, nor like the one before.
    let own = hash12(vec2f(wave + 211.0, 5.0));
    let size = (0.55 + 0.45 * own) * (0.62 + 0.38 * sin(along / 131.0 + wave * 2.3 + 1.4 * sin(along / 317.0)) + 0.16 * sin(along / 47.0 - wave * 4.1));
    out.here = smoothstep(-190.0, -20.0, i) * exp(-max(i, 0.0) / 105.0) * (1.0 - s.gap) * s.own * (1.0 - s.bowl);
    out.broken = smoothstep(-50.0, 20.0, i + 60.0 * (size - 0.6)) * smoothstep(0.10, 0.42, size);
    // A long back and a short front.
    let shape = pow(out.phase, 2.2) * (1.0 - smoothstep(0.84, 1.0, out.phase));
    // The troughs lie equally deep, or one wave would end in a step down to the next.
    out.lift = 4.2 * out.here * (size * shape - 0.10);
    return out;
}
