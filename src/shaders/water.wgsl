struct Vertex {
    @location(0) pos_wet: vec4f,
    @location(1) coarse: vec3f,
    @location(2) grid: vec2u,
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
};

@vertex
fn vs(v: Vertex, tile: Tile) -> Out {
    let p = place(tile, v.pos_wet.xyz, v.coarse);
    var out: Out;
    out.clip = frame.view_proj * vec4f(p.pos, 1.0);
    out.pos = p.pos;
    out.wet = v.pos_wet.w;
    out.place = tile.corner_range.xy + vec2f(v.grid) / QUADS * tile.offset_size.w;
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

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let dx = dpdx(in.place);
    let dy = dpdy(in.place);
    if in.wet < 0.02 {
        discard;
    }
    let puddle = saturate(in.wet - 1.0);
    let dist = length(in.pos);
    let v = -in.pos / dist;
    let up = up_at(in.pos);
    let altitude = length(in.pos - frame.planet_center) - frame.planet_radius;
    // Seen from hundreds of kilometres up, the mesh is so coarse that its flat squares dip metres below the round sea
    // and only their corners would count as sea.
    let afar = smoothstep(650000.0, 850000.0, frame.eye_height);
    let dip = 1.0e-11 * dist * dist * (1.0 + 7.0 * afar);
    let sea = (1.0 - smoothstep(1.5, 4.0, abs(altitude) - dip)) * (1.0 - puddle);

    let eu = normalize(face_u(in.face) - up * dot(face_u(in.face), up));
    let ev = normalize(face_v(in.face) - up * dot(face_v(in.face), up));
    let wind = 0.55 + 0.9 * country(in.whole, max(length(dx), length(dy)));
    var w = waves(in.place, dx, dy, sea, wind);
    w.slope *= 1.0 - 0.8 * puddle;
    w.hidden *= 1.0 - 0.95 * puddle;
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
    let path = clamp(length(position_at(through, max(below, 1e-12))) - dist, 0.0, 5000.0);

    let sunlight = frame.sun_illuminance * warm_sun() * sun_transmittance(in.pos) * shadow_at(in.pos, up) * cloud_shadow(in.pos);
    let sky = sky_irradiance(in.pos, up);
    let loss = mix(RIVER_LOSS, SEA_LOSS, sea);
    let back = mix(RIVER_BACK, SEA_BACK, sea) * (1.0 - 0.35 * smoothstep(13.7, 16.0, log(max(frame.eye_height, 1.0))));
    let down = max(dot(up, frame.sun_dir), 0.0);
    // Light crosses the water on the way in as well as out.
    // Clear at the edge, where you see the bed, then quickly deep.
    let left = exp(-loss * path * mix(1.4, 0.55, (1.0 - sea) * (1.0 - smoothstep(0.15, 1.6, thick))));
    let ground = textureSampleLevel(scene_color, scene_sampler, through, 0.0).rgb;
    let body = ground * left + back * (sunlight * down + sky) * (1.0 - left);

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
    let nh = max(dot(n, h), 0.0);
    let tan2 = (1.0 - nh * nh) / max(nh * nh, 1e-4);
    let spread = 2.0 * rough2;
    let glint = exp(-tan2 / spread) / (3.14159 * spread * pow(nh, 4.0));
    let facing = 0.02 + 0.98 * pow(1.0 - max(dot(v, h), 0.0), 5.0);
    let sun = sunlight * min(glint * facing * 0.25 / max(nv, 0.15), 400.0) * step(0.0, dot(up, frame.sun_dir));

    var color = mix(body, reflected, fresnel) + sun;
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
