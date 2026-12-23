// Draws the cloud shadow map: how much cloud each line of sunlight crosses.

// center.w: 1 when this level is drawn this frame
struct ShadeLevel { x: vec4f, y: vec4f, center: vec4f };
@group(2) @binding(0) var<uniform> shade: array<ShadeLevel, 3>;
@group(2) @binding(1) var shade_out: texture_storage_2d_array<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn draw_shade(@builtin(global_invocation_id) id: vec3u) {
    let l = shade[id.z];
    if l.center.w < 0.5 { return; }
    let size = vec2f(textureDimensions(shade_out).xy);
    let at = l.center.xy + ((vec2f(id.xy) + 0.5) / size * 2.0 - 1.0) * l.center.z;
    let q = l.x.xyz * at.x + l.y.xyz * at.y;
    let sun = frame.sun_dir;
    // The stretch of this line inside the cloud shell on the sunlit side.
    let from_center = q - frame.planet_center;
    let mid = -dot(from_center, sun);
    let off = from_center + sun * mid;
    let rr = dot(off, off);
    let top = frame.planet_radius + CLOUD_TOP;
    let base = frame.planet_radius + CLOUD_BASE;
    var out = vec4f(0.0, 12.0, 1.4, 0.0);
    if rr < top * top {
        let start = sqrt(top * top - rr);
        let end = sqrt(max(base * base - rr, 0.0));
        let count = 32;
        let dt = (start - end) / f32(count);
        let jitter = fract(52.9829189 * fract(dot(vec2f(id.xy), vec2f(0.06711056, 0.00583715))));
        let blur = max(l.center.z * 2.0 / size.x, 60.0);
        var first = -1.0;
        var last = 1.4;
        for (var i = 0; i < count; i++) {
            let p = q + sun * (mid + start - dt * (f32(i) + jitter));
            let h = height_at(p);
            let w = weather_at(p);
            let cover = envelope(w, h);
            steepness = clamp(dot(sun, up_at(p)), 0.1, 1.0);
            if cover <= 0.0 { continue; }
            // Fine edges are missing here, so take their average bite.
            let d = clamp(body(p, w, cover, blur) * 1.15 - 0.15, 0.0, 1.0);
            if d > 0.0 {
                if first < 0.0 { first = h * 0.001; }
                last = h * 0.001;
                out.r += d * dt * THICKNESS;
            }
        }
        if first > 0.0 {
            out.g = first + 0.2;
            out.b = last - 0.2;
        }
        out.r = min(out.r, 60.0);
    }
    textureStore(shade_out, vec2i(id.xy), i32(id.z), out);
}
