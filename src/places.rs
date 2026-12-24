//! The places worth flying to: what they are called, and where they stand.
//!
//! To add one on the planet, add a line to `SPOTS`. The hint, the ring that points it out, the flight there and the test that
//! flies it all follow from that line.

use glam::DVec3;

use crate::body::{Bodies, Ground};
use crate::flight::{EMBER, MOON, PLANET, SHIP};
use crate::planet::Planet;

/// A place on the planet. Directions are from the planet's middle.
pub struct Spot {
    /// As in "Hold E for the horn".
    pub name: &'static str,
    /// What to look at to choose it. The lander faces it when down, or the highest mountain around if this is the landing.
    pub look: fn(&Planet) -> DVec3,
    /// Where to set down. None: the flattest dry ground near what is looked at.
    pub land: Option<fn(&Planet) -> DVec3>,
    /// Which side to come in from, seen from the landing: how far ahead, and how far to the right. None: over water if there
    /// is some, else with what is looked at ahead.
    pub from: Option<(f64, f64)>,
    /// From higher than 60 km a look at the ground this near to it means it too, metres.
    pub wide: f64,
    /// It is offered up to this height, metres.
    pub below: f64,
}

pub const ANY_HEIGHT: f64 = f64::MAX;

#[rustfmt::skip]
pub const SPOTS: &[Spot] = &[
    // First, because it is where someone from another world comes down.
    Spot { name: "the horn", look: |p| p.site().landmark, land: Some(|p| p.site().landing), from: None, wide: 0.0, below: ANY_HEIGHT },
    // Down the open valley, never through the wall across the water.
    Spot { name: "the mountain lake", look: |p| p.haven().1, land: Some(|p| p.haven().0), from: Some((-1.0, 0.0)), wide: 60_000.0, below: ANY_HEIGHT },
    Spot { name: "the high meadow", look: |p| p.meadow(), land: Some(|p| p.meadow()), from: None, wide: 0.0, below: 60_000.0 },
    // Over the open bay, past the stacks and not between them.
    Spot { name: "the beach", look: |p| p.beach().1, land: Some(|p| p.beach().0), from: Some((0.35, 0.94)), wide: 45_000.0, below: ANY_HEIGHT },
    Spot { name: "the eye of the storm", look: |_| crate::storm::middle(), land: None, from: None, wide: 150_000.0, below: ANY_HEIGHT },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// On the planet, by its line in `SPOTS`.
    Spot(usize),
    Moon,
    Ember,
    Ship,
    /// The planet, from another world.
    Home,
}

impl Place {
    pub const HORN: Self = Self::Spot(0);
    pub const COUNT: usize = SPOTS.len() + 4;

    pub fn all() -> impl Iterator<Item = Self> {
        (0..SPOTS.len()).map(Self::Spot).chain([Self::Moon, Self::Ember, Self::Ship, Self::Home])
    }

    /// Its place in `all`.
    pub fn index(self) -> usize {
        match self {
            Self::Spot(i) => i,
            Self::Moon => SPOTS.len(),
            Self::Ember => SPOTS.len() + 1,
            Self::Ship => SPOTS.len() + 2,
            Self::Home => SPOTS.len() + 3,
        }
    }

