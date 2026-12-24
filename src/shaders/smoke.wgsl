// Smoke that lies over the burning world and stands in a column over its crown. No sky of its own: it only glows where
// fire or the low sun reaches it, and dims what is behind.
@group(1) @binding(0) var depth_tex: texture_depth_2d;

// Metres over which it thins by e, and how much light it takes per metre at height 0.
const THIN: f32 = 1150.0;
const DENSE: f32 = 2.2e-5;
const TOP: f32 = 11000.0;
const COLUMN_TOP: f32 = 15000.0;
const COLUMN_WIDE: f32 = 6500.0;

fn grain(pixel: vec2f) -> f32 {
    let p = pixel + 5.588238 * f32(frame.frame_index % 64u);
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

fn lattice(p: vec3f) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn puff(p: vec3f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2f(0.0, 1.0);
    return mix(
        mix(mix(lattice(i), lattice(i + e.yxx), u.x), mix(lattice(i + e.xyx), lattice(i + e.yyx), u.x), u.y),
        mix(mix(lattice(i + e.xxy), lattice(i + e.yxy), u.x), mix(lattice(i + e.xyy), lattice(i + e.yyy), u.x), u.y), u.z);
}

// Distances along a ray to a sphere, both 0 when it misses.
fn sphere(center: vec3f, radius: f32, dir: vec3f) -> vec2f {
    // In units of the radius, because squares of metres run out of digits.
    let c = center / radius;
    let b = dot(c, dir);
    let off = c - dir * b;
    let left = 1.0 - dot(off, off);
    if left <= 0.0 { return vec2f(0.0); }
    let half = sqrt(left);
    return max(vec2f(b - half, b + half), vec2f(0.0)) * radius;
}

// What the fire throws into smoke at a place `high` metres up.
fn firelit(p: vec3f, high: f32) -> f32 {
    let away = length(p - frame.fire.xyz);
    return 0.9 * exp(-max(away - frame.fire.w * 0.55, 0.0) / 9000.0) + 0.035 * exp(-high / 1200.0);
}

fn sunlit(p: vec3f, high: f32) -> f32 {
    let up = normalize(p - frame.ember.xyz);
    return smoothstep(-0.015, 0.015, dot(up, frame.sun_dir) + sqrt(2.0 * max(high, 0.0) / frame.ember.w));
}

@fragment
fn fs(in: Screen) -> @location(0) vec4f {
    let depth = textureLoad(depth_tex, vec2i(in.pos.xy), 0);
    let dir = view_ray(in.uv);
    var end = 1e12;
    if depth > 0.0 { end = length(position_at(in.uv, depth)); }
    let shell = sphere(frame.ember.xyz, frame.ember.w + TOP, dir);
    end = min(end, shell.y);
    let start = shell.x;
    if end <= start { return vec4f(0.0, 0.0, 0.0, 1.0); }
    let noise = grain(in.pos.xy);
    let mu = dot(dir, frame.sun_dir);
    let forward = 0.10 + 0.5 * pow(saturate(0.5 + 0.5 * mu), 10.0);
    let sun = vec3f(1.0, 0.52, 0.22) * frame.sun_illuminance * 0.05 * forward;
    let glow = ember_glow_color() * 1.1;

    var light = vec3f(0.0);
    var through = 1.0;
    // From inside, short steps near the eye. From above, short ones near the ground where it is thick.
    let high_eye = length(frame.ember.xyz) - frame.ember.w;
    let inside = high_eye < TOP;
    let steps = 9.0;
    var last = start;
    for (var i = 0.0; i < steps; i += 1.0) {
        let a = (i + 1.0) / steps;
        let next = start + (end - start) * select(1.0 - (1.0 - a) * (1.0 - a), a * a, inside);
        let p = dir * mix(last, next, noise);
        let high = max(length(p - frame.ember.xyz) - frame.ember.w, 0.0);
        let lost = 1.0 - exp(-DENSE * exp(-high / THIN) * (next - last));
        light += through * lost * (glow * firelit(p, high) + sun * sunlit(p, high));
        through *= 1.0 - lost;
        last = next;
    }

    // A halo in it around the throat, summed along the ray. What stands in front is black against it.
    let heart = frame.fire.xyz + normalize(frame.fire.xyz - frame.ember.xyz) * 1300.0;
    let along = dot(heart, dir);
    let off = sqrt(max(dot(heart, heart) - along * along, 0.0) + 4.0e5);
    let swept = (atan((end - along) / off) + atan(along / off)) / off;
    light += through * glow * swept * 85.0 * exp(-off / 5600.0);

    // The column. `q` is measured from the middle of the lake, along its own up.
    let up = normalize(frame.fire.xyz - frame.ember.xyz);
    let q = -frame.fire.xyz;
    let flat_dir = dir - up * dot(dir, up);
    let flat_q = q - up * dot(q, up);
    let a = max(dot(flat_dir, flat_dir), 1e-6);
    let b = dot(flat_dir, flat_q);
    let root = b * b - a * (dot(flat_q, flat_q) - COLUMN_WIDE * COLUMN_WIDE);
    if root > 0.0 {
        var t0 = max((-b - sqrt(root)) / a, 0.0);
        var t1 = min((-b + sqrt(root)) / a, end);
        let climb = dot(dir, up);
        let start_high = dot(q, up);
        // Between its foot and its top.
        let c0 = (500.0 - start_high) / select(climb, 1e-5, abs(climb) < 1e-5);
        let c1 = (COLUMN_TOP - start_high) / select(climb, 1e-5, abs(climb) < 1e-5);
        t0 = max(t0, min(c0, c1));
        t1 = min(t1, max(c0, c1));
        if t1 > t0 {
            let n = 14.0;
            let step = (t1 - t0) / n;
            for (var i = 0.0; i < n && through > 0.03; i += 1.0) {
                let p = q + dir * (t0 + step * (i + noise));
                let high = dot(p, up);
                // Leans with the wind as it climbs.
                let lean = normalize(cross(up, normalize(-frame.fire.xyz))) * pow(high / 9000.0, 1.3) * 4200.0;
                let off = p - up * high - lean;
                let wide = 420.0 + high * 0.15;
                let rising = p - up * frame.time * 38.0;
                let billow = 0.62 * puff(rising / 900.0) + 0.38 * puff(rising / 330.0 + 7.0);
                let edge = 1.0 - smoothstep(0.35, 1.0, length(off) / wide + (0.55 - billow) * 1.1);
                if edge <= 0.0 { continue; }
                let dense = edge * 1.15e-3 * exp(-(high - 500.0) / 5200.0) * smoothstep(500.0, 1100.0, high) * (1.0 - smoothstep(8500.0, COLUMN_TOP, high));
                let lost = 1.0 - exp(-dense * step);
                // Lit from the throat below, and high up by the last of the sun.
                let below = 2.4 * exp(-(high - 500.0) / 1150.0) + 0.16 * exp(-high / 5000.0);
                let last_sun = sunlit(p + frame.fire.xyz, high) * vec3f(1.0, 0.62, 0.36) * frame.sun_illuminance * 0.006;
                light += through * lost * (ember_glow_color() * below * (0.4 + 0.9 * billow) + last_sun * (0.5 + billow) + vec3f(0.004, 0.005, 0.008));
                through *= 1.0 - lost;
            }
        }
    }
    let fade = 1.0 - smoothstep(1.2e6, 2.3e6, high_eye);
    return vec4f(light * fade, mix(1.0, through, fade));
}

struct Spark {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) heat: f32,
};

