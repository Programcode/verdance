// Waves arriving at a shore. Everything follows from how deep the still sea is here, the place and the time, so the water,
// which this lifts, and the sand, which it wets, always agree. `depth` is negative ashore: how high the ground lies.

// Seconds from one wave to the next.
const SURF_BEAT: f32 = 9.5;
// Rise of the sand where waves run up it, and how far they do, metres. Matches cove.rs.
const FORESHORE: f32 = 0.085;
const SURF_RUN: f32 = 12.5;
// Seconds up the sand and back.
const SURF_UP: f32 = 3.0;
const SURF_DOWN: f32 = 5.4;

struct Surf {
    // Metres above the still sea.
    level: f32,
    // Seconds since a crest passed, negative before the next.
    since: f32,
    // Metres to the water's edge, negative ashore.
    off: f32,
    // 0 a swell, 1 a wall of white water.
    broken: f32,
    // Height of this wave, metres.
    tall: f32,
    // Metres of water over the sand, and how far this is from where it ends.
    film: f32,
    inside: f32,
};

fn offshore(depth: f32) -> f32 {
    return select(14.0 + (depth - 14.0 * FORESHORE) / 0.021, depth / FORESHORE, depth < 14.0 * FORESHORE);
}

// Waves slow down in shallow water. Seconds a crest still needs to the water's edge.
fn surf_due(off: f32) -> f32 {
    return 22.8 * (sqrt(0.4 + 0.028 * max(off, 0.0)) - 0.632);
}

// Metres a second.
fn surf_pace(off: f32) -> f32 {
    return 3.13 * sqrt(0.4 + 0.028 * max(off, 0.0));
}

// No crest is quite straight. Seconds it runs ahead here. Repeats every 4096 m, as positions do.
fn surf_bend(p: vec2f) -> f32 {
    let q = p * (6.2831853 / 4096.0);
    return 1.0 * sin(dot(q, vec2f(17.0, 9.0))) + 0.8 * sin(dot(q, vec2f(-11.0, 23.0)) + 1.7) + 0.30 * sin(dot(q, vec2f(61.0, -38.0)) + 0.6);
}

// Waves differ, and no wave is as high everywhere.
fn surf_size(wave: f32, p: vec2f) -> f32 {
    let q = p * (6.2831853 / 4096.0);
    let own = hash12(vec2f(wave + 7.0, 3.0));
    return (0.55 + 0.45 * own) * (0.76 + 0.24 * sin(dot(q, vec2f(-23.0, 14.0)) + wave * 1.9) + 0.13 * sin(dot(q, vec2f(83.0, 51.0)) + wave * 4.1)
        + 0.050 * sin(dot(q, vec2f(431.0, 263.0)) + wave * 2.7) + 0.035 * sin(dot(q, vec2f(-811.0, 977.0)) + wave * 5.3));
}

// How far up the sand a wave stands `age` seconds after it broke on the edge, metres.
fn surf_edge(age: f32, run: f32) -> f32 {
    let t = (age - SURF_UP) / select(SURF_DOWN, SURF_UP, age < SURF_UP);
    return run * (1.0 - t * t);
}

fn surf(depth: f32, p: vec2f) -> Surf {
    var out: Surf;
    let off = offshore(depth);
    let bend = surf_bend(p);
    let clock = (frame.time + surf_due(off) + bend) / SURF_BEAT;
    let wave = round(clock);
    let e = (clock - wave) * SURF_BEAT;
    let size = surf_size(wave, p);
    let near = 1.0 - smoothstep(30.0, 125.0, off);
    // It rises as the ground comes up, breaks, and rolls in ever lower.
    let swell = 0.45 + 1.15 * (1.0 - smoothstep(80.0, 260.0, off));
    let tall = size * min(swell, 0.26 + 0.0165 * max(off, 0.0)) * (1.0 - 0.8 * smoothstep(500.0, 1500.0, off)) * smoothstep(-1.0, 9.0, off);
    let front = mix(2.7, 0.42, near);
    let back = mix(3.4, 4.4, near);
    let shape = select(pow(1.0 - min(e / back, 1.0), 1.7), smoothstep(-front, 0.0, e), e < 0.0);
    out.since = e;
    out.off = off;
    out.tall = tall;
    // High parts break first, far out, and the wave peels from there to both sides.
    out.broken = (1.0 - smoothstep(-22.0, 14.0, off - 150.0 * (size - 0.22))) * smoothstep(-4.0, 6.0, off);
    // The last wave to break on the edge, on its way up the sand or back down.
    let last = (frame.time + bend) / SURF_BEAT;
    let age = fract(last) * SURF_BEAT;
    let run = SURF_RUN * surf_size(floor(last), p);
    let edge = surf_edge(age, run);
    out.inside = edge + off;
    out.film = 0.17 * pow(saturate(out.inside / (max(edge, 0.0) + 7.0)), 0.8) * mix(1.0, 0.45, smoothstep(SURF_UP, SURF_UP + SURF_DOWN, age));
    if depth > 0.0 {
        out.level = tall * (shape - 0.28) + out.film * exp(-off / 4.0);
    } else {
        // Just clear of the sand a little beyond its edge, so that the edge is not cut by the mesh. Below it elsewhere.
        out.level = select(-0.07, max(out.film, 0.012), out.inside > -4.0) - depth;
    }
    return out;
}

// Seconds since the sea last covered the sand this many metres above the water's edge.
fn surf_left(inland: f32, p: vec2f) -> f32 {
    let last = (frame.time + surf_bend(p)) / SURF_BEAT;
    for (var i = 0; i < 4; i++) {
        let age = (fract(last) + f32(i)) * SURF_BEAT;
        let part = 1.0 - inland / (SURF_RUN * surf_size(floor(last) - f32(i), p));
        if part <= 0.0 {
            continue;
        }
        let root = sqrt(min(part, 1.0));
        if age < SURF_UP * (1.0 - root) {
            continue;
        }
        return max(age - SURF_UP - SURF_DOWN * root, 0.0);
    }
    return 60.0;
}
