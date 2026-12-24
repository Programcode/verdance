// Frost that blows off near the engines: a few soft puffs from each vent that grow, slow down and thin out. Under way
// also what the engines throw out at the stern, and the jets at the bow that stop the ship again.
struct Place { x: vec4f, y: vec4f, z: vec4f, panes: array<vec4f, 2>, failing: vec4f, beats: vec4f, drive: vec4f };
@group(1) @binding(0) var depth_tex: texture_depth_2d;
@group(2) @binding(0) var<uniform> place: Place;

// Where each vent is on the ship, and which way it blows. The length is how far a puff gets, metres.
const PUFFS: u32 = 22u;
const FROM = array(vec3f(63.0, 96.0, 938.0), vec3f(-60.0, 98.0, 944.0), vec3f(66.0, 10.0, 962.0), vec3f(-66.0, 6.0, 958.0), vec3f(66.6, -6.4, 38.0));
const WAY = array(vec3f(52.0, 74.0, 12.0), vec3f(-44.0, 82.0, 8.0), vec3f(88.0, -26.0, 16.0), vec3f(-90.0, -18.0, 22.0), vec3f(15.0, -4.0, 3.0));
// Seconds from one burst to the next, and how long a puff lasts.
const EVERY = array(23.0, 31.0, 19.0, 27.0, 13.0);
// The five engines and four jets: where from, which way with how far as the length, how wide at first and at the end,
// and how long a puff takes.
const JET_FROM = array(vec3f(0.0, 54.0, 1046.0), vec3f(-45.0, 27.0, 1000.0), vec3f(45.0, 27.0, 1000.0), vec3f(-45.0, 81.0, 1000.0), vec3f(45.0, 81.0, 1000.0),
    vec3f(15.0, 66.0, -1008.0), vec3f(-15.0, 66.0, -1008.0), vec3f(14.0, 49.0, -1002.0), vec3f(-14.0, 49.0, -1002.0));
const JET_WAY = array(vec3f(0.0, 0.0, 330.0), vec3f(-8.0, -5.0, 170.0), vec3f(8.0, -5.0, 170.0), vec3f(-8.0, 5.0, 170.0), vec3f(8.0, 5.0, 170.0),
    vec3f(70.0, 16.0, -130.0), vec3f(-70.0, 16.0, -130.0), vec3f(74.0, -40.0, -110.0), vec3f(-74.0, -40.0, -110.0));
const LASTS: f32 = 6.5;
const BURST: f32 = 4.0;

struct Puff {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    // Below zero it is light and hides nothing.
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
    if vent >= 5u { return jet(v, vent - 5u, i); }
    let whole = floor((frame.time + f32(vent) * 7.3) / EVERY[vent]);
    let since = (frame.time + f32(vent) * 7.3) - whole * EVERY[vent];
    let age = (since - i / f32(PUFFS) * BURST) / LASTS;
    if age <= 0.0 || age >= 1.0 { return out; }
    let a = vec3f(hash12(vec2f(i, whole + 1.0)), hash12(vec2f(i, whole + 2.0)), hash12(vec2f(i, whole + 3.0))) - 0.5;
    let way = WAY[vent];
    let reach = length(way);
    let go = 1.0 - pow(1.0 - age, 2.4);
    let own = FROM[vent] + way * go * (0.8 + 0.4 * a.x) + a * reach * 0.42 * go;
    let wide = reach * (0.02 + 0.17 * go);
    let middle = put(&out, v, own, wide);
    out.thick = 0.34 * smoothstep(0.0, 0.08, age) * pow(1.0 - age, 1.6) * smoothstep(0.0, 1.0, length(middle) / (wide * 3.0));
    // Small crystals: brightest with the sun behind them.
    let mu = dot(normalize(middle), frame.sun_dir);
    out.light = frame.sun_illuminance * (0.055 + 0.14 * pow(saturate(0.5 + 0.5 * mu), 6.0)) * vec3f(0.95, 0.98, 1.0) + vec3f(0.05, 0.10, 0.18);
    out.seed = a.y * 40.0 + 20.0;
    return out;
}

// Turn a puff to the eye. Returns where it is.
fn put(out: ptr<function, Puff>, v: u32, own: vec3f, wide: f32) -> vec3f {
    let p = vec4f(own, 1.0);
    let middle = vec3f(dot(place.x, p), dot(place.y, p), dot(place.z, p));
    let clip = frame.view_proj * vec4f(middle, 1.0);
    if clip.w < 0.5 { return middle; }
    let corner = array(vec2f(-1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0))[v];
    // Pixels across, from the height of the picture and the field of view in the projection.
    let scale = length(vec3f(frame.view_proj[0].y, frame.view_proj[1].y, frame.view_proj[2].y));
    let tall = wide * scale;
    (*out).clip = clip + vec4f(corner * vec2f(tall * frame.size.y / frame.size.x, tall), 0.0, 0.0);
    (*out).uv = corner;
    return middle;
}

fn jet(v: u32, k: u32, i: f32) -> Puff {
    var out: Puff;
    out.clip = vec4f(2.0, 2.0, 2.0, 1.0);
    let drive = k < 5u;
    let hard = select(place.drive.y, place.drive.x, drive);
    if hard <= 0.0 { return out; }
    let lasts = select(1.6, 0.9, drive);
    let round = frame.time / lasts + i / f32(PUFFS);
    let age = fract(round);
    let a = vec3f(hash12(vec2f(i, floor(round) + 1.0)), hash12(vec2f(i, floor(round) + 2.0)), hash12(vec2f(i, floor(round) + 3.0))) - 0.5;
    let way = JET_WAY[k];
    let mouth = select(1.6, select(13.0, 25.0, k == 0u), drive);
    let grown = select(15.0, mouth * 1.25, drive);
    let go = select(1.0 - pow(1.0 - age, 1.8), age, drive);
    let own = JET_FROM[k] + way * go * (0.6 + 0.4 * hard) + a * mix(mouth, grown, go) * select(0.5, 0.2, drive);
    let wide = mix(mouth, grown, sqrt(go));
    let middle = put(&out, v, own, wide);
    out.seed = a.y * 40.0 + 20.0;
    let near = smoothstep(0.0, 1.0, length(middle) / (wide * 2.0));
    if drive {
        // It glows by itself, white at the mouth and blue as it thins out.
        out.thick = -0.085 * hard * smoothstep(0.0, 0.04, age) * pow(1.0 - age, 1.2) * near;
        out.light = mix(vec3f(17.0, 14.0, 15.0), vec3f(1.6, 4.4, 12.0), smoothstep(0.0, 0.5, age));
    } else {
        out.thick = 0.20 * hard * smoothstep(0.0, 0.06, age) * pow(1.0 - age, 1.5) * near;
        let mu = dot(normalize(middle), frame.sun_dir);
        out.light = frame.sun_illuminance * (0.06 + 0.14 * pow(saturate(0.5 + 0.5 * mu), 6.0)) * vec3f(0.95, 0.98, 1.0);
    }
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
    if in.thick < 0.0 { return vec4f(-in.light * in.thick * pow(1.0 - r, 1.5), 1.0); }
    let ragged = wisp(in.uv * 2.1 + in.seed) * 0.65 + wisp(in.uv * 5.3 + in.seed) * 0.35;
    let cover = in.thick * smoothstep(1.0, 0.1, r + (0.5 - ragged) * 0.7);
    return vec4f(in.light * cover, 1.0 - cover);
}
