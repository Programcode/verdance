// Frost that blows off near the engines: a few soft puffs from each vent that grow, slow down and thin out.
struct Place { x: vec4f, y: vec4f, z: vec4f };
@group(1) @binding(0) var depth_tex: texture_depth_2d;
@group(2) @binding(0) var<uniform> place: Place;

// Where each vent is on the ship, and which way it blows. The length is how far a puff gets, metres.
const PUFFS: u32 = 22u;
const FROM = array(vec3f(63.0, 96.0, 938.0), vec3f(-60.0, 98.0, 944.0), vec3f(66.0, 10.0, 962.0), vec3f(-66.0, 6.0, 958.0), vec3f(66.6, -6.4, 38.0));
const WAY = array(vec3f(52.0, 74.0, 12.0), vec3f(-44.0, 82.0, 8.0), vec3f(88.0, -26.0, 16.0), vec3f(-90.0, -18.0, 22.0), vec3f(15.0, -4.0, 3.0));
// Seconds from one burst to the next, and how long a puff lasts.
const EVERY = array(23.0, 31.0, 19.0, 27.0, 13.0);
const LASTS: f32 = 6.5;
const BURST: f32 = 4.0;

struct Puff {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) thick: f32,
    @location(2) @interpolate(flat) light: vec3f,
    @location(3) @interpolate(flat) seed: f32,
};

@vertex
fn vs(@builtin(vertex_index) v: u32, @builtin(instance_index) n: u32) -> Puff {
    let vent = n / PUFFS;
    let i = f32(n % PUFFS);
    var out: Puff;
    out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    let whole = floor((frame.time + f32(vent) * 7.3) / EVERY[vent]);
    let since = (frame.time + f32(vent) * 7.3) - whole * EVERY[vent];
    let age = (since - i / f32(PUFFS) * BURST) / LASTS;
    if age <= 0.0 || age >= 1.0 { return out; }
    let a = vec3f(hash12(vec2f(i, whole + 1.0)), hash12(vec2f(i, whole + 2.0)), hash12(vec2f(i, whole + 3.0))) - 0.5;
    let way = WAY[vent];
    let reach = length(way);
    let go = 1.0 - pow(1.0 - age, 2.4);
    let own = FROM[vent] + way * go * (0.8 + 0.4 * a.x) + a * reach * 0.42 * go;
    let p = vec4f(own, 1.0);
    let middle = vec3f(dot(place.x, p), dot(place.y, p), dot(place.z, p));
    let clip = frame.view_proj * vec4f(middle, 1.0);
    if clip.w < 0.5 { return out; }
    let wide = reach * (0.02 + 0.17 * go);
    let corner = array(vec2f(-1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0))[v];
    // Pixels across, from the height of the picture and the field of view in the projection.
    let scale = length(vec3f(frame.view_proj[0].y, frame.view_proj[1].y, frame.view_proj[2].y));
    let tall = wide * scale;
    out.clip = clip + vec4f(corner * vec2f(tall * frame.size.y / frame.size.x, tall), 0.0, 0.0);
    out.uv = corner;
    out.thick = 0.34 * smoothstep(0.0, 0.08, age) * pow(1.0 - age, 1.6) * smoothstep(0.0, 1.0, length(middle) / (wide * 3.0));
    // Small crystals: brightest with the sun behind them.
    let mu = dot(normalize(middle), frame.sun_dir);
    out.light = frame.sun_illuminance * (0.055 + 0.14 * pow(saturate(0.5 + 0.5 * mu), 6.0)) * vec3f(0.95, 0.98, 1.0) + vec3f(0.05, 0.10, 0.18);
    out.seed = a.y * 40.0 + 20.0;
    return out;
}

fn wisp(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2f(1.0, 0.0)), w.x), mix(hash12(i + vec2f(0.0, 1.0)), hash12(i + 1.0), w.x), w.y);
}

@fragment
fn fs(in: Puff) -> @location(0) vec4f {
    if textureLoad(depth_tex, vec2i(in.clip.xy), 0) > in.clip.z { discard; }
    let r = length(in.uv);
    if r > 1.0 { discard; }
    let ragged = wisp(in.uv * 2.1 + in.seed) * 0.65 + wisp(in.uv * 5.3 + in.seed) * 0.35;
    let cover = in.thick * smoothstep(1.0, 0.1, r + (0.5 - ragged) * 0.7);
    return vec4f(in.light * cover, 1.0 - cover);
}
