use super::*;

/// Neighbours on different cube faces must agree exactly on where their shared border is.
#[test]
fn tiles_meet_across_every_face_border() {
    let planet = Planet::new(1);
    let level = 3;
    let edges: Vec<Vec<DVec3>> = (0..6)
        .flat_map(|face| (0..4).map(move |edge| (face, edge)))
        .map(|(face, edge)| {
            let last = (1 << level) - 1;
            let (x, y) = [(2, 0), (2, last), (0, 2), (last, 2)][edge];
            let tile = build::build(&planet, TileId { face, level, x, y }, None);
            (0..SIDE)
                .map(|k| {
                    let (i, j) = build::edge_vertex(edge, k);
                    tile.origin + Vec3::from(tile.verts[grid_index(i, j)].pos).as_dvec3()
                })
                .collect()
        })
        .collect();
    let mut shared = 0;
    for (i, a) in edges.iter().enumerate() {
        for b in &edges[i + 1..] {
            let ends = |p: &DVec3, q: &DVec3| p.distance(*q) < 10.0;
            if (ends(&a[0], &b[0]) && ends(&a[QUADS], &b[QUADS])) || (ends(&a[0], &b[QUADS]) && ends(&a[QUADS], &b[0])) {
                shared += 1;
                for p in a {
                    let gap = b.iter().map(|q| q.distance(*p)).fold(f64::MAX, f64::min);
                    assert!(gap < 0.5, "gap of {gap} m");
                }
            }
        }
    }
    assert!(shared > 0, "no borders were compared");
}

#[test]
fn a_direction_is_found_on_the_face_it_came_from() {
    for face in 0..6 {
        let [n, u, v] = tree::FACES[face as usize];
        assert_eq!(u.cross(v), n, "face {face} is inside out");
        let (f, a, b) = tree::locate(tree::face_dir(face, 0.37, -0.81));
        assert_eq!(f, face);
        assert!((a - 0.37).abs() < 1e-12 && (b + 0.81).abs() < 1e-12);
    }
}

/// Slopes are interpolated from half as many heights as there are texels. On the landmark's cliffs
/// they must still match slopes measured straight from the planet.
#[test]
fn interpolated_slopes_match_the_planet_on_cliffs() {
    let planet = Planet::new(1);
    let (face, a, b) = tree::locate(planet.site().landmark);
    for level in [10u8, 14, 17] {
        let cells = (1u32 << level) as f64;
        let id = TileId { face, level, x: ((a * 0.5 + 0.5) * cells) as u32, y: ((b * 0.5 + 0.5) * cells) as u32 };
        let start = Instant::now();
        let tile = build::build(&planet, id, None);
        let took = start.elapsed();
        let texel = 1.0 / (RELIEF - 1) as f64;
        let (mut wrong, mut total) = (0.0, 0.0);
        for k in (0..RELIEF * RELIEF).step_by(7) {
            let (u, v) = ((k % RELIEF) as f64 * texel, (k / RELIEF) as f64 * texel);
            let (low, high) = (id.dir(u - texel, v), id.dir(u + texel, v));
            let wave = id.size() * texel * 4.0;
            let rise = planet.height(high, wave) - planet.height(low, wave);
            let straight = rise / (low.distance(high) * PLANET_RADIUS);
            let drawn = build::unhalf(tile.relief[k][0]) as f64;
            wrong += (drawn - straight).powi(2);
            total += straight * straight;
        }
        let error = (wrong / total).sqrt();
        println!("level {level}: slopes off by {:.1}%, built in {took:.1?}", error * 100.0);
        assert!(error < 0.15, "slopes off by {:.0}% at level {level}", error * 100.0);
    }
}
