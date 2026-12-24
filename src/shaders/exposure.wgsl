// Picks an exposure the way a photographer would: meters the lit part of the
// picture, mostly around the centre, and drifts towards it over a second or two.

struct Meter {
    // Seconds since the last frame, 1 to jump straight to the answer.
    step: f32,
    snap: f32,
    bias: f32,
    // 1 to hold steady for sunlight, as far out in space.
    sunlit: f32,
}

@group(1) @binding(0) var<uniform> meter: Meter;
@group(1) @binding(1) var source: texture_2d<f32>;
@group(1) @binding(2) var<storage, read_write> exposure: array<f32, 4>;

const BINS: i32 = 80;
const LOW: f32 = -17.0;
const HIGH: f32 = 8.0;

var<private> bins: array<f32, 80>;

@compute @workgroup_size(1)
fn cs() {
    // Once the sun is well down, eyes near the ground adapt to the dark. By day, at dawn
    // and from space, what is this dim stays black.
    let night = smoothstep(0.12, 0.25, -dot(frame.eye_up, frame.sun_dir))
        * (1.0 - smoothstep(12000.0, 40000.0, frame.eye_height));
    let black = mix(-11.0, -16.0, night);
    let size = vec2i(textureDimensions(source));
    var total = 0.0;
    for (var y = 0; y < size.y; y++) {
        for (var x = 0; x < size.x; x++) {
            let c = textureLoad(source, vec2i(x, y), 0).rgb;
            let l = log2(max(dot(c, vec3f(0.2126, 0.7152, 0.0722)), 1e-6));
            // Black space tells the eye nothing.
            if l < black {
                continue;
            }
            let p = (vec2f(vec2i(x, y)) + 0.5) / vec2f(size) * 2.0 - 1.0;
            let w = 0.25 + exp(-1.5 * dot(p, p));
            bins[clamp(i32((l - LOW) / (HIGH - LOW) * f32(BINS)), 0, BINS - 1)] += w;
            total += w;
        }
    }
    // Out in space, or above the air with little sunlit ground in view, only what the sun
    // lights counts, not the glow around it or the stars.
    let first_lit = i32((-4.0 - LOW) / (HIGH - LOW) * f32(BINS));
    var lit = 0.0;
    for (var i = first_lit; i < BINS; i++) { lit += bins[i]; }
    let empty = smoothstep(60000.0, 100000.0, frame.eye_height) * (1.0 - smoothstep(0.15, 0.35, lit / max(total, 1e-3)));
    let space = max(smoothstep(1.0e6, 4.0e6, frame.eye_height), meter.sunlit);
    let ignored = max(empty, space);
    if ignored > 0.0 {
        for (var i = 0; i < first_lit; i++) { bins[i] *= 1.0 - ignored; }
        total = mix(total, lit, ignored);
    }
    // Expose for the light: meter the brighter part of the picture and leave shade dark.
    // In the dark, look past the moon and glowing plants instead.
    let part = total * mix(vec2f(0.6, 0.97), vec2f(0.35, 0.8), night);
    var seen = 0.0;
    var sum = 0.0;
    var weight = 0.0;
    for (var i = 0; i < BINS; i++) {
        let a = clamp(seen, part.x, part.y);
        seen += bins[i];
        let b = clamp(seen, part.x, part.y);
        sum += (b - a) * (LOW + (f32(i) + 0.5) / f32(BINS) * (HIGH - LOW));
        weight += b - a;
    }
    // The darkest few percent: whatever light they have is mostly veil.
    var dark = LOW;
    seen = 0.0;
    for (var i = 0; i < BINS && seen < total * 0.03; i++) {
        seen += bins[i];
        dark = LOW + (f32(i) + 0.5) / f32(BINS) * (HIGH - LOW);
    }
    let level = select(0.0, sum / weight, weight > 0.0);
    // Dim places stay a little dim and bright places a little bright.
    var goal = clamp(-1.6 - 0.84 * level + meter.bias, -5.0, mix(6.0, 7.2, night));
    // Sunlight is the same everywhere in space. Hold steady, so grey dust stays grey and
    // the planet stays the brightest thing in the picture.
    goal = mix(goal, min(goal, -1.35), space);
    // Over the night of the burning world the few bright cracks would close the eye to everything else. Hold it open.
    let over_fire = length(frame.ember.xyz) - frame.ember.w;
    let aloft = smoothstep(2.0e3, 1.4e4, over_fire) * (1.0 - smoothstep(1.0e6, 3.0e6, over_fire));
    goal = mix(goal, -0.9, aloft * smoothstep(0.35, 0.0, -dot(normalize(frame.ember.xyz), frame.sun_dir)));
    var now = exposure[1];
    let rate = select(1.1, 2.2, goal < now);
    now = mix(now, goal, 1.0 - exp(-meter.step * rate));
    if meter.snap > 0.5 {
        now = goal;
    }
    exposure[0] = exp2(now);
    exposure[1] = now;
    // Takes some of the veil away, so every picture has true darks. Only some: when a shaded
    // crown fills the view, the darkest part is leaves and not haze.
    // Far from any air there is no veil, only faint light worth keeping.
    let veil = min(exp2(dark) * 0.06, 0.04 / exposure[0]) * (1.0 - space);
    exposure[2] = select(mix(exposure[2], veil, 1.0 - exp(-meter.step * 1.5)), veil, meter.snap > 0.5);
    exposure[3] = level;
}
