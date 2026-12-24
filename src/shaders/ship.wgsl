// The ship: solid shapes with the pattern of plates, panels and treads laid over them here, so that there is something
// to see at every distance. Needs shadow.wgsl and solid.wgsl in front.
struct Place { x: vec4f, y: vec4f, z: vec4f };
@group(2) @binding(0) var<uniform> place: Place;

struct Hull {
    @builtin(position) clip: vec4f,
    // Relative to the eye, and on the ship's own axes.
    @location(0) pos: vec3f,
    @location(1) own: vec3f,
    @location(2) normal: vec3f,
    // Colour, roughness.
    @location(3) paint: vec4f,
    // Lamp light, and how much of the planet's light gets here.
    @location(4) light: vec4f,
    // Metal, light given off, skin.
    @location(5) @interpolate(flat) finish: vec3f,
};

// `BRIGHTEST` in lamps.rs.
const BRIGHTEST: f32 = 24.0;

@vertex
fn vs(
    @location(0) pos: vec3f, @location(1) normal: vec4f, @location(2) paint: vec4f, @location(3) finish: vec4u,
    @location(4) light: vec4f,
) -> Hull {
    let p = vec4f(pos, 1.0);
    let world = vec3f(dot(place.x, p), dot(place.y, p), dot(place.z, p));
    return Hull(frame.view_proj * vec4f(world, 1.0), world, pos, normal.xyz, vec4f(paint.rgb * paint.rgb, paint.a),
        vec4f(light.rgb * light.rgb * BRIGHTEST, light.w * light.w),
        vec3f(f32(finish.x) / 255.0, f32(finish.y) / 8.0, f32(finish.z)));
}

fn turned(n: vec3f) -> vec3f {
    return vec3f(dot(place.x.xyz, n), dot(place.y.xyz, n), dot(place.z.xyz, n));
}

struct Plate {
    // A number of its own, 0 to 1.
    shade: f32,
    // How much of a seam this is.
    seam: f32,
    // Which way the edge of the plate falls off, for catching light.
    lean: vec2f,
    // Metres to the nearest edge.
    edge: f32,
};

// Plates laid like bricks. `wide` is the width of a seam and `pixel` that of a pixel, metres.
fn plates(at: vec2f, size: vec2f, wide: f32, pixel: f32) -> Plate {
    let row = floor(at.y / size.y);
    let u = at.x / size.x + hash12(vec2f(row, size.x));
    let shade = hash12(vec2f(floor(u), row) + size);
    let f = vec2f(fract(u), fract(at.y / size.y));
    let near = min(f, 1.0 - f) * size;
    let edge = min(near.x, near.y);
    let seen = saturate(wide / pixel);
    let seam = (1.0 - smoothstep(wide * 0.5, wide * 0.5 + pixel, edge)) * seen;
    let way = select(vec2f(0.0, sign(f.y - 0.5)), vec2f(sign(f.x - 0.5), 0.0), near.x < near.y);
    let slope = (1.0 - smoothstep(wide * 0.5, wide * 1.6 + pixel, edge)) * seen;
    return Plate(shade, seam, way * slope, edge);
}

// Worn, streaked and stained: smooth noise from a few hashes.
fn stain(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2f(1.0, 0.0)), w.x), mix(hash12(i + vec2f(0.0, 1.0)), hash12(i + 1.0), w.x), w.y);
}

