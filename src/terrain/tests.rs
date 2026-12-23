use super::*;
use crate::planet::PLANET_RADIUS;

/// Neighbours on different cube faces must agree exactly on where their shared border is.
#[test]
fn tiles_meet_across_every_face_border() {
    let planet = Arc::new(Planet::new(1));
    let bodies = crate::body::Bodies::new(planet, DVec3::X);
    for body in bodies.list() {
        meet_everywhere(&*body);
    }
}

fn meet_everywhere(body: &dyn Ground) {
    let level = 3;
    let edges: Vec<Vec<DVec3>> = (0..6)
        .flat_map(|face| (0..4).map(move |edge| (face, edge)))
        .map(|(face, edge)| {
            let last = (1 << level) - 1;
            let (x, y) = [(2, 0), (2, last), (0, 2), (last, 2)][edge];
            let tile = build::build(body, TileId { body: 0, face, level, x, y }, None);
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
        let id = TileId { body: 0, face, level, x: ((a * 0.5 + 0.5) * cells) as u32, y: ((b * 0.5 + 0.5) * cells) as u32 };
        let start = Instant::now();
        let tile = build::build(&planet, id, None);
        let took = start.elapsed();
        let texel = 1.0 / (RELIEF - 1) as f64;
        let (mut wrong, mut total) = (0.0, 0.0);
        for k in (0..RELIEF * RELIEF).step_by(7) {
            let (u, v) = ((k % RELIEF) as f64 * texel, (k / RELIEF) as f64 * texel);
            let (low, high) = (id.dir(u - texel, v), id.dir(u + texel, v));
            let wave = id.size(PLANET_RADIUS) * texel * 4.0;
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

/// Climbing brings far ground over the horizon before it is loaded. That must never cost the ground
/// that is already there, not even with a full store.
#[test]
fn climbing_away_keeps_the_ground() {
    let begun = Instant::now();
    let gpu = Gpu::new(&crate::gpu::instance(), None);
    let planet = Arc::new(Planet::new(1));
    let globals = Globals::new(&gpu, &planet);
    let shade = crate::clouds::CloudShade::new(&gpu);
    let shadow = Shadow::new(&gpu, &crate::quality::Quality::LAPTOP, &shade);
    let mut terrain = Terrain::new(&gpu, &globals, &shadow, planet.clone());
    println!("set up in {:.1?}", begun.elapsed());
    let site = *planet.site();
    let at = |dir: DVec3, height: f64, time: f64| View {
        eye: dir * (PLANET_RADIUS + planet.height(dir, 0.0).max(0.0) + height),
        rotation: glam::DQuat::IDENTITY,
        fov_y: 0.9,
        sun_dir: Vec3::Y,
        time,
    };
    let size = (1920, 1080);
    let mut step = |view: &View| {
        let done = terrain.update(&gpu, view, size);
        gpu.queue.submit([]);
        gpu.device.poll(wgpu::PollType::Poll).unwrap();
        (done, terrain.stats.clone())
    };
    let ready = Instant::now();
    // Fill the store on the way to the landing.
    for k in (0..5).rev() {
        let dir = (site.landing + site.landing.any_orthonormal_vector() * k as f64 * 0.004).normalize();
        let start = Instant::now();
        while !step(&at(dir, 2.0, 0.0)).0 {
            assert!(start.elapsed().as_secs() < 60, "the ground never loaded");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    assert_eq!(step(&at(site.landing, 2.0, 0.0)).1.tiles_loaded, SLOTS, "the store should be full");
    println!("filled in {:.1?}", ready.elapsed());
    // Up to 100 km in ten seconds, faster than the trip.
    let frames = 300;
    let start = Instant::now();
    for n in 1..=frames {
        let s = n as f64 / frames as f64;
        let stats = step(&at(site.landing, 2.0 * 50_000f64.powf(s), s * 10.0)).1;
        assert!(stats.coarse_share() < 0.1, "frame {n}: {} of {} tiles drawn too coarse", stats.quarters_coarse, stats.tiles_drawn);
        std::thread::sleep(std::time::Duration::from_secs_f64(s * 10.0).saturating_sub(start.elapsed()));
    }
}