    pub fn spot(self) -> Option<&'static Spot> {
        if let Self::Spot(i) = self { SPOTS.get(i) } else { None }
    }

    /// As in "Hold E for the moon".
    pub fn name(self) -> &'static str {
        match self {
            Self::Spot(i) => SPOTS[i].name,
            Self::Moon => "the moon",
            Self::Ember => "the burning world",
            Self::Ship => "the great ship",
            Self::Home => "home",
        }
    }

    /// As in "You can fly to the moon".
    pub fn fly_there(self) -> String {
        if self == Self::Home { "fly home".into() } else { format!("fly to {}", self.name()) }
    }

    /// The world to cross to, by its place in `Bodies::list`. None for places on the planet itself.
    pub fn world(self) -> Option<usize> {
        match self {
            Self::Spot(_) => None,
            Self::Moon => Some(MOON),
            Self::Ember => Some(EMBER),
            Self::Ship => Some(SHIP),
            Self::Home => Some(PLANET),
        }
    }

    pub fn of_world(body: usize) -> Self {
        match body {
            MOON => Self::Moon,
            EMBER => Self::Ember,
            SHIP => Self::Ship,
            _ => Self::Home,
        }
    }

    /// What to look at, in planet space.
    pub fn position(self, bodies: &Bodies) -> DVec3 {
        match self {
            Self::Spot(i) => bodies.planet.point((SPOTS[i].look)(&bodies.planet), 0.0),
            Self::Ship => bodies.ship.berth.position,
            _ => bodies.list()[self.world().unwrap_or(PLANET)].center(),
        }
    }

    /// Whether someone standing or landing at a position is there already.
    pub fn is_at(self, bodies: &Bodies, body: usize, position: DVec3) -> bool {
        match self {
            Self::Spot(i) => {
                let near = |dir: DVec3| bodies.planet.point(dir, 0.0).distance(position) < 4_000.0;
                let spot = &SPOTS[i];
                body == PLANET && (near((spot.look)(&bodies.planet)) || spot.land.is_some_and(|land| near(land(&bodies.planet))))
            }
            Self::Home => body == PLANET,
            _ => self.world() == Some(body),
        }
    }
}

