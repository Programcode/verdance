// Placing a terrain tile's vertices. Shared by ground and water.

struct Tile {
    // Tile origin relative to the eye, and tile size in metres.
    @location(4) offset_size: vec4f,
    // Face coordinates of the corner in metres, wrapped at 4096. Then this level's range and metres per cover texel.
    @location(5) corner_range: vec4f,
    // Atlas slot | how far mountains are carved at the corners << 16, parent's slot | quadrant << 16 | face << 20 | level << 24, tile x and y.
    @location(6) ids: vec4u,
    // The landmark relative to the eye, and what distances near it are multiplied by.
    @location(7) focus: vec4f,
    // Height of the water nearest to each corner, far below when there is none.
    @location(8) levels: vec4f,
};

const QUADS: f32 = 32.0;

// 0 is the tile's own shape, 1 its parent's.
fn morph_at(dist: f32, range: f32) -> f32 {
    return smoothstep(0.76, 0.95, dist / range);
}

// Distance for choosing detail. The landmark counts as closer, so it stays sharp from high up.
// Matches `Focus::judge` in tree.rs.
fn judged_distance(p: vec3f, focus: vec4f) -> f32 {
    return length(p) * mix(focus.w, 1.0, smoothstep(24000.0, 120000.0, distance(p, focus.xyz)));
}

struct Placed {
    pos: vec3f,
    morph: f32,
};

fn place(tile: Tile, pos: vec3f, coarse: vec3f) -> Placed {
    let far = coarse + tile.offset_size.xyz;
    let m = morph_at(judged_distance(far, tile.focus), tile.corner_range.z);
    return Placed(mix(pos + tile.offset_size.xyz, far, m), m);
}

fn face_u(face: u32) -> vec3f {
    var axes = array(vec3f(0, 1, 0), vec3f(0, 0, 1), vec3f(0, 0, 1), vec3f(1, 0, 0), vec3f(1, 0, 0), vec3f(0, 1, 0));
    return axes[face];
}

fn face_v(face: u32) -> vec3f {
    var axes = array(vec3f(0, 0, 1), vec3f(0, 1, 0), vec3f(1, 0, 0), vec3f(0, 0, 1), vec3f(0, 1, 0), vec3f(1, 0, 0));
    return axes[face];
}

const ATLAS_COLUMNS: u32 = 33u;
const ATLAS_ROWS: f32 = 46.0;

// Atlas coordinates of a tile's point. `cell` is texels per tile, borders included.
fn atlas_uv(slot: u32, uv: vec2f, cell: f32) -> vec2f {
    let corner = vec2f(f32(slot % ATLAS_COLUMNS), f32(slot / ATLAS_COLUMNS)) * cell;
    let texel = corner + 0.5 + clamp(uv, vec2f(0.0), vec2f(1.0)) * (cell - 1.0);
    return texel / (cell * vec2f(f32(ATLAS_COLUMNS), ATLAS_ROWS));
}

// Where a point sits in the parent tile.
fn parent_uv(uv: vec2f, quadrant: u32) -> vec2f {
    return (uv + vec2f(f32(quadrant & 1u), f32(quadrant >> 1u))) * 0.5;
}

fn tile_slot(ids: vec4u) -> u32 { return ids.x & 0xffffu; }
fn tile_parent(ids: vec4u) -> u32 { return ids.y & 0xffffu; }
fn tile_quadrant(ids: vec4u) -> u32 { return (ids.y >> 16u) & 3u; }
fn tile_face(ids: vec4u) -> u32 { return (ids.y >> 20u) & 7u; }
fn tile_level(ids: vec4u) -> u32 { return ids.y >> 24u; }

// Smooth noise that never repeats, 0..1, for shapes a hundred metres and up. `p` is metres on the whole face.
fn wide_noise(p: vec2f, size: f32) -> f32 {
    let q = p / size;
    let c = floor(q);
    let f = q - c;
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash12(c), hash12(c + vec2f(1.0, 0.0)), u.x);
    let b = mix(hash12(c + vec2f(0.0, 1.0)), hash12(c + vec2f(1.0, 1.0)), u.x);
    return mix(a, b, u.y);
}

// Several sizes of it, leaving out what is too small to see.
fn country(p: vec2f, footprint: f32) -> f32 {
    var sum = 0.0;
    var size = 110.0;
    var weight = 0.2;
    for (var i = 0; i < 5; i++) {
        sum += weight * mix(wide_noise(p + f32(i) * 7717.0, size), 0.5, smoothstep(size * 0.15, size * 0.5, footprint));
        size *= 5.3;
    }
    return sum;
}

// Rivers narrower than the water mesh can follow are painted on the ground from this level up.
const RIVER_LEVEL: u32 = 15u;
// Puddles appear in tiles from this level down.
const PUDDLE_LEVEL: u32 = 18u;