@vertex
fn spark_vs(@builtin(vertex_index) v: u32, @builtin(instance_index) n: u32) -> Spark {
    let a = vec3f(hash12(vec2f(f32(n), 1.0)), hash12(vec2f(f32(n), 2.0)), hash12(vec2f(f32(n), 3.0)));
    let up = normalize(-frame.ember.xyz);
    let to_fire = normalize(frame.fire.xyz - up * dot(frame.fire.xyz, up));
    let room = 46.0;
    let t = frame.time;
    // They rise, and drift off the lake. The box wraps around the eye.
    let away = (up * (0.8 + 1.6 * a.y) - to_fire * (0.5 + a.z)) * t;
    let sway = 0.5 * sin(vec3f(1.7, 1.3, 1.1) * t * (0.4 + a.x) + a.zxy * 40.0);
    let p = (fract(a.yzx + (away - frame.eye_wrapped) / room) - 0.5) * room + sway;
    let far = length(p);
    let clip = frame.view_proj * vec4f(p, 1.0);
    let corner = array(vec2f(-1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(-1.0, 1.0), vec2f(1.0, -1.0), vec2f(1.0))[v];
    // Pixels, never thinner than one.
    let wide = max(0.035 * frame.size.y / max(clip.w, 0.1), 2.2);
    var out: Spark;
    out.uv = corner;
    out.clip = clip + vec4f(corner * wide / frame.size * clip.w, 0.0, 0.0);
    let blink = 0.35 + 0.65 * pow(0.5 + 0.5 * sin(t * (1.0 + 3.0 * a.z) + a.x * 60.0), 2.0);
    out.heat = blink * (1.0 - smoothstep(room * 0.3, room * 0.5, far)) * smoothstep(0.8, 2.0, far) * min(1.0, 0.035 * frame.size.y / max(clip.w, 0.1) + 0.35);
    if clip.w < 0.1 || out.heat < 0.003 { out.clip = vec4f(2.0, 2.0, 2.0, 1.0); }
    return out;
}

@fragment
fn spark_fs(in: Spark) -> @location(0) vec4f {
    if textureLoad(depth_tex, vec2i(in.clip.xy), 0) > in.clip.z { discard; }
    let r = dot(in.uv, in.uv);
    return vec4f(vec3f(1.0, 0.34, 0.06) * 9.0 * in.heat * exp(-3.0 * r) * step(r, 1.0), 1.0);
}