@fragment
fn fs(in: Hull) -> @location(0) vec4f {
    let far = length(in.pos);
    let v = -in.pos / max(far, 1e-4);
    let own = normalize(in.normal);
    var color = in.paint.rgb;
    var rough = in.paint.a;
    var given = in.finish.y;
    // Lay the pattern along the ship and up its sides.
    let a = abs(own);
    var at = in.own.zy;
    var u = vec3f(0.0, 0.0, 1.0);
    var w = vec3f(0.0, 1.0, 0.0);
    if a.y > a.x && a.y > a.z { at = in.own.zx; w = vec3f(1.0, 0.0, 0.0); }
    if a.z > a.x && a.z >= a.y { at = in.own.xy; u = vec3f(1.0, 0.0, 0.0); }
    // Seen edge-on a pixel covers more.
    let pixel = max(far * 1.1 / frame.size.y / max(sqrt(abs(dot(in.normal, vec3f(dot(v, place_x()), dot(v, place_y()), dot(v, place_z()))))), 0.2), 2e-4);
    let skin = in.finish.z;
    var lean = vec2f(0.0);
    if skin > 0.5 && skin < 1.5 || skin > 3.5 {
        let big = plates(at, vec2f(24.0, 7.0), 0.20, pixel);
        let mid = plates(at + 3.1, vec2f(6.0, 2.33), 0.045, pixel);
        let worn = stain(at * vec2f(0.05, 0.4)) * 0.6 + stain(at * vec2f(0.4, 1.9)) * 0.4;
        color *= (0.70 + 0.55 * big.shade) * (0.86 + 0.28 * mid.shade) * (0.78 + 0.44 * worn);
        color *= (1.0 - 0.75 * big.seam) * (1.0 - 0.6 * mid.seam);
        rough += 0.22 * (mid.shade - 0.5) + 0.12 * (worn - 0.5);
        lean = big.lean * 0.5 + mid.lean * 0.4;
        if pixel < 0.05 {
            // Bolts along the edges of the plates.
            let near = 1.0 - smoothstep(0.02, 0.05, pixel);
            let b = fract(at / 0.42) * 0.42 - 0.21;
            let bolt = (1.0 - smoothstep(0.022, 0.03 + pixel, length(b))) * step(mid.edge, 0.42) * step(0.1, mid.edge);
            color *= 1.0 - 0.45 * bolt * near;
        }
    }
    if skin > 3.5 {
        // Cabin windows in rows. Whole stretches are asleep.
        let size = vec2f(3.0, 4.1);
        let cell = floor(at / size);
        let f = fract(at / size) * size;
        let block = hash12(floor(cell / vec2f(9.0, 2.0)) + 3.0);
        let lit = step(0.72, hash12(cell + 7.0)) * step(0.62, block);
        let blur = pixel * 0.7;
        let hole = smoothstep(0.9 - blur, 0.9 + blur, f.x) * (1.0 - smoothstep(2.1 - blur, 2.1 + blur, f.x))
            * smoothstep(1.4 - blur, 1.4 + blur, f.y) * (1.0 - smoothstep(2.9 - blur, 2.9 + blur, f.y));
        let warmth = 0.6 + 0.8 * hash12(cell + 31.0);
        color = mix(color, mix(vec3f(0.015, 0.02, 0.025), vec3f(1.0, 0.55, 0.23), lit), hole);
        given = hole * lit * 3.2 * warmth;
        rough = mix(rough, 0.12, hole);
        lean *= 1.0 - hole;
    } else if skin > 2.5 {
        // Deck: strips across the way, with raised ribs near the feet and paths worn smooth.
        let strip = plates(at, vec2f(3.0, 1.5), 0.03, pixel);
        let worn = stain(at * 0.6) * 0.6 + stain(at * 2.7) * 0.4;
        color *= (0.80 + 0.4 * strip.shade) * (0.7 + 0.6 * worn) * (1.0 - 0.7 * strip.seam);
        rough += 0.24 * (worn - 0.55) + 0.1 * (strip.shade - 0.5);
        lean = strip.lean * 0.3;
        let near = 1.0 - smoothstep(0.004, 0.012, pixel);
        if near > 0.0 {
            let turn = select(at, at.yx, (i32(floor(at.x / 0.075)) + i32(floor(at.y / 0.075))) % 2 == 0);
            let r = fract(turn / 0.075) - 0.5;
            let bump = 1.0 - smoothstep(0.6, 1.0, length(r * vec2f(1.15, 3.4)) * 2.0);
            color *= 1.0 + 0.35 * near * (bump - 0.35);
            lean += near * bump * r * vec2f(0.5, 1.6);
        }
    } else if skin > 1.5 {
        let panel = plates(at, vec2f(1.9, 1.24), 0.018, pixel);
        let worn = stain(at * vec2f(0.9, 1.7)) * 0.5 + stain(at * vec2f(3.0, 6.0)) * 0.5;
        // Hands and boots leave the lower walls darker.
        let low = select(1.0, 0.72 + 0.28 * smoothstep(0.0, 1.1, in.own.y + 0.4 * worn), a.y < 0.5);
        color *= (0.84 + 0.32 * panel.shade) * (0.80 + 0.36 * worn) * (1.0 - 0.8 * panel.seam) * low;
        rough += 0.2 * (panel.shade - 0.5) + 0.15 * (worn - 0.5);
        lean = panel.lean * 0.5;
        if pixel < 0.012 {
            let b = fract(at / 0.31) * 0.31 - 0.155;
            let screw = (1.0 - smoothstep(0.007, 0.009 + pixel, length(b))) * step(panel.edge, 0.14) * step(0.02, panel.edge);
            color *= 1.0 - 0.6 * screw;
        }
    }
    let n = turned(normalize(own + u * lean.x + w * lean.y));
    rough = clamp(rough, 0.08, 1.0);
    // Lamps show as gleams on whatever is smooth. Their soft light is already in the corners.
    var gleam = vec3f(0.0);
    if in.light.w < 0.5 && rough < 0.75 {
        let mirror = reflect(-v, n);
        let sharp = 2.0 / pow(rough, 4.0);
        for (var i = 0u; i < u32(shadow.sun.w); i++) {
            let g = shadow.glows[i];
            let to = g.pos.xyz - in.pos;
            let d2 = dot(to, to);
            let l = to / sqrt(d2 + 1e-4);
            let spot = pow(saturate(dot(mirror, l)), sharp * 0.25) * saturate(dot(n, l) * 4.0);
            gleam += g.color.rgb * spot * sharp * 0.0125 / (d2 + 0.5);
        }
        gleam *= mix(vec3f(0.04) + 0.5 * pow(1.0 - saturate(dot(n, v)), 5.0), color, in.finish.x);
    }
    return solid_light(in.pos, n, v, color, rough, in.finish.x, color * given + gleam, in.light.w, 1.0, in.light.rgb);
}

// The ship's axes in the world.
fn place_x() -> vec3f { return vec3f(place.x.x, place.y.x, place.z.x); }
fn place_y() -> vec3f { return vec3f(place.x.y, place.y.y, place.z.y); }
fn place_z() -> vec3f { return vec3f(place.x.z, place.y.z, place.z.z); }
