struct Vertex {
    @location(0) pos_wet: vec4f,
    @location(1) coarse: vec3f,
    @location(2) grid: vec2u,
    // Metres of still sea over the ground, here and on the parent.
    @location(3) depth: vec2f,
};

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) wet: f32,
    @location(2) place: vec2f,
    @location(3) @interpolate(flat) face: u32,
    @location(4) whole: vec2f,
    // Fades out where the ground takes over drawing the river.
    @location(5) shown: f32,
    // Metres of still sea over the ground, negative ashore, thousands on rivers.
    @location(6) depth: f32,
};

@vertex
fn vs(v: Vertex, tile: Tile) -> Out {
    let p = place(tile, v.pos_wet.xyz, v.coarse);
    var out: Out;
    out.wet = v.pos_wet.w;
    out.place = tile.corner_range.xy + vec2f(v.grid) / QUADS * tile.offset_size.w;
    out.depth = mix(v.depth.x, v.depth.y, p.morph);
    var pos = p.pos;
    let dist = length(pos);
    // Never higher up the land than waves reach, and not where they are too far away to see.
    if out.depth < SURF_DEEP && out.depth > -1.8 && dist < SURF_FAR {
        let sea = surf(out.depth, out.place);
        // Further out it is only shaded, and ashore it keeps clear of the ground by more than a rounding error.
        let lift = select(sea.level * (1.0 - smoothstep(0.4 * SURF_FAR, 0.8 * SURF_FAR, dist)), sea.level + 0.0004 * dist * step(-4.0, sea.inside), out.depth < 0.0);
        pos += up_at(pos) * lift;
    }
    if out.depth < 1000.0 && out.depth > SURF_DEEP && dist < ROLLER_FAR {
        let reef = shelf_at(pos);
        if reef.inside > -200.0 && reef.inside < 700.0 {
            pos += up_at(pos) * roller(reef).lift * (1.0 - smoothstep(0.6 * ROLLER_FAR, ROLLER_FAR, dist));
        }
    }
    out.clip = frame.view_proj * vec4f(pos, 1.0);
    out.pos = pos;
    out.face = tile_face(tile.ids);
    out.whole = (vec2f(tile.ids.zw) + vec2f(v.grid) / QUADS) * tile.offset_size.w;
    let first = select(RIVER_LEVEL, PUDDLE_LEVEL, v.pos_wet.w > 1.5);
    out.shown = 1.0 - p.morph * f32(tile_level(tile.ids) == first);
    return out;
}

@group(2) @binding(0) var scene_color: texture_2d<f32>;
@group(2) @binding(1) var scene_depth: texture_depth_2d;
@group(2) @binding(2) var ripples: texture_2d<f32>;
@group(2) @binding(3) var ripple_sampler: sampler;
@group(2) @binding(4) var scene_sampler: sampler;
@group(2) @binding(5) var ground_color: texture_2d_array<f32>;

const SNOW: i32 = 5;
const AFLOAT: i32 = 9;

// What is lost per metre of water, and what the water itself scatters back.
const SEA_LOSS: vec3f = vec3f(0.34, 0.075, 0.045);
const SEA_BACK: vec3f = vec3f(0.0025, 0.011, 0.018);
const RIVER_LOSS: vec3f = vec3f(0.85, 0.48, 0.60);
const RIVER_BACK: vec3f = vec3f(0.0035, 0.0100, 0.0070);

// Deeper than this, waves do not feel the ground.
const SURF_DEEP: f32 = 30.0;
// Metres from which they are only shaded, not raised.
const SURF_FAR: f32 = 2200.0;
// The same for those on the reef, which are higher and longer.
const ROLLER_FAR: f32 = 4000.0;

struct Waves {
    slope: vec2f,
    // Spread of the slopes too small to draw.
    hidden: f32,
};

fn waves(p: vec2f, dx: vec2f, dy: vec2f, sea: f32, wind: f32) -> Waves {
    // Metres per repeat and steepness of each layer, then how it drifts.
    var sizes = array(vec2f(4.0, 0.10), vec2f(16.0, 0.09), vec2f(64.0, 0.075), vec2f(512.0, 0.055));
    var drift = array(vec2f(0.31, 0.17), vec2f(-0.62, 0.48), vec2f(1.4, -1.1), vec2f(-3.0, -4.2));
    let footprint = max(length(dx), length(dy));
    var out = Waves(vec2f(0.0), 0.0);
    for (var i = 0; i < 4; i++) {
        let k = 1.0 / sizes[i].x;
        // Rivers and ponds lie calmer than open sea.
        let steep = sizes[i].y * mix(select(0.09, 0.0, i > 1), wind, sea);
        let uv = (p + drift[i] * frame.time) * k;
        let s = textureSampleGrad(ripples, ripple_sampler, uv, dx * k, dy * k).xy * 2.0 - 1.0;
        let gone = smoothstep(sizes[i].x * 0.01, sizes[i].x * 0.12, footprint);
        // Gone before the repeats of the pattern become small enough to notice.
        out.slope += s * steep * 2.5 * (1.0 - gone);
        out.hidden += steep * steep * gone;
    }
    return out;
}

