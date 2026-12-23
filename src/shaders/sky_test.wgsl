// Compares the tables with a slow march through the same air. Only used by tests in sky.rs.
@group(1) @binding(4) var<storage, read> points: array<vec4f>;
@group(1) @binding(5) var<storage, read_write> answers: array<array<vec4f, 3>>;

@compute @workgroup_size(1)
fn ask(@builtin(global_invocation_id) id: vec3u) {
    let p = points[id.x];
    if p.w > 0.5 {
        answers[id.x][0] = vec4f(sun_transmittance(p.xyz), 0.0);
        return;
    }
    let air = air_along(p.xyz, 0.0);
    let end = length(p.xyz) * 1e-3;
    let dir = normalize(p.xyz);
    let ray = Ray(eye_km(), dot(dir, frame.eye_up), dot(frame.eye_up, frame.sun_dir), dot(dir, frame.sun_dir));
    let start = min(air_span(ray.h, ray.mu, false).start, end);
    var m = March(vec3f(0.0), vec3f(0.0), vec3f(1.0), vec2f(0.0));
    let n = 3000.0;
    for (var i = 0.0; i < n; i += 1.0) {
        advance(&m, ray, start + (end - start) * i / n, start + (end - start) * (i + 1.0) / n);
    }
    answers[id.x][0] = vec4f(air.through, 0.0);
    answers[id.x][1] = vec4f(air.light, 0.0);
    answers[id.x][2] = vec4f((spectral(m.main) + m.haze * haze_phase(ray.nu)) * frame.sun_illuminance, 0.0);
}
