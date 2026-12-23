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
