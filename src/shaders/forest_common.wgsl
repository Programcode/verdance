// Shared by the forest's culling and drawing. Mirrors src/forest.rs and src/forest/place.rs.

struct Plant {
    pos: vec3f,
    yaw_scale: u32,
    up: u32,
    shape_sky_random: u32,
    tint: u32,
    cell: u32,
};

struct Cell {
    // Cell origin relative to the eye.
    offset: vec3f,
    // 0 when it has just loaded, 1 once fully faded in.
    grown: f32,
};

struct Shape {
    // Distance at which each mesh hands over to the next, for scale 1. The last one hands over
    // to the impostor, or ends at `range` when there is none.
    until: vec3f,
    range: f32,
    height: f32,
    radius: f32,
    // Middle of its bounds above the origin, and how far the bounds reach from there.
    middle: f32,
    reach: f32,
    // First of its three bins.
    bin: u32,
    // Layer in the impostor atlas, or -1.
    impostor: i32,
    // 1: fades by dither, 0: shrinks into the ground.
    dithers: u32,
    pad: u32,
};

struct View {
    view_proj: mat4x4f,
    // Inside is dot(n, p) + w > 0.
    planes: array<vec4f, 6>,
    chunks: u32,
    // Multiplies every mesh distance. Below 1 is cheaper.
    detail: f32,
    // Skip plants whose bounds are smaller than this share of their distance.
    smallest: f32,
    is_shadow: u32,
    // Towards the sun, for shadow views. w: skip plants that reach less than this many metres.
    toward: vec4f,
    // x: multiplies the mesh distances of trees once more, less where they crowd round the eye.
    trees: vec4f,
};

// Far trees go into rings, each twice as wide as the last, and the nearest ring is drawn first:
// what it covers costs nothing in the next. Matches FAR_RINGS in src/forest.rs.
const FAR_RINGS: u32 = 8u;
const FADE: f32 = 0.86;
const LODS: u32 = 3u;
const PLANT_MASK: u32 = 0x1fffffu;

fn plant_scale(p: Plant) -> f32 {
    return f32(p.yaw_scale >> 16u) / 4096.0;
}

fn plant_shape(p: Plant) -> u32 {
    return p.shape_sky_random & 0xfffu;
}

fn unpack_oct(v: u32) -> vec3f {
    let e = unpack2x16snorm(v);
    var n = vec3f(e, 1.0 - abs(e.x) - abs(e.y));
    if n.z < 0.0 {
        let s = select(vec2f(-1.0), vec2f(1.0), n.xy >= vec2f(0.0));
        n = vec3f((1.0 - abs(n.yx)) * s, n.z);
    }
    return normalize(n);
}

// Where this plant stops being drawn.
fn plant_range(p: Plant, s: Shape) -> f32 {
    let late = f32(p.tint >> 24u) / 255.0;
    return s.range * (0.3 + 0.7 * late);
}
