// Ground without air: grey dust, dark lava, bright young craters and bare rock.
// Colours follow `moon_in_sky` in moon.wgsl, so the moon you reach is the one you saw.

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
    let s = spot_of(in, up, v, lie);

    var albedo = moon_albedo(cover.z, cover.w, cover.y);

    // Pitted dust and stones, laid down at two sizes so neither is seen to repeat. The layer's colour is twice
    // how bright it is beside the ground around it.
    let near = 1.0 - smoothstep(40.0, 220.0, dist);
    var g = matter(s, MOON_DUST, 3.0);
    let turned = Spot(s.p.yxz, s.dx.yxz, s.dy.yxz, s.n.yxz, s.eye.yxz, s.sun.yxz, 0.0);
    let wide = matter(turned, MOON_DUST, 19.0);
    g.n = normalize(g.n + (wide.n.yxz - s.n) * 0.8);
    var grain = mix(1.0, 4.0 * brightness(g.color) * brightness(wide.color), near);
    let bare = saturate(cover.x + smoothstep(0.20, 0.34, 1.0 - s.n.z)) * (1.0 - 0.6 * cover.y);
    if bare > 0.01 {
        // Rock keeps structure at every distance by fading between ever larger copies of itself.
        let octave = clamp(log2(dist / 11.0) * 0.5, -1.0, 4.999);
        let block = 4.0 * exp2(2.0 * floor(octave));
        let grown = 0.3 + 0.7 * smoothstep(0.3, 1.0, fract(octave));
        let small = matter(s, ROCK, block);
        let large = matter(s, ROCK, min(block * 4.0, 4096.0));
        let rock = blend_matter(small, large, grown);
        let share = cover_share(g, rock, bare);
        grain = mix(grain, 0.60 + 0.70 * rock.height, share);
        g = blend_matter(g, rock, share);
    }
    g.n = normalize(mix(g.n, s.n, max(1.0 - near, 0.0) * (1.0 - bare)));
    g.n = normalize(mix(g.n, s.n, far));
    albedo *= mix(grain, 1.0, far);

    let n = normalize(lie.eu * g.n.x + lie.ev * g.n.y + up * g.n.z);
    let open = saturate(g.open * (1.0 - 0.4 * max(hollow, 0.0)));
    return moon_light(in.pos, v, lie.ground, n, albedo, open, g.sunny, far);
}