/// A place that can be seen and chosen from where the player is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub place: Place,
    /// Planet space.
    pub at: DVec3,
    /// How large it stands in the sky: radians from its middle to its edge. 0 for a point or a place on the ground.
    pub wide: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::{Player, World, test_bodies};
    use crate::input::Controls;
    use crate::pilot::face;

    const DT: f64 = 1.0 / 30.0;

    /// Turn to a place and wait a moment.
    fn look_at(p: &mut Player, at: DVec3) {
        let world = World::of(test_bodies());
        for _ in 0..60 {
            let look = face(p, (at - p.eye().position).normalize());
            p.step(&world, &Controls { look, ..Default::default() }, DT);
        }
    }

    fn above(mut p: Player, seconds: f64) -> Player {
        for _ in 0..(seconds / DT) as usize {
            p.step(&World::of(test_bodies()), &Controls { climb: 1.0, ..Default::default() }, DT);
        }
        p
    }

    /// Everything in sight is called by its name, and what a mountain hides is not offered.
    #[test]
    fn a_look_at_a_place_finds_its_name() {
        const LAKE: Place = Place::Spot(1);
        use Place::{Ember, Moon, Ship};
        let bodies = test_bodies();
        for (from, start, seen) in [
            ("orbit", Player::in_orbit(&bodies.planet), &[Place::HORN, LAKE, Moon, Ember, Ship][..]),
            ("the horn", above(Player::at_rest(&bodies.planet), 9.0), &[Place::HORN, Moon, Ember, Ship]),
            ("the lake", above(Player::by_the_lake(bodies), 9.0), &[LAKE, Moon, Ember, Ship]),
        ] {
            for place in ALL_ON_THE_PLANET {
                let mut p = start.clone();
                look_at(&mut p, place.position(bodies));
                let expected = seen.contains(&place).then_some(place);
                assert_eq!(p.aimed_at(), expected, "from {from}, looking at {place:?}");
            }
        }
    }

    const ALL_ON_THE_PLANET: [Place; 5] = [Place::HORN, Place::Spot(1), Place::Moon, Place::Ember, Place::Ship];

    /// Standing by the lake, a look at the moon or the amber light is a wish. A look at the lake is not.
    #[test]
    fn someone_on_the_ground_can_wish() {
        let bodies = test_bodies();
        for (place, wish) in [(Place::Moon, true), (Place::Ship, true), (Place::Ember, true), (Place::Spot(1), false), (Place::HORN, false)] {
            let mut p = Player::by_the_lake(bodies);
            look_at(&mut p, place.position(bodies));
            assert_eq!(p.wish(), wish.then_some(place));
        }
        // Not through a tree. The ship stands near enough to be the next guess.
        let mut p = Player::by_the_lake(bodies);
        look_at(&mut p, Place::Moon.position(bodies));
        let eye = p.eye().position;
        let leaves = [(eye + (Place::Moon.position(bodies) - eye).normalize() * 30.0, 8.0)];
        for _ in 0..60 {
            p.step(&World { leaves: &leaves, ..World::of(bodies) }, &Controls::default(), DT);
        }
        assert_eq!(p.wish(), Some(Place::Ship));
    }

    /// The ship can be taken to another world. Its name goes with it, and nothing is left where it was.
    #[test]
    fn the_ship_is_found_where_it_is() {
        let bodies = test_bodies();
        let anchor = bodies.anchors[MOON].position;
        let below = bodies.moon.center() + (anchor - bodies.moon.center()).normalize() * (bodies.moon.radius() + 30_000.0);
        let mut p = Player::flying(bodies, below, (anchor - below).normalize());
        p.moor(bodies, MOON);
        look_at(&mut p, anchor);
        assert_eq!(p.aimed_at(), Some(Place::Ship));
        let mut p = Player::in_orbit(&bodies.planet);
        p.moor(bodies, MOON);
        look_at(&mut p, Place::Ship.position(bodies));
        assert_ne!(p.aimed_at(), Some(Place::Ship));
    }

    /// Taken to the moon, it is pointed out from the planet as the way back, and no longer once the player is there.
    #[test]
    fn the_ship_calls_from_afar() {
        let bodies = test_bodies();
        let calls = |mut p: Player, ship: Option<usize>| {
            if let Some(port) = ship {
                p.moor(bodies, port);
            }
            let at = p.ship().now.map_or(bodies.ship.berth.position, |now| now.position);
            look_at(&mut p, at);
            p.sees(Place::Ship).then(|| p.unvisited().any(|s| s.place == Place::Ship))
        };
        let toward = |from: usize, port: usize| {
            let (center, ship) = (bodies.list()[from].center(), bodies.anchors[port].position);
            let up = (ship - center).normalize();
            Player::flying(bodies, center + up * (bodies.list()[from].radius() + 90_000.0), up)
        };
        assert_eq!(calls(toward(PLANET, MOON), Some(MOON)), Some(true));
        assert_eq!(calls(toward(EMBER, MOON), Some(MOON)), Some(true));
        assert_eq!(calls(toward(MOON, MOON), Some(MOON)), Some(false), "it hangs right there");
        assert_eq!(calls(toward(PLANET, PLANET), None), Some(true), "never been aboard");
    }

    /// From in front of the bay to the burning world and the horn, and from behind the ship to the moon, without touching
    /// the ship.
    #[test]
    fn there_is_a_way_on_from_the_ship() {
        let bodies = test_bodies();
        let world = World::of(bodies);
        for place in [Place::Moon, Place::HORN, Place::Ember] {
            let berth = bodies.ship.berth;
            let gate = bodies.ship.gate;
            let start = berth.outside(if place == Place::Moon { gate * DVec3::new(-1.0, 1.0, 1.0) } else { gate });
            let mut p = Player::flying(bodies, start, (berth.position - start).normalize());
            for _ in 0..200 {
                p.step(&world, &Controls::default(), DT);
            }
            look_at(&mut p, place.position(bodies));
            assert_eq!(p.aimed_at(), Some(place));
            for _ in 0..30 {
                p.step(&world, &Controls { act: true, ..Default::default() }, DT);
            }
            assert_eq!(p.bound_for(), Some(place));
            let expected = p.clone().time_left(bodies);
            let (mut time, mut nearest) = (0.0, f64::MAX);
            while p.on_course() {
                p.step(&world, &Controls::default(), DT);
                nearest = nearest.min(bodies.ship.distance(p.eye().position));
                time += DT;
                assert!(time < 600.0, "never gets to {place:?}");
            }
            println!("{place:?}: {time:.0} s, expected {expected:.0}, {nearest:.0} m from the ship");
            assert!((time - expected).abs() < 1.0, "{time} s instead of {expected}");
            assert!(nearest > 3.0 && p.parked() && place.is_at(bodies, p.body(), p.eye().position), "{place:?}");
        }
    }
}