struct Mirror { color: vec3f, found: f32 };

// Look for the reflection among what is already on screen.
fn mirror(pos: vec3f, dir: vec3f, noise: f32) -> Mirror {
    var reach = max(length(pos) * 0.03, 0.15);
    var p = pos + dir * reach * (0.3 + 0.7 * noise);
    var before = pos;
    // Laptops take fewer, longer steps.
    let quick = shadow.params.y < 10.0;
    let steps = select(28, 18, quick);
    let growth = select(1.3, 1.5, quick);
    for (var i = 0; i < steps; i++) {
        let clip = frame.view_proj * vec4f(p, 1.0);
        if clip.w <= 0.05 {
            break;
        }
        let uv = clip.xy / clip.w * vec2f(0.5, -0.5) + 0.5;
        if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) {
            break;
        }
        let depth = textureLoad(scene_depth, vec2i(uv * frame.size), 0);
        if depth > clip.z / clip.w {
            let behind = length(p) - length(position_at(uv, depth));
            if behind < reach * 2.5 {
                // Close in on where the ray went under.
                var a = before;
                var b = p;
                for (var j = 0; j < 5; j++) {
                    let mid = (a + b) * 0.5;
                    let c = frame.view_proj * vec4f(mid, 1.0);
                    let at = c.xy / c.w * vec2f(0.5, -0.5) + 0.5;
                    if textureLoad(scene_depth, vec2i(at * frame.size), 0) > c.z / c.w { b = mid; } else { a = mid; }
                }
                let c = frame.view_proj * vec4f(b, 1.0);
                let at = c.xy / c.w * vec2f(0.5, -0.5) + 0.5;
                let edge = smoothstep(0.0, 0.10, min(min(at.x, 1.0 - at.x), min(at.y, 1.0 - at.y)));
                return Mirror(textureSampleLevel(scene_color, scene_sampler, at, 0.0).rgb, edge);
            }
        }
        before = p;
        reach *= growth;
        p += dir * reach;
    }
    return Mirror(vec3f(0.0), 0.0);
}

