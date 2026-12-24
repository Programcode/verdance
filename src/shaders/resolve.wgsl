// Temporal antialiasing. Each frame samples a slightly different point inside
// every pixel; this gathers them over time at the output resolution, which may be
// finer than the resolution the scene was drawn at.

struct Resolve {
    // Output size in pixels, then how many still frames are gathered (0 when live).
    size: vec2f,
    still: f32,
    // 1 when there is no usable history.
    reset: f32,
}

@group(1) @binding(0) var<uniform> resolve: Resolve;
@group(1) @binding(1) var hdr_tex: texture_2d<f32>;
@group(1) @binding(2) var depth_tex: texture_depth_2d;
@group(1) @binding(3) var history_tex: texture_2d<f32>;
@group(1) @binding(4) var linear_clamp: sampler;
@group(1) @binding(5) var<storage, read> exposure: array<f32, 4>;

fn to_ycocg(c: vec3f) -> vec3f {
    return vec3f(dot(c, vec3f(0.25, 0.5, 0.25)), dot(c, vec3f(0.5, 0.0, -0.5)), dot(c, vec3f(-0.25, 0.5, -0.25)));
}

fn from_ycocg(c: vec3f) -> vec3f {
    let t = c.x - c.z;
    return vec3f(t + c.y, c.x + c.z, t - c.y);
}

// Squeezes highlights so one bright leaf cannot flicker a whole neighbourhood.
fn squeeze(c: vec3f) -> vec3f {
    let e = max(c, vec3f(0.0)) * exposure[0];
    return e / (1.0 + max(e.r, max(e.g, e.b)));
}

fn unsqueeze(c: vec3f) -> vec3f {
    return c / max(1.0 - max(c.r, max(c.g, c.b)), 1e-4) / exposure[0];
}

// Sharp history lookup: a Catmull-Rom filter in five bilinear taps.
fn sample_history(uv: vec2f) -> vec3f {
    let size = resolve.size;
    let at = uv * size;
    let mid = floor(at - 0.5) + 0.5;
    let f = at - mid;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let p0 = (mid - 1.0) / size;
    let p3 = (mid + 2.0) / size;
    let p12 = (mid + w2 / w12) / size;
    var sum = textureSampleLevel(history_tex, linear_clamp, p12, 0.0).rgb * w12.x * w12.y;
    sum += textureSampleLevel(history_tex, linear_clamp, vec2f(p12.x, p0.y), 0.0).rgb * w12.x * w0.y;
    sum += textureSampleLevel(history_tex, linear_clamp, vec2f(p0.x, p12.y), 0.0).rgb * w0.x * w12.y;
    sum += textureSampleLevel(history_tex, linear_clamp, vec2f(p3.x, p12.y), 0.0).rgb * w3.x * w12.y;
    sum += textureSampleLevel(history_tex, linear_clamp, vec2f(p12.x, p3.y), 0.0).rgb * w12.x * w3.y;
    let total = w12.x * w12.y + w12.x * w0.y + w0.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return max(sum / total, vec3f(0.0));
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let shift = frame.jitter * vec2f(0.5, -0.5);
    // Where this output pixel falls in the drawn image, in drawn pixels.
    let at = (in.uv + shift) * frame.size;
    let middle = vec2i(floor(at));
    let limit = vec2i(frame.size) - 1;

    var sum = vec3f(0.0);
    var weight = 0.0;
    var nearest_weight = 0.0;
    var mean = vec3f(0.0);
    var square = vec3f(0.0);
    var front = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let pixel = clamp(middle + vec2i(x, y), vec2i(0), limit);
            let c = to_ycocg(squeeze(textureLoad(hdr_tex, pixel, 0).rgb));
            let away = vec2f(middle + vec2i(x, y)) + 0.5 - at;
            let w = exp(-2.3 * dot(away, away));
            sum += c * w;
            weight += w;
            nearest_weight = max(nearest_weight, w);
            mean += c;
            square += c * c;
            front = max(front, textureLoad(depth_tex, pixel, 0));
        }
    }
    let now = sum / weight;
    if resolve.reset > 0.5 {
        return vec4f(unsqueeze(from_ycocg(now)), 1.0);
    }

    if resolve.still > 0.5 {
        let past = squeeze(textureLoad(history_tex, vec2i(in.pos.xy), 0).rgb);
        // A narrower filter keeps stills crisp; samples near the pixel centre count most.
        let share = 1.0 / resolve.still;
        return vec4f(unsqueeze(mix(past, from_ycocg(now), share)), 1.0);
    }

    // Follow the point under this pixel back to where it was last frame.
    let ndc = (in.uv + shift) * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let far = frame.inv_view_proj * vec4f(ndc, max(front, 1e-9), 1.0);
    let here = far.xyz / far.w;
    var before = frame.prev_view_proj * vec4f(here + frame.eye_delta, 1.0);
    if length(here) < frame.near.x { before = frame.prev_near * vec4f(here, 1.0); }
    let past_uv = before.xy / before.w * vec2f(0.5, -0.5) + 0.5;
    if before.w <= 0.0 || any(past_uv < vec2f(0.0)) || any(past_uv > vec2f(1.0)) {
        return vec4f(unsqueeze(from_ycocg(now)), 1.0);
    }
    mean /= 9.0;
    let spread = sqrt(max(square / 9.0 - mean * mean, vec3f(0.0))) * 1.25 + 0.002;
    let past = to_ycocg(squeeze(sample_history(past_uv)));
    let offset = past - mean;
    let ratio = abs(offset / spread);
    let over = max(ratio.x, max(ratio.y, ratio.z));
    let kept = select(past, mean + offset / over, over > 1.0);
    let moved = length((past_uv - in.uv) * resolve.size);
    let share = mix(0.07, 0.14, saturate(moved * 0.05)) * clamp(nearest_weight * 1.3, 0.25, 1.0);
    return vec4f(unsqueeze(from_ycocg(mix(kept, now, share))), 1.0);
}
