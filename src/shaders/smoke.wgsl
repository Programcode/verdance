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

// Degrees round from the side you land on, and metres long. The same as RIFTS in ember.rs.
const RIFTS = array(vec2f(39.0, 210e3), vec2f(84.0, 130e3), vec2f(133.0, 330e3), vec2f(188.0, 170e3), vec2f(237.0, 290e3), vec2f(298.0, 240e3));

// A sheet of the smoke that hangs in long banks over the rifts, blown over to one side: how much light it takes away where
// the ray passes it, and how much fire is under it there. `high` is metres above height 0.
fn bank_at(dir: vec3f, end: f32, high: f32) -> vec2f {
    let t = sphere(frame.ember.xyz, frame.ember.w + high, dir).x;
    if t <= 0.0 || t > end { return vec2f(0.0); }
    let lake = normalize(frame.fire.xyz - frame.ember.xyz);
    let n = normalize(dir * t - frame.ember.xyz);
    let from_lake = (n - lake) * frame.ember.w;
    let away = length(from_lake);
    if away > 340e3 { return vec2f(0.0); }
    let home = normalize(frame.planet_center - frame.ember.xyz);
    let onward = normalize(home - lake * dot(home, lake));
    let x = dot(from_lake, cross(onward, lake));
    let z = dot(from_lake, onward);
    var thick = 0.0;
    var under = 0.0;
    var at = vec2f(0.0);
    for (var i = 0; i < 6; i++) {
        let rift = RIFTS[i];
        let turn = vec2f(cos(radians(rift.x)), sin(radians(rift.x)));
        let out = x * turn.y - z * turn.x;
        if out < 8e3 || out > rift.y { continue; }
        let straight = x * turn.x + z * turn.y;
        if straight < -11e3 || straight > 20e3 { continue; }
        // As `rift_at` in ember.rs.
        let k = f32(i);
        let aside = 5200.0 * sin(out / 19e3 + 2.1 * k) + 2100.0 * sin(out / 7.1e3 + 3.7 * k) + 600.0 * sin(out / 2.3e3 + k);
        let open = 0.62 + 0.70 * sin(out / 11.3e3 + 1.3 * k) + 0.40 * sin(out / 4.7e3 + 2.9 * k);
        let left = 1.0 - out / rift.y;
        let d = straight + aside * smoothstep(0.0, 60e3, out);
        // Sharp on the side the wind comes from, and a long way out on the other.
        let lee = d / select(900.0, 3000.0 + high * 2.0, d > 0.0);
        let here = exp(-lee * lee) * saturate(0.35 + 0.8 * open) * sqrt(left) * smoothstep(8e3, 20e3, out);
        if here > thick {
            thick = here;
            under = exp(-abs(d) / 3800.0) * saturate(0.25 + 0.8 * open);
            at = vec2f(d, out);
        }
    }
    if thick < 0.01 { return vec2f(0.0); }
    let drift = vec3f(at.x / 2600.0 - frame.time * 0.004, at.y / 5200.0, high * 0.01);
    let billow = 0.55 * puff(drift) + 0.45 * puff(drift * vec3f(4.1, 5.2, 2.7) + 9.0);
    let dense = thick * smoothstep(0.34, 0.70, billow) * 0.55;
    return vec2f(1.0 - exp(-dense / max(abs(dot(dir, n)), 0.2)), under);
}

fn sunlit(p: vec3f, high: f32) -> f32 {
    let up = normalize(p - frame.ember.xyz);
    return smoothstep(-0.035, 0.03, dot(up, frame.sun_dir) + sqrt(2.0 * max(high, 0.0) / frame.ember.w));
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
    let sun = vec3f(1.0, 0.52, 0.22) * frame.sun_illuminance * 0.09 * forward;
    // Looking down through it the lake itself should show.
    let glow = ember_glow_color() * mix(1.1, 0.45, smoothstep(4e3, 25e3, length(frame.ember.xyz) - frame.ember.w));

    var light = vec3f(0.0);
    var through = 1.0;
    // The banks, from above. Lower down the haze takes over from them.
    let eye_up = length(frame.ember.xyz) - frame.ember.w;
    for (var i = 0; i < 2; i++) {
        let high = select(1500.0, 700.0, i == 1);
        let seen = smoothstep(high + 300.0, high + 4000.0, eye_up);
        if seen <= 0.0 { continue; }
        let bank = bank_at(dir, end, high);
        let lost = bank.x * seen;
        light += through * lost * ember_glow_color() * (1.5 * bank.y * bank.y + 0.03) * select(0.7, 1.0, i == 1);
        through *= 1.0 - lost;
    }
    // From inside, short steps near the eye. From above, short ones near the ground where it is thick.
    let high_eye = length(frame.ember.xyz) - frame.ember.w;
    let inside = high_eye < TOP;
    let steps = select(7.0, 9.0, inside);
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

    // From orbit it is the beacon you steer by, until the curve of the ground hides it.
    let beacon = smoothstep(4.0e4, 1.6e5, high_eye) * smoothstep(-0.05, 0.12, dot(normalize(frame.fire.xyz - frame.ember.xyz), -normalize(heart)));
    light += through * ember_glow_color() * beacon * (0.6 * exp(-off / (13000.0 + 0.008 * along)) + 0.10 * exp(-off / (50000.0 + 0.03 * along))) * step(0.0, along);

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
