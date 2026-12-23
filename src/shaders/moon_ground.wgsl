// Ground without air: grey dust, dark lava, bright young craters and bare rock.
// Colours and light follow `moon_in_sky` in moon.wgsl, so the moon you reach is the one you saw.

fn body_up(p: vec3f) -> vec3f { return normalize(p - frame.moon.xyz); }

fn brightness(c: vec3f) -> f32 { return dot(c, vec3f(0.3, 0.6, 0.1)); }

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

    var albedo = mix(vec3f(0.40, 0.365, 0.315), vec3f(0.105, 0.125, 0.15), cover.z);
    albedo = mix(albedo, vec3f(0.36, 0.235, 0.165), cover.w);
    albedo = mix(albedo, vec3f(0.56, 0.55, 0.53), cover.y * 0.75);

    // Dust and stones give the grain, the colour above the shade.
    let near = 1.0 - smoothstep(30.0, 160.0, dist);
    var g = matter(s, SAND, 2.0);
    var grain = mix(1.0, 0.82 + 0.36 * g.height, near);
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
    let sun = max(dot(n, frame.sun_dir), 0.0);
    // Close by the ground itself decides where the sun reaches, from space the round of the moon.
    let edge = mix(dot(lie.ground, frame.sun_dir), dot(up, frame.sun_dir), far);
    let lit = sun * smoothstep(-0.05, 0.09, edge);
    // Dust sends light back the way it came.
    let toward_eye = max(dot(normalize(mix(lie.ground, up, far)), v), 0.02);
    let light = 0.72 * mix(lit, 1.4 * lit / (lit + toward_eye), 0.4);
    let open = mix(saturate(g.open * (1.0 - 0.7 * max(hollow, 0.0))), 1.0, far);
    let direct = light * shadow_at(in.pos, lie.ground) * mix(g.sunny, 1.0, far) * vec3f(1.0, 0.97, 0.92);

    // No sky to light the shade. Only the planet's day side, and what sunlit ground around throws back.
    let home = normalize(frame.planet_center - in.pos);
    let planet = max(dot(n, home), 0.0) * (0.5 - 0.5 * dot(home, frame.sun_dir)) * 0.0012;
    let bounce = saturate(dot(up, frame.sun_dir) * 2.0) * (0.5 - 0.35 * dot(n, up)) * 0.10 * brightness(albedo) * (1.0 - far);
    let around = (planet * vec3f(0.55, 0.8, 1.2) + bounce * vec3f(1.0, 0.95, 0.88)) * open;

    let total = albedo * frame.sun_illuminance / 3.14159 * (direct + around);
    return vec4f(total, brightness(around) / max(brightness(direct + around), 1e-6));
}
