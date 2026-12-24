// Shared by every pass. Positions are metres relative to the eye, on world axes.
struct Frame {
    view_proj: mat4x4f,
    inv_view_proj: mat4x4f,
    // Last frame, relative to last frame's eye and without jitter. Add eye_delta to a position first.
    prev_view_proj: mat4x4f,
    planet_center: vec3f,
    planet_radius: f32,
    sun_dir: vec3f,
    sun_illuminance: f32,
    eye_up: vec3f,
    // Metres above sea level.
    eye_height: f32,
    // eye - previous eye.
    eye_delta: vec3f,
    frame_index: u32,
    // Eye position wrapped every 4096 m, to anchor repeating detail to the ground.
    eye_wrapped: vec3f,
    time: f32,
    size: vec2f,
    // Subpixel shift in clip space, already part of view_proj.
    jitter: vec2f,
    // Valley haze: floor in km, 1 / depth in km, extinction per km at the floor. See sky.rs.
    haze: vec4f,
    // The moon's centre relative to the eye, and its radius, metres.
    moon: vec4f,
    // The same for the burning world, then for its lake of fire.
    ember: vec4f,
    fire: vec4f,
    // The same as prev_view_proj, for what goes along with a ship under way: everything nearer than near.x metres. It
    // takes positions relative to this frame's eye.
    prev_near: mat4x4f,
    near: vec4f,
    // The great storm, see storm.rs. Its middle at sea level relative to the eye, w: 1 near enough to matter.
    storm: vec4f,
    // At the eye: darkness under its clouds, rain, the brightest flash, how much stronger the wind is.
    storm_here: vec4f,
    // The way rain falls past the eye, and how far it has fallen.
    storm_fall: vec4f,
    // Lightning: where, relative to the eye, and how bright.
    bolts: array<vec4f, 4>,
};
@group(0) @binding(0) var<uniform> frame: Frame;

struct Screen {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn fullscreen_vs(@builtin(vertex_index) i: u32) -> Screen {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Screen(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv);
}

// Unit ray through a screen uv.
fn view_ray(uv: vec2f) -> vec3f {
    let ndc = uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let p = frame.inv_view_proj * vec4f(ndc, 1.0, 1.0);
    return normalize(p.xyz / p.w);
}

// Eye-relative position from reversed depth. Depth 0 is infinitely far: check first.
fn position_at(uv: vec2f, depth: f32) -> vec3f {
    let ndc = uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let p = frame.inv_view_proj * vec4f(ndc, depth, 1.0);
    return p.xyz / p.w;
}

fn up_at(pos: vec3f) -> vec3f {
    return normalize(pos - frame.planet_center);
}

fn hash12(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}
