// Builds this frame's clouds from the few pixels traced now and last frame's result.

@group(2) @binding(0) var light_new: texture_2d<f32>;
@group(2) @binding(1) var distance_new: texture_2d<f32>;
@group(2) @binding(2) var history: texture_2d<f32>;
@group(2) @binding(3) var blend_out: texture_storage_2d<rgba16float, write>;

// A soft average around `at`, in traced pixels, that shows no grid.
fn softened(at: vec2f, last: vec2i) -> vec4f {
    let middle = floor(at + 0.5);
    let f = at - middle;
    let x = vec3f(0.5 * (0.5 - f.x) * (0.5 - f.x), 0.75 - f.x * f.x, 0.5 * (0.5 + f.x) * (0.5 + f.x));
    let y = vec3f(0.5 * (0.5 - f.y) * (0.5 - f.y), 0.75 - f.y * f.y, 0.5 * (0.5 + f.y) * (0.5 + f.y));
    var sum = vec4f(0.0);
    for (var i = 0; i < 9; i++) {
        let o = vec2i(i % 3, i / 3);
        sum += x[o.x] * y[o.y] * textureLoad(light_new, clamp(vec2i(middle) + o - 1, vec2i(0), last), 0);
    }
    return sum;
}

@compute @workgroup_size(8, 8, 1)
fn blend_frames(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(blend_out);
    if any(id.xy >= size) { return; }
    let traced = vec2i(textureDimensions(light_new));
    let pattern = i32(field.steps.w);
    let cell = vec2i(id.xy) / pattern;
    let fresh = all(vec2i(id.xy) % pattern == vec2i(field.pick.xy));

    // Where this pixel falls between traced ones.
    let at = (vec2f(id.xy) - field.pick.xy) / f32(pattern);
    let corner = vec2i(floor(at));
    let f = at - floor(at);
    var spread = vec4f(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2i(i & 1, i >> 1);
        let share = mix(1.0 - f.x, f.x, f32(o.x)) * mix(1.0 - f.y, f.y, f32(o.y));
        spread += share * textureLoad(light_new, clamp(corner + o, vec2i(0), traced - 1), 0);
    }
    let exact = textureLoad(light_new, min(cell, traced - 1), 0);
    var now = select(spread, exact, fresh);

    var alone = true;
    if field.pick.z > 0.5 {
        // Clear sky beside a cloud moves with the cloud, or its edge would break into steps.
        var away = 1e9;
        for (var i = 0; i < 9; i++) {
            let at = clamp(cell + vec2i(i % 3, i / 3) - 1, vec2i(0), traced - 1);
            away = min(away, textureLoad(distance_new, at, 0).r);
        }
        let uv = (vec2f(id.xy) + 0.5) * f32(field.steps.z) / frame.size;
        let before = frame.prev_view_proj * vec4f(view_ray(uv) * away + frame.eye_delta, 1.0);
        let ndc = before.xy / before.w;
        if before.w > 0.0 && all(abs(ndc) < vec2f(1.0)) {
            let there = (ndc * vec2f(0.5, -0.5) + 0.5) * frame.size / f32(field.steps.z) / vec2f(size);
            var old = textureSampleLevel(history, smooth_edge, there, 0.0);
            var mean = vec4f(0.0);
            var square = vec4f(0.0);
            for (var y = -1; y <= 1; y++) {
                for (var x = -1; x <= 1; x++) {
                    let s = textureLoad(light_new, clamp(cell + vec2i(x, y), vec2i(0), traced - 1), 0);
                    mean += s;
                    square += s * s;
                }
            }
            mean /= 9.0;
            let spread_by = sqrt(max(square / 9.0 - mean * mean, vec4f(0.0))) * 1.6 + 0.01;
            old = clamp(old, mean - spread_by, mean + spread_by);
            now = mix(old, now, select(0.06, select(0.3, 0.1, pattern == 1), fresh));
            alone = false;
        }
    }
    // Cloud that just came into view, at the edge of a turning picture, would stand there as blocks.
    if alone && pattern > 1 { now = softened(at, traced - 1); }
    if field.pick.z < 0.5 && pattern == 1 {
        // A lone frame has nothing to average with, so soften the grain inside clouds.
        var sum = vec4f(0.0);
        var thin = 0.0;
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let s = textureLoad(light_new, clamp(cell + vec2i(x, y), vec2i(0), traced - 1), 0);
                sum += s * f32((2 - abs(x)) * (2 - abs(y))) / 16.0;
                thin = max(thin, s.a);
            }
        }
        now = mix(sum, now, smoothstep(0.9, 1.0, thin));
    }
    textureStore(blend_out, vec2i(id.xy), now);
}