// White water, and light coming through the back of a wave.
fn whiten(color: vec3f, in: Out, shore: Surf, fall: vec2f, thick: f32, dx: vec2f, dy: vec2f, sunlight: vec3f, sky: vec3f, v: vec3f, n: vec3f) -> vec3f {
    let e = shore.since;
    let seaward = fall / max(length(fall), 1e-5);
    // Foam rides on its wave.
    let at = in.place + seaward * e * surf_pace(shore.off) * 0.8;
    let k = vec3f(1.0 / 3.1, 1.0 / 11.0, 1.0 / 0.83);
    let bubbles = textureSampleGrad(ground_color, ripple_sampler, at.yx * k.z, SNOW, dx.yx * k.z, dy.yx * k.z).a;
    let fine = textureSampleGrad(ground_color, ripple_sampler, at * k.x, SNOW, dx * k.x, dy * k.x).a;
    let wide = textureSampleGrad(ground_color, ripple_sampler, (at.yx + 5.0) * k.y, SNOW, dx.yx * k.y, dy.yx * k.y).a;
    let lace = fine * 0.42 + wide * 0.36 + bubbles * 0.22;
    // Solid on the face, torn into streaks behind it.
    // Foam tumbles down from the crest and leaves the foot of the wave dark.
    let face = smoothstep(-0.42 + 0.30 * lace, -0.10 + 0.10 * lace, e) * (1.0 - smoothstep(0.10, 1.1, e));
    let trail = select(0.0, exp(-e * 0.55), e > 0.0) + 0.16;
    var foam = shore.broken * max(face * smoothstep(0.24, 0.42, lace + 0.10 * face), smoothstep(0.66 - 0.36 * trail, 0.84 - 0.36 * trail, lace) * 0.85);
    // The tongue of water on the sand carries its foam at the tip and leaves the rest in a net.
    let tip = 1.0 - smoothstep(0.05, 0.25 + 1.1 * wide + 0.5 * fine, shore.inside);
    let net = smoothstep(0.50, 0.66, lace) * (1.0 - smoothstep(3.0, 14.0, shore.inside)) * 0.7;
    let ashore = 1.0 - smoothstep(-2.0, 5.0, shore.off);
    foam = max(foam, ashore * max(tip * smoothstep(0.34, 0.52, lace + 0.08), net));
    // Round rocks the sea never rests.
    let ring = (1.0 - smoothstep(0.2, 1.8 + 0.8 * shore.tall, thick)) * smoothstep(0.35, 0.9, in.depth);
    foam = max(foam, ring * smoothstep(0.40, 0.58, lace + 0.10 * sin(frame.time * 0.9 + shore.off)));
    // Thin crests glow when the sun stands behind them.
    let through = pow(saturate(dot(-v, frame.sun_dir) * 0.6 + 0.4), 3.0) * smoothstep(0.25, 0.7, shore.tall) * smoothstep(-0.9, -0.1, e) * (1.0 - smoothstep(0.1, 1.2, e));
    let glow = vec3f(0.05, 0.20, 0.15) * sunlight * through * 0.35;
    // A heap of bubbles: bright where it stands up, and see-through where it thins.
    let heap = 0.42 + 0.75 * smoothstep(0.30, 0.68, bubbles * 0.6 + fine * 0.4);
    let lit = sunlight * (saturate(dot(n, frame.sun_dir)) * 0.85 + 0.14) + sky;
    return mix(color + glow, vec3f(0.86, 0.89, 0.90) * heap / PI * lit, saturate(foam) * mix(0.72, 1.0, smoothstep(0.35, 0.6, lace)));
}

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let dx = dpdx(in.place);
    let dy = dpdy(in.place);
    if in.wet < 0.02 {
        discard;
    }
    // Which way the ground falls under the sea.
    let depth_x = dpdx(in.depth);
    let depth_y = dpdy(in.depth);
    let pos_x = dpdx(in.pos);
    let pos_y = dpdy(in.pos);
    let puddle = saturate(in.wet - 1.0);
    let dist = length(in.pos);
    let surfing = in.depth < SURF_DEEP && dist < 6000.0;
    var shore: Surf;
    if surfing {
        shore = surf(in.depth, in.place);
        if in.depth < 0.0 && dist < SURF_FAR && shore.inside <= 0.0 {
            discard;
        }
    }
    let v = -in.pos / dist;
    let up = up_at(in.pos);
    let altitude = length(in.pos - frame.planet_center) - frame.planet_radius;
    // Seen from hundreds of kilometres up, the mesh is so coarse that its flat squares dip metres below the round sea
    // and only their corners would count as sea.
    let dip = 8.0e-11 * dist * dist;
    let sea = max((1.0 - smoothstep(1.5, 4.0, abs(altitude) - dip)) * (1.0 - puddle), f32(surfing));

    let eu = normalize(face_u(in.face) - up * dot(face_u(in.face), up));
    let ev = normalize(face_v(in.face) - up * dot(face_v(in.face), up));
    let wind = 0.55 + 0.9 * country(in.whole, max(length(dx), length(dy)));
    var w = waves(in.place, dx, dy, sea, wind);
    w.slope *= 1.0 - 0.8 * puddle;
    w.hidden *= 1.0 - 0.95 * puddle;
    var fall = vec2f(0.0);
    if surfing {
        let area = dx.x * dy.y - dx.y * dy.x;
        fall = vec2f(depth_x * dy.y - depth_y * dx.y, depth_y * dx.x - depth_x * dy.x) / select(area, 1e-9, abs(area) < 1e-9);
        // Slope of the wave itself, never finer than a pixel.
        let step = max(0.02, 0.7 * max(abs(depth_x), abs(depth_y)));
        let rise = (surf(in.depth + step, in.place).level - shore.level) / step;
        // Over broken rock there is no telling which way a wave leans.
        let steep = fall * rise * (1.0 - smoothstep(0.16, 0.5, length(fall)));
        // The bay is sheltered: small waves are smaller here, and gone where the water is only a film.
        w.slope = w.slope * mix(0.12, 0.75, smoothstep(0.0, 60.0, shore.off)) + steep * min(1.0, 0.9 / max(length(steep), 1e-3)) * (1.0 - smoothstep(2500.0, 6000.0, dist));
        w.hidden = w.hidden * mix(0.1, 1.0, smoothstep(0.0, 40.0, shore.off));
    }
    let reef = shelf_at(in.pos);
    let blur = max(length(dx), length(dy));
    let on_edge = reef.own * sea > 0.0 && reef.inside > -200.0 && reef.inside < 700.0;
    var swell: Roller;
    if on_edge {
        swell = roller(reef);
        // The lie of a breaker, seen until it is finer than a pixel.
        let across = abs(dot(pos_x, SHELF_EAST)) + abs(dot(pos_y, SHELF_EAST));
        let step = max(1.5, across);
        var ahead = reef;
        ahead.inside += step;
        let rise = clamp((roller(ahead).lift - swell.lift) / step, -0.8, 0.8) * (1.0 - smoothstep(8.0, 25.0, across));
        let turn = (shelf_edge(reef.at.y + 20.0) - shelf_edge(reef.at.y - 20.0)) / 40.0;
        let climb = (SHELF_EAST - SHELF_NORTH * turn) * 0.86 * rise;
        w.slope += vec2f(dot(climb, eu), dot(climb, ev));
    }
    let n = normalize(up - (eu * w.slope.x + ev * w.slope.y));

    // What lies under the surface, seen through it.
    let screen = in.clip.xy / frame.size;
    let bed = position_at(screen, max(textureLoad(scene_depth, vec2i(in.clip.xy), 0), 1e-12));
    let thick = clamp(length(bed) - dist, 0.0, 5000.0);
    let bend = (n - up) * min(thick, 3.0) * 0.35;
    let shifted = frame.view_proj * vec4f(in.pos + bend, 1.0);
    var through = clamp(shifted.xy / shifted.w * vec2f(0.5, -0.5) + 0.5, vec2f(0.001), vec2f(0.999));
    var below = textureLoad(scene_depth, vec2i(through * frame.size), 0);
    if below > in.clip.z {
        // Something in front of the water: don't smear it over the surface.
        through = screen;
        below = textureLoad(scene_depth, vec2i(in.clip.xy), 0);
    }
    var path = clamp(length(position_at(through, max(below, 1e-12))) - dist, 0.0, 5000.0);
    var shallow = 0.0;
    if surfing {
        // Light bends as it enters, so however flat you look the way down to the sand stays short.
        shallow = 1.0 - smoothstep(60.0, 420.0, shore.off);
        let nv = max(dot(up, v), 0.0);
        path = min(path, max(in.depth + shore.level, 0.0) / sqrt(1.0 - (1.0 - nv * nv) / 1.77) * 1.15);
    }

    if reef.own * sea > 0.0 && dist < 1000.0 {
        let nv = max(dot(up, v), 0.0);
        path = min(path, mix(path, reef.depth * 0.75 / sqrt(1.0 - (1.0 - nv * nv) / 1.77), reef.own * (1.0 - reef.bowl)));
    }

    let sunlight = frame.sun_illuminance * warm_sun() * sun_transmittance(in.pos) * shadow_at(in.pos, up) * cloud_shadow(in.pos);
    let sky = sky_irradiance(in.pos, up);
    let loss = mix(RIVER_LOSS, SEA_LOSS, sea);
    let high = 1.0 - 0.35 * smoothstep(13.7, 16.0, log(max(frame.eye_height, 1.0)));
    // Stirred-up sand turns the shallows pale green.
    let back = mix(mix(RIVER_BACK, SEA_BACK, sea), vec3f(0.010, 0.058, 0.060), shallow * 0.8) * high;
    let down = max(dot(up, frame.sun_dir), 0.0);
    // Light crosses the water on the way in as well as out.
    // Clear at the edge, where you see the bed, then quickly deep.
    let left = exp(-loss * path * mix(1.4, 0.55, (1.0 - sea) * (1.0 - smoothstep(0.15, 1.6, thick))));
    let ground = textureSampleLevel(scene_color, scene_sampler, through, 0.0).rgb;
    var body = ground * left + back * (sunlight * down + sky) * (1.0 - left);
    if reef.own * sea > 0.0 {
        // Sand and coral heads under clear water. Close by, the real sea floor shows, and by the beach from further away.
        let far = reef.own * sea * mix(mix(0.6, 1.0, smoothstep(60.0, 700.0, dist)), smoothstep(3500.0, 12000.0, dist), reef.bowl);
        let big = mix(wide_noise(in.whole, 640.0), 0.5, smoothstep(200.0, 500.0, blur));
        let mid = mix(wide_noise(in.whole, 170.0), 0.5, smoothstep(50.0, 130.0, blur));
        // Seen through ripples the bed sways.
        let at = in.place + w.slope * 6.0;
        let small = 0.5 * textureSampleGrad(ground_color, ripple_sampler, at / 64.0, SNOW, dx / 64.0, dy / 64.0).a
            + 0.5 * textureSampleGrad(ground_color, ripple_sampler, vec2f(at.x + at.y, at.y - at.x) / 256.0, SNOW, (dx + vec2f(dx.y, -dx.x)) / 256.0, (dy + vec2f(dy.y, -dy.x)) / 256.0).a;
        let heads = smoothstep(0.47, 0.68, 0.45 * big + 0.27 * mid + 0.28 * mix(small, 0.5, smoothstep(0.8, 3.0, blur)));
        var sand = mix(vec3f(0.56, 0.53, 0.44) * (1.0 + 0.5 * smoothstep(60000.0, 250000.0, dist)), vec3f(0.12, 0.15, 0.10), heads * 0.75 * smoothstep(100.0, 500.0, reef.inside));
        // The edge itself is living rock, brown with weed.
        let ridge = smoothstep(-60.0, 10.0, reef.inside) * (1.0 - smoothstep(120.0, 330.0, reef.inside + 60.0 * (small - 0.5)));
        sand = mix(sand, vec3f(0.20, 0.19, 0.12) * (0.7 + 0.6 * small), 0.75 * ridge);
        let clear = exp(-SEA_LOSS * reef.depth * 1.5);
        let deep = 1.0 - exp(-0.06 * reef.depth);
        body = mix(body, (sand / PI * clear + mix(vec3f(0.004, 0.026, 0.032), SEA_BACK, deep) * (1.0 - clear)) * (sunlight * down + sky), far);
    }

    let nv = max(dot(n, v), 0.02);
    let rough2 = 0.0008 + w.hidden;
    // Rough water never quite reaches a mirror at the horizon.
    let fresnel = 0.02 + 0.98 * pow(1.0 - nv, 5.0) / (1.0 + 12.0 * sqrt(rough2));
    var dir = reflect(-v, n);
    dir = normalize(dir + up * max(0.02 - dot(dir, up), 0.0));
    let air = sky_air(dir);
    let moon = moon_in_sky(dir, 0.002 + 0.5 * sqrt(rough2) * sea);
    var reflected = air.light + moon.rgb * moon.a * air.through;
    if sea < 0.5 {
        // Off the screen, a low ray most likely meets dark trees.
        let trees = (1.0 - smoothstep(0.12, 0.42, dot(dir, up))) * (1.0 - sea);
        reflected = mix(reflected, sky * vec3f(0.018, 0.030, 0.014), trees);
    }
    if dist < 20000.0 && sqrt(rough2) < 0.09 {
        let found = mirror(in.pos, dir, hash12(in.clip.xy + f32(frame.frame_index % 16u) * 7.0));
        reflected = mix(reflected, found.color, found.found);
    }

    // The sun broken up by waves: a point nearby, a wide glint from orbit.
    let h = normalize(v + frame.sun_dir);
    // Never zero: where a wave leans far away from it, that would flash instead of staying dark.
    let nh = max(dot(n, h), 0.01);
    let tan2 = (1.0 - nh * nh) / (nh * nh);
    let spread = 2.0 * rough2;
    let glint = exp(-tan2 / spread) / (3.14159 * spread * pow(nh, 4.0));
    let facing = 0.02 + 0.98 * pow(1.0 - max(dot(v, h), 0.0), 5.0);
    let sun = sunlight * min(glint * facing * 0.25 / max(nv, 0.15), 400.0) * step(0.0, dot(up, frame.sun_dir));

    var color = mix(body, reflected, fresnel) + sun;
    if surfing && shore.off < 420.0 {
        color = whiten(color, in, shore, fall, thick, dx, dy, sunlight, sky, v, n);
    }
    if reef.own * sea > 0.0 {
        // White where the swell of the reef has broken: thick on the front of each breaker, in torn streaks behind it.
        // Far away what it covers stays a good part of a pixel wide.
        let along = reef.at.y;
        let across = abs(dot(pos_x, SHELF_EAST)) + abs(dot(pos_y, SHELF_EAST));
        let wide = max(1.0, across / 160.0);
        let i = reef.inside - 20.0;
        let band = smoothstep(-40.0 * wide, 15.0, i) * exp(-max(i, 0.0) / (110.0 * wide)) * pow(wide, -0.4) * (1.0 - reef.gap);
        let k = vec2f(1.0 / 9.0, 1.0 / 37.0);
        let lace = 0.5 * textureSampleGrad(ground_color, ripple_sampler, in.place * k.x, SNOW, dx * k.x, dy * k.x).a
            + 0.5 * textureSampleGrad(ground_color, ripple_sampler, in.place.yx * k.y, SNOW, dx.yx * k.y, dy.yx * k.y).a;
        // Sets come in here and there along the reef, so the line is never whole.
        let sets = 0.5 + 0.5 * sin(along / 210.0 + 1.3 * sin(along / 87.0 + frame.time * 0.11) - frame.time * 0.23);
        var covered = band * mix(0.35 + 0.75 * sets, 0.75, smoothstep(150.0, 400.0, blur));
        if on_edge {
            let front = smoothstep(0.62, 0.84, swell.phase) * (1.0 - smoothstep(0.96, 1.0, swell.phase));
            let trail = 0.62 * exp(-2.4 * (1.0 - swell.phase)) + 0.34 * exp(-4.0 * swell.phase);
            let near = saturate(swell.here * 1.5) * swell.broken * max(0.74 * front, trail);
            covered = mix(near, covered, smoothstep(9.0, 28.0, across));
        }
        let foam = mix(smoothstep(0.80 - 0.80 * covered, 0.95 - 0.70 * covered, lace), covered, smoothstep(5.0, 20.0, across));
        // A heap of bubbles, lit where it faces the sun and grey in its hollows.
        let heap = mix(0.45 + 0.95 * smoothstep(0.30, 0.72, lace), 1.0, smoothstep(5.0, 20.0, across));
        let facing_sun = mix(saturate(dot(n, frame.sun_dir)) * 0.85 + 0.10, down, smoothstep(8.0, 25.0, across));
        color = mix(color, vec3f(0.80, 0.83, 0.84) * heap / PI * (sunlight * facing_sun + sky), saturate(foam) * reef.own * sea);
    }
    // Leaves drift on still water, thickest by the bank.
    let near = 1.0 - smoothstep(60.0, 160.0, dist);
    // No trees stand by the lakes high in the mountains.
    let shed = 1.0 - smoothstep(2900.0, 3300.0, frame.eye_height);
    if near > 0.0 && sea < 0.5 {
        let k = 0.25;
        let slide = vec2f(0.013, 0.021) * frame.time * (1.0 - puddle);
        let at = in.place + w.slope * 0.05;
        let leaf = textureSampleGrad(ground_color, ripple_sampler, (at + slide) * k, AFLOAT, dx * k, dy * k);
        let drift = textureSampleGrad(ground_color, ripple_sampler, (in.place + slide) / 32.0, SNOW, dx / 32.0, dy / 32.0).a;
        let gather = 1.0 - smoothstep(0.40, 0.62, drift + smoothstep(0.1, 2.2, thick) * 0.16);
        let lies = smoothstep(0.35, 0.65, leaf.a) * gather * near * shed;
        let lit = leaf.rgb / PI * (sunlight * (down + 0.15) + sky);
        color = mix(color, lit + sky_radiance(reflect(-v, up)) * 0.04, lies);
    }
    if near > 0.0 && sea < 0.5 {
        // A thin film of foam and pollen gathers where the water ends.
        let k = 1.0 / 1.1;
        let slide = vec2f(0.013, 0.021) * frame.time * (1.0 - puddle);
        let lace = textureSampleGrad(ground_color, ripple_sampler, (in.place + slide * 0.4) * k, SNOW, dx * k, dy * k).a;
        // By depth, not by how far you look through it: a line along the shore, not a sheet over the flats.
        let deep = thick * max(dot(v, up), 0.03);
        let foam = smoothstep(0.002, 0.008, deep) * (1.0 - smoothstep(0.010, 0.022, deep)) * smoothstep(0.44, 0.60, lace) * (1.0 - puddle);
        color = mix(color, vec3f(0.20, 0.19, 0.145) / PI * (sunlight * (down + 0.1) + sky), 0.45 * foam * near);
    }
    // Thins out to nothing at the shore.
    color = mix(ground, color, smoothstep(0.0, 0.06, thick) * smoothstep(0.02, 0.4, in.wet) * mix(in.shown, 1.0, sea));
    return vec4f(color, 0.0);
}
