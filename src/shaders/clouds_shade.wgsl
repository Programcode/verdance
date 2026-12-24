// Draws the cloud shadow map: how much cloud each line of sunlight crosses.

// x.w: 1 when this level is drawn this frame. center: xy middle, zw half widths along x and y
struct ShadeLevel { x: vec4f, y: vec4f, center: vec4f };
@group(2) @binding(0) var<uniform> shade: array<ShadeLevel, 3>;
@group(2) @binding(1) var shade_out: texture_storage_2d_array<rgba16float, write>;
@group(2) @binding(2) var shade_raw: texture_2d_array<f32>;

// Optical depth past which more cloud makes no difference.
const DARK: f32 = 24.0;

// r: light that gets through, g and b: top and base of the cloud in km, a: optical depth
@compute @workgroup_size(8, 8, 1)
fn draw_shade(@builtin(global_invocation_id) id: vec3u) {
    if id.z > 2u { return; }
    let l = shade[id.z];
    if l.x.w < 0.5 { return; }
    let size = vec2f(textureDimensions(shade_out).xy);
    let at = l.center.xy + ((vec2f(id.xy) + 0.5) / size * 2.0 - 1.0) * l.center.zw;
    let q = l.x.xyz * at.x + l.y.xyz * at.y;
    let sun = cross(l.x.xyz, l.y.xyz);
    // The stretch of this line inside the cloud shell on the sunlit side.
    let from_center = q - frame.planet_center;
    let mid = -dot(from_center, sun);
    let off = from_center + sun * mid;
    let rr = dot(off, off);
    let top = frame.planet_radius + CLOUD_TOP;
    let base = frame.planet_radius + CLOUD_BASE;
    var out = vec4f(1.0, 12.0, 1.4, 0.0);
    if rr < top * top {
        let start = sqrt(top * top - rr);
        let end = sqrt(max(base * base - rr, 0.0));
        // All lines are cut by the same planes, fixed to the planet. With steps of its own for each
        // line, a low sun draws them out to kilometres and the light on a cloud breaks up into stripes.
        // Planes under a high sun would show as rings, so there each line starts a little differently.
        let slant = dot(sun, up_at(q + sun * (mid + start)));
        let dt = 350.0 * exp2(floor(log2(clamp(1.4 / max(slant, 0.01), 1.0, 4.0))));
        let grain = fract(52.9829189 * fract(dot(vec2f(id.xy), vec2f(0.06711056, 0.00583715))));
        let jitter = grain * smoothstep(0.3, 0.6, slant);
        let blur = max(l.center.z * 2.0 / size.x, 60.0);
        // Middle and spread of the cloud along the line, up to where no more light gets through.
        var middle = 0.0;
        var spread = 0.0;
        for (var at = (floor(start / dt) - jitter) * dt; at > end && out.a < DARK; at -= dt) {
            let p = q + sun * (mid + at);
            let h = height_at(p);
            let w = weather_at(p, blur);
            let cover = envelope(w, h);
            if cover <= 0.0 { continue; }
            steepness = clamp(dot(sun, up_at(p)), 0.1, 1.0);
            let more = min(density(p, w, cover, 0.5, blur, false) * dt * THICKNESS, DARK - out.a);
            let km = h * 0.001;
            out.a += more;
            middle += more * km;
            spread += more * km * km;
        }
        if out.a > 0.0 {
            middle /= out.a;
            // The even slab with the same middle and spread, never thinner than one step.
            let one = dt * 0.001 * max(slant, 0.02);
            let reach = sqrt(3.0 * max(spread / out.a - middle * middle, 0.0) + one * one * 0.25);
            out.g = middle + reach;
            out.b = middle - reach;
        }
        // Thick cloud still passes some light, scattered many times on the way.
        out.r = max(exp(-out.a), 0.55 * exp(-out.a * 0.22));
    }
    textureStore(shade_out, vec2i(id.xy), i32(id.z), out);
}

// Softens a level once, so that everything lit by it gets smooth edges from a single lookup.
@compute @workgroup_size(8, 8, 1)
fn soften_shade(@builtin(global_invocation_id) id: vec3u) {
    if id.z > 2u {
        draw_overcast(id.xy);
        return;
    }
    if shade[id.z].x.w < 0.5 { return; }
    let last = vec2i(textureDimensions(shade_out).xy) - 1;
    var sum = vec4f(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let at = clamp(vec2i(id.xy) + vec2i(x, y), vec2i(0), last);
            sum += textureLoad(shade_raw, at, i32(id.z), 0) * f32((2 - abs(x)) * (2 - abs(y)));
        }
    }
    textureStore(shade_out, vec2i(id.xy), i32(id.z), sum / 16.0);
}

// How much of the sky overhead is cloud: the widest level, averaged over what someone below sees of it.
// r: share covered, g: light that comes down through it, scattered, b and a: its top and base in km
fn draw_overcast(id: vec2u) {
    let l = shade[2];
    if l.x.w < 0.5 { return; }
    let size = vec2f(textureDimensions(shade_out).xy);
    let last = vec2i(size) - 1;
    // The sun's slant squeezes the ground along y, see `prepare` in clouds.rs.
    let slant = clamp((l.center.w - 2500.0) / l.center.z - l.center.z / (2.0 * frame.planet_radius), 0.05, 1.0);
    // Texels in a step of 2600 m along the ground, no less than one.
    let step = max(2600.0 * vec2f(1.0, slant) / (l.center.zw * 2.0) * size, vec2f(1.0));
    var sum = vec4f(0.0);
    var all = 0.0;
    var clouds = 1e-4;
    for (var y = -3; y <= 3; y++) {
        for (var x = -3; x <= 3; x++) {
            let near = exp(-0.16 * f32(x * x + y * y));
            let at = clamp(vec2i(vec2f(id) + vec2f(f32(x), f32(y)) * step), vec2i(0), last);
            let s = textureLoad(shade_raw, at, 2, 0);
            let cover = 1.0 - exp(-1.4 * s.a);
            all += near;
            clouds += near * cover;
            // Two streams, one up and one down.
            sum += near * vec4f(cover, 1.0 / (1.2 + 0.045 * s.a), cover * s.g, cover * s.b);
        }
    }
    textureStore(shade_out, vec2i(id), 3, vec4f(sum.xy / all, sum.zw / clouds));
}
