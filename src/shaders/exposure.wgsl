// Picks an exposure the way an eye would: meters the middle of the brightness
// range, mostly around the centre, and drifts towards it over a second or two.

struct Meter {
    // Seconds since the last frame, 1 to jump straight to the answer.
    step: f32,
    snap: f32,
    bias: f32,
    pad: f32,
}

@group(1) @binding(0) var<uniform> meter: Meter;
@group(1) @binding(1) var source: texture_2d<f32>;
@group(1) @binding(2) var<storage, read_write> exposure: array<f32, 4>;

const BINS: i32 = 64;
const LOW: f32 = -12.0;
const HIGH: f32 = 8.0;

var<private> bins: array<f32, 64>;

@compute @workgroup_size(1)
fn cs() {
    let size = vec2i(textureDimensions(source));
    var total = 0.0;
    for (var y = 0; y < size.y; y++) {
        for (var x = 0; x < size.x; x++) {
            let c = textureLoad(source, vec2i(x, y), 0).rgb;
            let l = log2(max(dot(c, vec3f(0.2126, 0.7152, 0.0722)), 1e-6));
            // Black space tells the eye nothing.
            if l < -11.0 {
                continue;
            }
            let p = (vec2f(vec2i(x, y)) + 0.5) / vec2f(size) * 2.0 - 1.0;
            let w = 0.25 + exp(-1.5 * dot(p, p));
            bins[clamp(i32((l - LOW) / (HIGH - LOW) * f32(BINS)), 0, BINS - 1)] += w;
            total += w;
        }
    }
    // Average what lies between the darkest third and the brightest few percent.
    var seen = 0.0;
    var sum = 0.0;
    var weight = 0.0;
    for (var i = 0; i < BINS; i++) {
        let a = clamp(seen, total * 0.35, total * 0.94);
        seen += bins[i];
        let b = clamp(seen, total * 0.35, total * 0.94);
        sum += (b - a) * (LOW + (f32(i) + 0.5) / f32(BINS) * (HIGH - LOW));
        weight += b - a;
    }
    let level = select(0.0, sum / weight, weight > 0.0);
    // Dim places stay a little dim and bright places a little bright.
    let goal = clamp(-2.35 - 0.86 * level + meter.bias, -5.0, 6.0);
    var now = exposure[1];
    let rate = select(1.1, 2.2, goal < now);
    now = mix(now, goal, 1.0 - exp(-meter.step * rate));
    if meter.snap > 0.5 {
        now = goal;
    }
    exposure[0] = exp2(now);
    exposure[1] = now;
    exposure[2] = level;
}
