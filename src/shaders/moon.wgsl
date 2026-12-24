// The moon's face: old bright highlands, slate lowlands, one vast ringed basin and
// craters down to the size of a pixel. Everything is a function of the point on the
// sphere, so it is the same moon from any distance.
//
//   moon_in_sky(dir, pixel)  rgb light before the air dims it, a how much of the pixel it covers

fn moon_hash(p: vec3f) -> vec3f {
    var q = fract(p * vec3f(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}

// Smooth noise around 0 and its slope.
fn moon_noise(p: vec3f) -> vec4f {
    let i = floor(p);
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let a = moon_hash(i).x;
    let b = moon_hash(i + vec3f(1.0, 0.0, 0.0)).x;
    let c = moon_hash(i + vec3f(0.0, 1.0, 0.0)).x;
    let d = moon_hash(i + vec3f(1.0, 1.0, 0.0)).x;
    let e = moon_hash(i + vec3f(0.0, 0.0, 1.0)).x;
    let g = moon_hash(i + vec3f(1.0, 0.0, 1.0)).x;
    let h = moon_hash(i + vec3f(0.0, 1.0, 1.0)).x;
    let k = moon_hash(i + vec3f(1.0, 1.0, 1.0)).x;
    let k1 = b - a;
    let k2 = c - a;
    let k3 = e - a;
    let k4 = a - b - c + d;
    let k5 = a - c - e + h;
    let k6 = a - b - e + g;
    let k7 = -a + b + c - d + e - g - h + k;
    let v = a + k1 * u.x + k2 * u.y + k3 * u.z + k4 * u.x * u.y + k5 * u.y * u.z + k6 * u.z * u.x + k7 * u.x * u.y * u.z;
    let slope = du * vec3f(
        k1 + k4 * u.y + k6 * u.z + k7 * u.y * u.z,
        k2 + k5 * u.z + k4 * u.x + k7 * u.z * u.x,
        k3 + k6 * u.x + k5 * u.y + k7 * u.x * u.y);
    return vec4f(slope * 2.0, v * 2.0 - 1.0);
}

struct MoonGround {
    // Slope of the ground in radii per radius.
    slope: vec3f,
    // Fresh material thrown out by young craters.
    fresh: f32,
};

// One size class of craters, at most one per cell. `depth` is depth over radius.
fn moon_craters(n: vec3f, cells: f32, chance: f32, depth: f32) -> MoonGround {
    let p = n * cells;
    let base = floor(p - 0.5);
    var out = MoonGround(vec3f(0.0), 0.0);
    for (var c = 0; c < 8; c++) {
        let cell = base + vec3f(vec3i(c & 1, (c >> 1) & 1, c >> 2));
        let spot = cell + 0.38 + 0.24 * moon_hash(cell + cells * 7.3);
        // Only cells the sphere passes through the middle of have a crater. Others would slide so far on their way to
        // the ground that the eight cells looked at here could miss them, and cut them off along a straight line.
        if abs(length(spot) - cells) > 0.35 { continue; }
        let s = moon_hash(cell.zxy + cells * 3.1 + 11.0);
        if s.x > chance { continue; }
        let centre = normalize(spot) * cells;
        let radius = mix(0.10, 0.30, s.y * s.y * s.y);
        let away = p - centre;
        let d = length(away) / radius;
        if d > 1.6 { continue; }
        // A bowl with a flat floor, a sharp rim, then a skirt.
        var fall = 0.0;
        if d < 1.0 {
            fall = 4.0 * depth * d * d * d;
        } else {
            fall = -1.4 * depth * exp(-(d - 1.0) * 5.0) * (1.0 - smoothstep(1.3, 1.6, d));
        }
        out.slope += away / max(d * radius, 1e-5) * fall;
        let young = step(0.86, s.z);
        if young > 0.0 {
            // Thrown out in streaks.
            let way = away / max(d * radius, 1e-5);
            let streak = 0.5 + 0.5 * sin(dot(way, vec3f(5.1, -3.7, 4.3)) + s.x * 40.0) * sin(dot(way, vec3f(-6.7, 5.9, 7.1)) + s.y * 50.0);
            out.fresh = max(out.fresh, 0.7 * exp(-d * mix(2.6, 0.9, streak)) * (1.0 - smoothstep(1.0, 1.6, d)));
        }
    }
    return out;
}

const MOON_BASIN: vec3f = vec3f(0.0, 0.0, 1.0);

// Two young craters whose bright dust shot out in long rays: middle and radius.
const MOON_STARS = array<vec4f, 2>(vec4f(0.02, 0.69, 0.72353, 0.022), vec4f(-0.5571, 0.7428, 0.3714, 0.011));

// The crater you fly over on the way down, OVERFLOWN in moon_ground.rs. Its rays are this many times shorter.
const MOON_NEAREST = vec4f(0.32861, 0.94168, 0.07245, 0.0089234);
const MOON_NEAREST_SHORT = 3.7;

fn moon_star(n: vec3f, star: vec4f, short: f32, size: f32) -> MoonGround {
    let away = n - star.xyz;
    let d = length(away) / star.w;
    // As if it were this far out, for the dust.
    let out_there = max(d - 1.0, 0.0) * short + min(d, 1.0);
    var out = MoonGround(vec3f(0.0), 0.0);
    if out_there > 26.0 { return out; }
    let fade = 1.0 - smoothstep(0.2, 0.7, size / star.w);
    var fall = 0.0;
    if d < 1.0 { fall = 4.0 * 0.085 * d * d * d; } else { fall = -1.4 * 0.085 * exp(-(d - 1.0) * 5.0); }
    let way = away / max(d * star.w, 1e-6);
    out.slope = way * fall * fade;
    // Streaks: narrow, broken, of different lengths.
    let streak = moon_noise(way * 7.0 + star.xyz * 40.0).w + 0.55 * moon_noise(way * 17.0 + star.zxy * 30.0).w;
    let broken = 0.75 + 0.5 * moon_noise(n * 60.0).w;
    let reach = exp(-out_there * mix(0.30, 0.085, smoothstep(0.0, 0.8, streak)));
    let ray = smoothstep(0.10, 0.75, streak) * reach * broken * smoothstep(0.9, 1.6, d);
    out.fresh = max(ray, 0.95 * exp(-max(d - 1.0, 0.0) * 1.5)) * (1.0 - smoothstep(16.0, 26.0, out_there));
    return out;
}

// Surface colour and slope at a point of the unit sphere. `size` is a pixel in radii.
struct MoonSkin { albedo: vec3f, slope: vec3f };
//
// The planet's view of the moon is drawn bolder than the ground in moon_ground.rs could be.
// `real` goes from 0 there to 1 where that ground takes over, with its heights and detail.
fn moon_skin(n: vec3f, pixel: f32, real: f32) -> MoonSkin {
    // The coarsest tiles hold detail down to this size.
    let size = max(pixel, 0.029 * real);
    let wide = moon_noise(n * 1.7 + 4.0);
    let mid = moon_noise(n * 4.1 + 9.0);
    let fine = moon_noise(n * 11.0 + 2.0);
    var slope = wide.xyz * 1.7 * mix(0.030, 0.0025, real) + mid.xyz * 4.1 * mix(0.014, 0.0018, real) + fine.xyz * 11.0 * mix(0.006, 0.0014, real);
    var low = smoothstep(0.02, 0.34, wide.w + 0.35 * mid.w + 0.12 * fine.w);

    // The basin: a dark floor inside three broken rings.
    let ragged = mid.w * 0.035 + fine.w * 0.012;
    let d = acos(clamp(dot(n, MOON_BASIN), -1.0, 1.0)) + ragged;
    let outward = normalize(MOON_BASIN * dot(n, MOON_BASIN) - n + vec3f(1e-5, 0.0, 0.0));
    var ring = 0.0;
    ring += (d - 0.27) * exp(-pow((d - 0.27) / 0.030, 2.0)) * 26.0;
    ring += (d - 0.41) * exp(-pow((d - 0.41) / 0.034, 2.0)) * 17.0;
    ring += (d - 0.60) * exp(-pow((d - 0.60) / 0.042, 2.0)) * 9.0;
    slope += outward * ring * (0.75 + 0.6 * mid.w) * mix(1.0, 0.4, real);
    low = max(low * smoothstep(0.42, 0.62, d), 1.0 - smoothstep(0.24, 0.29, d));
    low = max(low, 0.75 * (1.0 - smoothstep(0.0, 0.035, abs(d - 0.345))) * smoothstep(-0.2, 0.3, mid.w));

    // Lowland lava has buried most of the old craters.
    let rough = 1.0 - 0.72 * low;
    var fresh = 0.0;
    var cells = 5.0;
    var shallow = array(0.35, 0.45, 0.6, 0.8, 1.0);
    for (var i = 0; i < 8; i++) {
        let fade = 1.0 - smoothstep(0.2, 0.7, size * cells);
        if fade <= 0.0 { break; }
        let c = moon_craters(n, cells, 0.85, 0.17 * fade);
        // The widest craters are shallow for their size.
        slope += c.slope * rough * mix(1.0, shallow[min(i, 4)], real);
        fresh = max(fresh, c.fresh * fade);
        cells *= 1.7;
    }
    for (var i = 0; i < 3; i++) {
        var star = MoonGround(vec3f(0.0), 0.0);
        if i < 2 { star = moon_star(n, MOON_STARS[i], 1.0, size); } else { star = moon_star(n, MOON_NEAREST, MOON_NEAREST_SHORT, size); }
        slope += star.slope;
        fresh = max(fresh, star.fresh);
    }
    let grain = 1.0 + 0.10 * fine.w + 0.07 * mid.w;
    // Rust where the rings broke through.
    let rust = 0.55 * (1.0 - smoothstep(0.0, 0.06, abs(d - 0.43))) * smoothstep(-0.1, 0.5, fine.w + mid.w);
    let albedo = moon_albedo(low, rust, min(fresh, 0.8)) * mix(grain, 1.0, min(fresh, 0.8) * 0.75);
    return MoonSkin(albedo, slope);
}

fn moon_in_sky(dir: vec3f, pixel: f32) -> vec4f {
    let center = frame.moon.xyz * 1e-6;
    let radius = frame.moon.w * 1e-6;
    let dist = length(center);
    // From here on the real ground is drawn. Matches moon_ground.wgsl.
    if dist < 7.5 * radius { return vec4f(0.0); }
    let axis = center / dist;
    // Miss distance of the ray, in radii.
    let miss = length(cross(axis, dir)) * dist / radius;
    let size = pixel * dist / radius;
    let cover = (1.0 - smoothstep(1.0 - 0.7 * size, 1.0 + 0.5 * size, miss)) * step(0.0, dot(axis, dir));
    if cover <= 0.0 { return vec4f(0.0); }
    let m = min(miss, 0.9995);
    let hit = dir * (dot(center, dir) - radius * sqrt(1.0 - m * m)) - center;
    let n = normalize(hit);

    // The same face always looks at the planet, turned so the basin sits off to one side.
    let home = normalize(frame.planet_center - frame.moon.xyz);
    let east = normalize(cross(vec3f(0.0, 1.0, 0.0), home));
    let north = cross(home, east);
    let q = vec3f(dot(n, east), dot(n, north), dot(n, home));
    let a = vec3f(0.914, 0.0, -0.406);
    let c = normalize(vec3f(-0.20, -0.26, 0.945));
    let b = normalize(cross(c, a));
    let turned = vec3f(dot(q, normalize(cross(b, c))), dot(q, b), dot(q, c));
    let skin = moon_skin(turned, size, 1.0 - smoothstep(9.0, 16.0, dist / radius));

    let bump = normalize(cross(b, c)) * skin.slope.x + b * skin.slope.y + c * skin.slope.z;
    let tilt = east * bump.x + north * bump.y + home * bump.z;
    // Stretch the relief so mountains show from the planet.
    let relief = normalize(n - 1.6 * (tilt - n * dot(tilt, n)));
    let shade = moon_shade(frame.moon.xyz + n * frame.moon.w, relief, n, dot(skin.albedo, vec3f(0.3, 0.6, 0.1)));
    // Beside a sunlit planet eyes barely make out the dark part.
    let seen = 1.0 - 0.8 * smoothstep(10.0, 20.0, dist / radius);
    let color = skin.albedo * frame.sun_illuminance / 3.14159 * (moon_sunlight(relief, n, -dir) + shade * seen);
    return vec4f(color, cover);
}
