// Ground without air: grey dust, dark lava, bright young craters and bare rock.
// Colours follow `moon_in_sky` in moon.wgsl, so the moon you reach is the one you saw.

// Rock and dust hit at every size, 4^`size` metres per repeat, every other size turned.
fn rubble(s: Spot, whole: vec2f, size: i32) -> Matter {
    var at = s;
    let period = exp2(2.0 * f32(size));
    // Positions wrap at 4096 m, which only fits the smaller ones.
    at.p = vec3f(select(s.p.xy, whole, period > 4096.0), s.p.z);
    if (size & 1) == 1 {
        at = Spot(at.p.yxz, at.dx.yxz, at.dy.yxz, at.n.yxz, at.eye.yxz, at.sun.yxz, 0.0);
    }
    var out = matter(at, RUBBLE, period);
    if (size & 1) == 1 {
        out.n = out.n.yxz;
    }
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let dist = length(in.pos);
    let v = -in.pos / dist;
    let up = body_up(in.pos);
    // Further out the sky draws the moon. The two trade places pixel by pixel. Matches SHOWN in terrain.rs.
    let away = length(frame.moon.xyz) / frame.moon.w;
    let here = 1.0 - smoothstep(7.5, 8.8, away);
    if here < 1.0 && hash12(in.clip.xy + f32(frame.frame_index % 64u) * 5.588) >= here {
        discard;
    }

    let slope = read_tile(relief_tex, 129.0, in).xy;
    let cover = read_tile(cover_tex, 65.0, in);
    let hollow = read_tile(extra_tex, 65.0, in).y * 2.0 - 1.0;
    // From space the sky's picture stretches the relief so mountains show. So does this, until you come close.
    let far = smoothstep(0.15, 2.0, dist / frame.moon.w);
    let lie = lie_of(in, up, slope * mix(1.0, 1.6, far));
    var s = spot_of(in, up, v, lie);
    // Away from the middle of the picture both sides of a pixel run off into the distance, and textures would be read as if
    // it were wide too. Turned so one runs along it and the other across, they are read as sharp as they can be.
    let turn = 0.5 * atan2(2.0 * dot(s.dx, s.dy), dot(s.dx, s.dx) - dot(s.dy, s.dy) + 1e-20);
    let along = s.dx * cos(turn) + s.dy * sin(turn);
    s.dy = s.dy * cos(turn) - s.dx * sin(turn);
    s.dx = along;

    var albedo = moon_albedo(cover.z, cover.w, cover.y);

    // Pitted dust and stones, laid down at two sizes so neither is seen to repeat. The layer's colour is twice
    // how bright it is beside the ground around it.
    let near = 1.0 - smoothstep(60.0, 190.0, dist);
    let turned = Spot(s.p.yxz, s.dx.yxz, s.dy.yxz, s.n.yxz, s.eye.yxz, s.sun.yxz, 0.0);
    var g = Matter(vec3f(0.5), s.n, 0.5, 0.95, 1.0, 1.0);
    var grain = 1.0;
    if near > 0.0 {
        g = matter(s, MOON_DUST, 3.0);
        let wide = matter(turned, MOON_DUST, 19.0);
        g.n = normalize(g.n + (wide.n.yxz - s.n) * 0.8);
        grain = 4.0 * brightness(g.color) * brightness(wide.color);
    }
    if near < 1.0 && far < 1.0 {
        // From the air the ground's own craters end at a few pixels. Smaller ones come from a pattern that is the same at
        // every size. Coming down, one size gives way to the next, and for most pixels one is enough.
        let across = vec2f(length(s.dx), length(s.dy));
        // At a shallow angle a pixel is long and narrow. Sized for its width, or craters would smear along the horizon.
        let pixel = min(across.x, across.y);
        let long = max(across.x, across.y) / pixel;
        let octave = max(log2(pixel * 256.0) * 0.5, 2.0);
        let trade = smoothstep(0.36, 0.64, fract(octave));
        let whole = (vec2f(in.ids.zw) + in.uv) * in.corner_size.z;
        let size = i32(floor(octave));
        var hits = rubble(s, whole, size + select(0, 1, trade >= 0.5));
        if trade > 0.0 && trade < 1.0 {
            hits = blend_matter(hits, rubble(s, whole, size + select(1, 0, trade >= 0.5)), min(trade, 1.0 - trade));
        }
        // Two faces of the cube don't share a pattern, so it ends just before their edge.
        let face = in.corner_size.z * exp2(f32(tile_level(in.ids)));
        let edge = min(min(whole.x, whole.y), face - max(whole.x, whole.y));
        // Lava is younger than the highlands and has been hit less. Long pixels average many craters, which fades them.
        let hit = 1.35 * min(pow(long, 0.5), 2.8) * mix(1.0, 0.75, cover.z) * smoothstep(0.005, 0.04, dot(v, up)) * smoothstep(0.0, 40.0, edge / pixel);
        g.n = normalize(mix(g.n, s.n + (hits.n - s.n) * hit, 1.0 - near));
        grain = mix(grain, 2.0 * brightness(hits.color), 1.0 - near);
        g.open = mix(g.open, hits.open, 1.0 - near);
        g.sunny = mix(g.sunny, 1.0, 1.0 - near);
    }
    let bare = saturate(cover.x + smoothstep(0.20, 0.34, 1.0 - s.n.z)) * (1.0 - 0.6 * cover.y);
    // From high up the ground's own shape says it all.
    if bare > 0.01 && dist < 20000.0 {
        // Rock keeps structure at every distance by fading between ever larger copies of itself.
        let octave = clamp(log2(dist / 11.0) * 0.5, -1.0, 4.999);
        let block = 4.0 * exp2(2.0 * floor(octave));
        let grown = 0.3 + 0.7 * smoothstep(0.3, 1.0, fract(octave));
        let small = matter(s, ROCK, block);
        let large = matter(s, ROCK, min(block * 4.0, 4096.0));
        let rock = blend_matter(small, large, grown);
        let share = cover_share(g, rock, bare) * (1.0 - smoothstep(12000.0, 20000.0, dist));
        grain = mix(grain, 0.60 + 0.70 * rock.height, share);
        g = blend_matter(g, rock, share);
    }
    g.n = normalize(mix(g.n, s.n, far));
    albedo *= mix(grain, 1.0, far);

    let n = normalize(lie.eu * g.n.x + lie.ev * g.n.y + up * g.n.z);
    let open = saturate(g.open * (1.0 - 0.4 * max(hollow, 0.0)));
    return moon_light(in.pos, v, lie.ground, n, albedo, open, g.sunny, far);
}
