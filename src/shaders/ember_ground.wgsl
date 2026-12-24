// The burning world: black crust, sulphur, ash, and fire where the crust has broken.

fn cell_noise(c: vec2f, period: f32) -> vec2f {
    let q = c - floor(c / period) * period;
    return vec2f(hash12(q + 3.7), hash12(q.yx * 1.31 + 71.3));
}

// Plates afloat: how far to the nearest edge, 0 on it, and a number for each plate. Repeats after `period` plates.
fn plates(p: vec2f, size: f32, period: f32) -> vec2f {
    let q = p / size;
    let c = floor(q);
    let f = q - c;
    var first = 8.0;
    var second = 8.0;
    var id = 0.0;
    for (var i = 0; i < 9; i++) {
        let o = vec2f(f32(i % 3) - 1.0, f32(i / 3) - 1.0);
        let r = cell_noise(c + o, period);
        let away = o + 0.15 + 0.7 * r - f;
        let d = dot(away, away);
        if d < first {
            second = first;
            first = d;
            id = r.x;
        } else if d < second {
            second = d;
        }
    }
    return vec2f(sqrt(second) - sqrt(first), id);
}

// Heat of open fire. Most of it is dark skin that cools in plates, drifts, tears and sinks. The fire shows in the seams,
// widest where the skin breaks against rock: `inside` is metres to the shore. Sizes too small to see give way to
// their average. `fine` is the footprint across the line of sight mixed in, for the rafts seen far off at a slant.
fn fire_heat(p: vec2f, whole: vec2f, footprint: f32, fine: f32, inside: f32) -> f32 {
    let t = frame.time;
    let drift = p + vec2f(0.35, 0.22) * t;
    let broken = exp(-inside / 55.0) + 0.45 * exp(-inside / 420.0);
    // The largest are for looking down on, and gone before the smallest show.
    let sizes = array(3300.0, 512.0, 64.0, 8.0);
    let widths = array(0.010, 0.016, 0.022, 0.024);
    let peaks = array(0.66, 0.62, 0.50, 0.40);
    // Stretches where the skin has just torn lie beside others that have been closed for a while.
    let torn = smoothstep(0.30, 0.62, country(whole + 300.0, footprint)) + broken;
    var heat = 0.0;
    var hidden = 0.0;
    var raft = 1.0;
    let above = smoothstep(3.0, 12.0, footprint);
    for (var i = 0; i < 4; i++) {
        let size = sizes[i];
        let blur = select(footprint, fine, i == 0);
        var show = 1.0 - smoothstep(size * 0.10, size * 0.45, blur);
        if i == 0 { show *= above; } else { hidden += (1.0 - show) * 0.045; }
        if show <= 0.0 { continue; }
        // Bent edges, as skin tears.
        let k = 6.2831853 / size;
        // The large ones are placed on the whole world, because they would show as a pattern where places repeat.
        let spot = select(drift, whole + vec2f(0.35, 0.22) * t, i < 2);
        let bent = spot + size * vec2f(0.07 * sin(spot.y * k * 2.0 + t * 0.05), 0.07 * cos(spot.x * k * 2.0 - t * 0.04));
        let plate = plates(bent, size, select(4096.0 / size, 65536.0, i < 2));
        let wide = widths[i] * (0.6 + 1.1 * min(torn, 1.6) + 0.4 * sin(plate.y * 31.0 + t * 0.1)) + 0.5 * blur / size;
        let seam = 1.0 - smoothstep(0.0, max(wide, 0.004), plate.x);
        // A little warmth soaks out beside each seam.
        let soak = exp(-plate.x * 17.0) * 0.36;
        heat = max(heat, show * peaks[i] * (0.55 + 0.45 * min(torn, 1.0)) * max(seam * min(widths[i] / max(wide, 1e-4) + 0.55, 1.0), soak));
        heat = max(heat, show * 0.11 * plate.y * plate.y);
        // Seen from above some rafts have cooled black, and others have only just closed.
        if i == 0 { raft = mix(1.0, 0.4 + 1.05 * plate.y, show); }
    }
    return max(heat, (hidden + 0.12 * country(whole, footprint)) * raft) + 0.07 * broken * (0.5 + country(whole + 900.0, footprint));
}

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let dist = length(in.pos);
    let v = -in.pos / dist;
    let up = body_up(in.pos);
    let slope = read_tile(relief_tex, 129.0, in).xy;
    let cover = read_tile(cover_tex, 65.0, in);
    let extra = read_tile(extra_tex, 65.0, in);
    let hollow = extra.y * 2.0 - 1.0;
    let far = smoothstep(0.15, 2.0, dist / frame.ember.w);
    let lie = lie_of(in, up, slope * mix(1.0, 1.7, far));
    let s = spot_of(in, up, v, lie);
    let footprint = max(length(s.dx.xy), length(s.dy.xy));
    let whole = (vec2f(in.ids.zw) + in.uv) * in.corner_size.z;
    let land = country(whole + 5000.0, footprint);
    let bank = pow(max(extra.w * 2.0 - 1.0, 0.0), 2.0) * 1000.0;

    // Rifts cool where they pinch: their skin thickens, and less light reaches the country beside them.
    let hot = extra.x;
    // Seen from high up, fire is what shows the way.
    let aloft = smoothstep(6000.0, 45000.0, dist);
    let melt = cover.z;
    var fire = vec3f(0.0);
    if melt > 0.002 {
        let inside = pow(max(1.0 - extra.w * 2.0, 0.0), 2.0) * 1000.0;
        // The lake is the brightest thing on this world, and next to it the middle of an open rift.
        let lake = 1.0 - smoothstep(1.15, 1.3, distance(in.pos, frame.fire.xyz) / frame.fire.w);
        let core = smoothstep(60.0, 650.0, inside) * hot * hot * (1.0 - lake);
        // The coarse tiles seen from far off spread the heat out too thin.
        let burning = max(hot, 0.95 * smoothstep(1.2, 4.0, dist / frame.ember.w));
        let beacon = lake * smoothstep(12000.0, 110000.0, dist);
        fire = heat_color((fire_heat(s.p.xy, whole, footprint, sqrt(length(s.dx.xy) * length(s.dy.xy)), inside) * mix(0.5, 1.0, hot) + 0.42 * far * burning) * (1.0 + 0.3 * lake * aloft + 0.8 * beacon + 0.35 * core * aloft) + 0.15 * beacon + 0.38 * core * aloft * (1.0 - 0.75 * far) + 0.12 * core) * (1.0 + (0.5 + 4.5 * lake) * far);
        // From orbit the others step back for it. From further off they all shine again.
        fire *= mix(mix(1.0, 0.4, smoothstep(120000.0, 450000.0, dist) * (1.0 - lake)), 2.0, smoothstep(2.0, 6.0, dist / frame.ember.w));
        // Once it is only a point it shines like one, brighter than any star.
        fire *= 1.0 + 24.0 * smoothstep(5.0, 45.0, length(frame.ember.xyz) / frame.ember.w);
        if melt > 0.995 {
            // Skin on the fire: black glass in ropes and folds, moving with it.
            var skin = Matter(vec3f(0.5), s.n, 0.5, 0.5, 1.0, 1.0);
            if dist < 900.0 {
                var afloat = s;
                afloat.p += vec3f(0.35, 0.22, 0.0) * frame.time;
                skin = blend_matter(matter(afloat, CRUST, 5.0), skin, smoothstep(200.0, 900.0, dist));
            }
            let n = normalize(lie.eu * skin.n.x + lie.ev * skin.n.y + up * skin.n.z);
            return ember_light(in.pos, v, lie.ground, n, vec3f(0.05, 0.047, 0.052) * (0.4 + 1.2 * skin.height), skin.open, 1.0, 1e5, 0.8 * (1.0 - far), fire * mix(0.55 + 0.9 * skin.height, 1.0, 0.5));
        }
    }

    // Rock keeps structure at every distance by fading between ever larger copies of itself.
    let octave = clamp(log2(dist / 9.0) * 0.5, -1.0, 4.999);
    let block = 4.0 * exp2(2.0 * floor(octave));
    let grown = 0.3 + 0.7 * smoothstep(0.3, 1.0, fract(octave));
    var g = blend_matter(matter(s, ROCK, block), matter(s, ROCK, min(block * 4.0, 4096.0)), grown);
    // From high up its largest copy would show as a pattern.
    let above = smoothstep(15000.0, 80000.0, dist);
    let rock = mix(g.height, 0.5, above);
    g.n = normalize(mix(g.n, s.n, above));
    // Black, and here and there the dark red of iron.
    var albedo = mix(vec3f(0.092, 0.088, 0.094), vec3f(0.115, 0.062, 0.045), smoothstep(0.42, 0.62, land)) * (0.35 + 1.1 * rock);
    // Ash settles where it is level.
    let near = 1.0 - smoothstep(60.0, 260.0, dist);
    let level = smoothstep(0.80, 0.97, s.n.z);
    let ashen = level * smoothstep(0.25, 0.75, cover.w) * smoothstep(3.0, 40.0, bank);
    if ashen > 0.01 && near > 0.0 {
        let ash = matter(s, MOON_DUST, 3.0);
        let share = cover_share(g, ash, ashen) * near;
        albedo = mix(albedo, vec3f(0.125, 0.115, 0.112) * 2.0 * brightness(ash.color), share);
        g = blend_matter(g, ash, share);
    }
    albedo = mix(albedo, vec3f(0.115, 0.108, 0.106), ashen * (1.0 - near));
    // Sulphur, thickest in hollows.
    let sulphur = saturate(cover.y * 1.4 - 0.35 + 0.5 * hollow + 0.5 * (0.5 - rock)) * mix(level, 1.0, 0.5 * far);
    albedo = mix(albedo, vec3f(0.50, 0.32, 0.10) * (0.5 + 0.7 * rock), sulphur * 0.85);

    g.n = normalize(mix(g.n, s.n, far));
    let n = normalize(lie.eu * g.n.x + lie.ev * g.n.y + up * g.n.z);
    // Beside the fire the crust is still hot inside, and shows it in its cracks.
    let warm = (exp(-bank / 11.0) + 0.95 * exp(-bank / 130.0)) * (1.0 - far) * mix(0.6, 1.0, hot);
    let gap = max(smoothstep(0.42, 0.10, rock) * exp(-bank / 9.0), smoothstep(0.08, 0.42, hollow) * near);
    let inside = heat_color(min(warm, 1.0) * mix(0.74, 0.50, rock) * gap);
    // Its light fills the country on both sides, which only shows from above.
    let spread = albedo / 3.14159 * ember_glow_color() * hot * hot * 7.0 * smoothstep(1500.0, 20000.0, dist) * (0.35 + 0.65 * dot(n, up));
    let open = saturate(g.open * (1.0 - 0.4 * max(hollow, 0.0)));
    let lit = ember_light(in.pos, v, lie.ground, n, albedo, open, g.sunny, bank / max(hot, 0.1), 0.8 * (1.0 - ashen) * (1.0 - far), inside + spread);
    return mix(lit, vec4f(fire, 0.0), melt);
}
