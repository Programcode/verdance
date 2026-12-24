//! The shape of the world. See docs/architecture.md for the contract.
//!
//! Big shapes come from grids that rivers have cut (`globe` for the planet, `region` around the landmark).
//! Everything smaller is computed at the point asked for.

pub mod cache;
mod cove;
mod detail;
mod erosion;
mod globe;
mod grid;
mod high;
mod local;
pub(crate) mod noise;
mod pack;
mod peaks;
mod region;
mod site;
#[cfg(test)]
mod tests;

use glam::{DVec2, DVec3};
use globe::Globe;
use detail::{Detail, Roughness};
use noise::{at, hash, smoothstep, unit};
use region::Patch;
use local::Local;

pub const PLANET_RADIUS: f64 = 6_371_000.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Surface {
    pub height: f64,
    /// Height of the water surface here, or `f64::MIN` when dry.
    pub water: f64,
    pub rock: f32,
    pub snow: f32,
    /// 0 where snow never lies to 1 where nothing keeps it off. The shader decides where between.
    pub cold: f32,
    pub sand: f32,
    /// Tree cover, 0 to 1.
    pub forest: f32,
    pub moisture: f32,
    /// Metres from the nearest river's edge, negative in the water. Large when no river is near.
    pub bank: f32,
    /// Height of that river's surface, meaningful within a few hundred metres of it.
    pub river: f64,
    /// 1 on a beach by the sea, where salt and waves keep everything off the sand.
    pub salt: f32,
    /// Metres of sea here as waves feel it, smoother than `water - height`.
    pub shoal: f32,
    /// How far up the belts of the high ranges this is: 0 in the forest at their foot and everywhere else, then through
    /// mossy forest, low twisted trees, tussocks and cushions to 1 on bare rock.
    pub climb: f32,
    /// 0 where it rains enough for a forest floor to 1 in a desert. Always 0 in the landmark's country, whose dry places
    /// have a look of their own.
    pub dry: f32,
}

/// The authored place the trip leads to. All unit directions.
#[derive(Clone, Copy, Debug)]
pub struct Site {
    /// Summit of the ridge.
    pub landmark: DVec3,
    /// Middle of a clearing on the river bank, facing the summit across the water.
    pub landing: DVec3,
    /// Middle of the valley inside the curl of the ridge.
    pub valley: DVec3,
}

pub struct Planet {
    seed: u32,
    site: Site,
    local: Local,
    landing: DVec2,
    /// Unit vector from the clearing towards the summit.
    view: DVec2,
    detail: Detail,
    globe: Globe,
    country: Patch,
    valley: Patch,
    /// Hardness of the rock in the valley, 0 soil to 1 cliff.
    hard: grid::Square,
    /// How dry the ground is, around 0.
    country_dry: grid::Square,
    valley_dry: grid::Square,
    /// The greatest of the snowy ranges.
    range: grid::Square,
    tarns: Vec<peaks::Tarn>,
    pass: peaks::Pass,
    haven: high::Haven,
    /// The beach in the bay and the stack off it.
    beach: (DVec3, DVec3),
    shelf: cove::Shelf,
    brook: high::Brook,
}

/// Local axes at a direction: east, north, up.
pub fn east_north_up(dir: DVec3) -> (DVec3, DVec3, DVec3) {
    let east = DVec3::Y.cross(dir).normalize();
    (east, dir.cross(east), dir)
}

/// The ground at one point, before asking what it is made of.
struct Ground {
    height: f64,
    /// Rise over run.
    slope: f32,
    hard: f32,
    relief: f32,
    /// Metres from the river's edge (negative in the water), or a large number.
    bank: f32,
    river: f64,
    clearing: f32,
    /// 1 in the wet gully from the landing down to the water, and 1 along its sides.
    gully: f32,
    rim: f32,
    /// 1 on a boulder.
    stone: f32,
    /// Level of the mountain lake here, or `f64::MIN`.
    lake: f64,
    /// 1 among the high ranges, see `Planet::carved`.
    carved: f32,
    /// Beach and rock of the bay, 0 to 1.
    beach: f32,
    crag: f32,
    /// How much of the sea floor is the shelf off the bay, where the water lies still.
    shelf: f32,
    /// Metres inland of the sea's edge by the bay.
    inland: Option<f64>,
    /// There, from -1 on an open crest to 1 in a gully or the foot of a valley, and from 0 on the dry side to 1 on the wet one.
    shelter: f32,
    wet: f32,
}

impl Planet {
    pub fn new(seed: u32) -> Self {
        let local = Local::new();
        let rivers = site::rivers(seed);
        let line = &rivers[0];
        let grids = cache::keep(seed, &region::Grids::LAYERS, || region::grow(&globe::Plan::new(seed, local), &local, &rivers, seed).join());
        let grids = region::Grids::split(grids);
        let country = |data, levels| grid::Square::new(region::COUNTRY_N, region::COUNTRY_CELL, data, levels);
        let valley = |data, levels| grid::Square::new(region::VALLEY_N, region::VALLEY_CELL, data, levels);
        let (hard, country_dry, valley_dry) = (valley(grids.hard, 1), country(grids.country_dry, 6), valley(grids.valley_dry, 6));
        let (tarns, pass) = grids.tarns.split_at(4 * peaks::TARNS);
        let pass = peaks::Pass { at: DVec2::new(pass[0] as f64, pass[1] as f64), look: DVec2::new(pass[2] as f64, pass[3] as f64).normalize_or(DVec2::Y) };
        let tarns: Vec<_> = tarns.chunks_exact(4).filter(|t| t[3] > 0.0).map(|t| peaks::Tarn { at: DVec2::new(t[0] as f64, t[1] as f64), level: t[2] as f64, reach: t[3] as f64 }).collect();
        let range = grid::Square::new(peaks::RANGE_N, peaks::RANGE_CELL, grids.range, 6);
        let (globe, (country, valley)) = rayon::join(
            || Globe::new(&grids.globe, &grids.relief, &grids.rain),
            || {
                rayon::join(
                    || Patch::new(region::COUNTRY_N, region::COUNTRY_CELL, grids.country, &rivers),
                    || Patch::new(region::VALLEY_N, region::VALLEY_CELL, grids.valley, &rivers),
                )
            },
        );

        // The clearing sits on the first bend with the summit straight across the water.
        let near = DVec2::new(150.0, 5_790.0);
        let i = (1..line.len()).min_by(|&a, &b| (line[a].at - near).length().total_cmp(&(line[b].at - near).length())).unwrap();
        let side = (line[i].at - line[i - 1].at).normalize().perp();
        let summit = {
            // Highest cell near the authored summit.
            let around = site::on_crest(site::SUMMIT);
            let mut best = (f32::MIN, around);
            for y in -100..=100 {
                for x in -100..=100 {
                    let p = around + DVec2::new(x as f64, y as f64) * 15.0;
                    let h = valley.height.sample(p.x, p.y, 0).0;
                    if h > best.0 {
                        best = (h, p);
                    }
                }
            }
            best.1
        };
        let away = if side.dot(summit - line[i].at) > 0.0 { -side } else { side };
        let landing = line[i].at + away * (line[i].half + 27.0);
        let site = Site {
            landmark: local.to_dir(summit.x, summit.y),
            landing: local.to_dir(landing.x, landing.y),
            valley: local.to_dir(800.0, 2_500.0),
        };
        let haven = high::haven(&tarns, &range, seed);
        let beach = cove::places(seed, |p| local.to_dir(p.x, p.y));
        let beach = (local.to_dir(beach.0.x, beach.0.y), local.to_dir(beach.1.x, beach.1.y));
        let shelf = cove::Shelf::new(|p| local.to_dir(p.x, p.y));
        let brook = high::Brook::new(&range, seed);
        Self { seed, site, local, landing, view: (summit - landing).normalize(), detail: Detail::new(seed), globe, country, valley, hard, country_dry, valley_dry, range, tarns, pass, haven, beach, shelf, brook }
    }

    /// A meadow by a brook where the trees end, high in the snowy range.
    pub fn meadow(&self) -> DVec3 {
        let at = peaks::RANGE_MIDDLE + self.brook.meadow;
        self.local.to_dir(at.x, at.y)
    }

    /// The second place made for landing: the shore of a mountain lake, and the wall across the water as its landmark.
    pub fn haven(&self) -> (DVec3, DVec3) {
        let dir = |p: DVec2| self.local.to_dir(peaks::RANGE_MIDDLE.x + p.x, peaks::RANGE_MIDDLE.y + p.y);
        (dir(self.haven.landing), dir(self.haven.wall))
    }

    /// The third place made for landing: a beach on the horn's coast, and the great stack across the water.
    pub fn beach(&self) -> (DVec3, DVec3) {
        self.beach
    }

    /// Where the shelf off that beach lies, for the water's shader.
    pub fn shelf_shader(&self) -> String {
        self.shelf.shader()
    }

    /// The middles of the lakes in it.
    pub fn lakes(&self) -> Vec<DVec3> {
        self.tarns.iter().map(|t| t.at + peaks::RANGE_MIDDLE).map(|p| self.local.to_dir(p.x, p.y)).collect()
    }

    /// A high saddle in the snowy range to land on, and the way to look from there.
    pub fn pass(&self) -> (DVec3, DVec3) {
        let at = self.pass.at + peaks::RANGE_MIDDLE;
        let spot = self.local.to_dir(at.x, at.y);
        (spot, (self.local.east * self.pass.look.x + self.local.north * self.pass.look.y).reject_from(spot).normalize())
    }

    /// How far the mountains here have been cut by rivers and ice, 0 to 1.
    pub fn carved(&self, dir: DVec3) -> f64 {
        if !self.local.faces(dir) {
            return 0.0;
        }
        let (x, y) = self.local.to_local(dir);
        peaks::away(DVec2::new(x, y)) * self.country.weight(x, y)
    }

    /// The middle of the great snowy range.
    pub fn range(&self) -> DVec3 {
        self.local.to_dir(peaks::RANGE_MIDDLE.x, peaks::RANGE_MIDDLE.y)
    }

    pub fn site(&self) -> &Site {
        &self.site
    }

    /// Metres above sea level along unit direction `dir`. Detail narrower than `min_wavelength` metres is left out.
    pub fn height(&self, dir: DVec3, min_wavelength: f64) -> f64 {
        self.ground(dir, min_wavelength).height
    }

    /// Metres to shift drawn ground sideways, so that the horn of the ridge can hang over. Zero everywhere else.
    /// Draw at `dir * (PLANET_RADIUS + height) + overhang(dir, height)`.
    pub fn overhang(&self, dir: DVec3, height: f64) -> DVec3 {
        if height < 2_000.0 || dir.dot(self.site.landmark) < 0.999_999_9 {
            return DVec3::ZERO;
        }
        let (x, y) = self.local.to_local(dir);
        let c = site::curl(DVec2::new(x, y), height - site::FLOOR);
        self.local.east * c.x + self.local.north * c.y
    }

    fn ground(&self, dir: DVec3, min_wavelength: f64) -> Ground {
        let p = dir * PLANET_RADIUS;
        let (mut x, mut y) = (f64::MAX, f64::MAX);
        let (mut in_country, mut in_valley) = (0.0, 0.0);
        if self.local.faces(dir) {
            (x, y) = self.local.to_local(dir);
            in_country = self.country.weight(x, y);
            if in_country > 0.0 {
                in_valley = self.valley.weight(x, y);
            }
        }

        let far = DVec2::new(x, y) - peaks::RANGE_MIDDLE;
        let in_range = if in_country > 0.0 && in_valley == 0.0 { region::weight(self.range.half(), far.x, far.y) } else { 0.0 };

        let mut height = 0.0;
        let (mut gx, mut gy) = (0.0f32, 0.0f32);
        let mut hard = 0.0f32;
        let relief = self.globe.relief.sample(dir, 0);
        // Grids too fine for this request have nothing to add over their parent.
        let valley_level = grid::level_for(region::VALLEY_CELL, min_wavelength, 8);
        let country_level = grid::level_for(region::COUNTRY_CELL, min_wavelength, 8);
        let use_valley = if valley_level < 6 { in_valley } else { 0.0 };
        let use_country = if country_level < 6 { in_country } else { 0.0 };
        if use_country < 1.0 {
            let level = grid::level_for(9_770.0, min_wavelength, self.globe.height.levels());
            height += self.globe.height.sample(dir, level) as f64 * (1.0 - use_country);
        }
        if use_country > 0.0 && use_valley < 1.0 {
            let w = use_country * (1.0 - use_valley);
            let (mut h, mut a, mut b) = self.country.height.sample(x, y, country_level);
            let level = grid::level_for(peaks::RANGE_CELL, min_wavelength, 8);
            if in_range > 0.0 && level < 6 {
                let (g, c, d) = self.range.sample(far.x, far.y, level);
                let t = in_range as f32;
                (h, a, b) = (h + (g - h) * t, a + (c - a) * t, b + (d - b) * t);
            }
            height += h as f64 * w;
            gx += a * w as f32;
            gy += b * w as f32;
        }
        if use_valley > 0.0 {
            let w = use_country * use_valley;
            let (h, a, b) = self.valley.height.sample(x, y, valley_level);
            height += h as f64 * w;
            gx += a * w as f32;
            gy += b * w as f32;
        }

        if in_valley > 0.0 {
            hard = self.hard.sample(x, y, 0).0 * in_valley as f32;
        }
        let bay = if in_country > 0.0 && in_valley == 0.0 { cove::cove(DVec2::new(x, y), p, (self.local.east, self.local.north), height, min_wavelength, self.seed) } else { None };
        if let Some(b) = &bay {
            height = noise::lerp(height, b.height, b.own);
            gx += (b.slope.x as f32 - gx) * b.own as f32;
            gy += (b.slope.y as f32 - gy) * b.own as f32;
        }
        let mut shelf = 0.0;
        if in_country > 0.0 && in_valley == 0.0 && height < 0.0 {
            (height, shelf) = self.shelf.floor(dir, height);
            (gx, gy) = (gx * (1.0 - shelf as f32), gy * (1.0 - shelf as f32));
        }
        let steep = (gx * gx + gy * gy).sqrt();
        let cliff = hard.max(smooth(0.75, 1.3, steep));

        // The river and its terraces come before the bumps, so the bumps can stay out of the water.
        let mut bank = f32::MAX;
        let mut river = f64::MIN;
        let mut calm = 0.0f32;
        if in_country > 0.0 {
            let mix = |f: fn(&Patch) -> &grid::Square| {
                let v = in_valley as f32;
                let a = if v > 0.0 { f(&self.valley).sample(x, y, 0).0 * v } else { 0.0 };
                (a + if v < 1.0 { f(&self.country).sample(x, y, 0).0 * (1.0 - v) } else { 0.0 }) as f64
            };
            let shore = mix(|f| &f.shore);
            if shore < 4_000.0 {
                let cell = noise::lerp(region::COUNTRY_CELL, region::VALLEY_CELL, in_valley);
                let beach = smoothstep(170.0, 60.0, (DVec2::new(x, y) - self.landing).length());
                let (side, level, half) = (mix(|f| &f.side), mix(|f| &f.level), mix(|f| &f.half));
                // Nothing beside a river lies lower than its water, or it would be flooded.
                if height > 0.0 {
                    let wide = (half * 120.0).min(2_500.0);
                    height += (level + 2.5 - height).max(0.0) * smoothstep(1.6 * wide, wide, shore);
                }
                let (h, b, c) = self.river_bed(p, cell, beach, hard, side, shore, level, half, height, min_wavelength);
                height = noise::lerp(height, h, in_country);
                bank = b;
                river = level;
                calm = c * in_country as f32;
            }
        }

        let mut clearing = 0.0;
        if in_valley > 0.0 {
            let d = DVec2::new(x, y) - self.landing;
            let away = d.length();
            if away < 400.0 {
                let wave = 1.0 + 0.22 * at(p, 45.0, self.seed + 120);
                // Round, with a gap in the trees towards the summit.
                let ahead = d.dot(self.view);
                let across = d.perp_dot(self.view).abs();
                let round = smoothstep(52.0, 30.0, away * wave);
                let gap = smoothstep(30.0, 16.0, across * wave - ahead * 0.10) * smoothstep(-10.0, 10.0, ahead) * smoothstep(260.0, 160.0, ahead);
                clearing = round.max(gap) as f32;
            }
        }

        // Snow settles where the high mountains are not too steep.
        let carved = if in_country > 0.0 { peaks::away(DVec2::new(x, y)) * in_country } else { 0.0 };
        let settled = if carved > 0.0 { carved * smoothstep(3_600.0, 4_200.0, height) * smoothstep(0.85, 0.45, steep as f64) } else { 0.0 };

        let rough = Roughness {
            relief: {
                let wild = 7.0 + 170.0 * relief.powf(1.3);
                // The steeper the face, the taller a bump must be to stand out from it.
                let home = 15.0 + 60.0 * steep.min(1.0) + cliff * (120.0 + 180.0 * (steep - 1.0).clamp(0.0, 5.0));
                // The carving has already given the peaks their shape. What is left to add is broken rock.
                let home = home + (9.0 + 26.0 * steep.min(1.2) + 60.0 * cliff - home) * in_range as f32;
                let r = wild + (home - wild) * in_country as f32;
                let r = r * (1.0 - 0.72 * calm) * (1.0 - 0.5 * clearing);
                // Ocean floors are smooth, and coasts keep a little shape.
                let r = r.min(3.0 + 0.3 * (height as f32).abs()) * (1.0 - 0.8 * shelf as f32) * if height < 0.0 { 0.5 } else { 1.0 };
                // Waves comb the sand flat, and leave the rock its shape.
                r * bay.as_ref().map_or(1.0, |b| 1.0 - (b.own * if b.stack { 1.0 } else { smoothstep(300.0, 60.0, b.inland) } * noise::lerp(0.98, 0.78, smoothstep(0.3, 0.7, b.rocky))) as f32)
            },
            // Cliffs break in big pieces, soil in small ones.
            falloff: 0.84 + 0.28 * cliff,
            ridged: (relief * 0.9).max(cliff).min(0.85),
            country: in_country as f32,
            fine: (in_valley + in_range) as f32,
            finest: if in_range > 0.0 { 170.0 } else { 75.0 },
            buried: 0.9 * settled as f32,
        };
        // On a cliff, neighbouring samples are far apart along the rock. Leave out what would only show as scales.
        let mut lake = f64::MIN;
        // Level of the closest lake, and how far out from its middle this is.
        let mut beside = (0.0, f64::MAX);
        let (mut shelter, mut wet) = (0.0, 0.0);
        if carved > 0.0 {
            // Gullies stay off the shores of the lakes, so that these keep their water.
            let mut calm = smoothstep(40.0, 170.0, far.distance(self.pass.at));
            for t in &self.tarns {
                if far.distance(t.at) < 3.6 * t.reach {
                    let d = t.off(far, self.seed);
                    calm = f64::min(calm, smoothstep(1.5, 2.6, d));
                    if d < beside.1 {
                        beside = (t.level, d);
                    }
                    if d < 1.2 {
                        // Its shore is a bank like any river's.
                        (lake, river, bank) = (t.level, t.level, ((d - 1.0) * t.reach) as f32);
                    }
                }
            }
            let (h, lean) = high::gullies(far, DVec2::new(gx as f64, gy as f64), 1.0 - in_range, min_wavelength, self.seed);
            // Clouds come in on the wind and rain out as they climb. Crests are blown dry, hollows keep warm and damp.
            let mean = self.country.height.sample(x, y, 1).0 as f64;
            let (_, a, b) = self.country.height.sample(x, y, 2);
            let climbing = (DVec2::new(a as f64, b as f64) + 0.4 * DVec2::new(gx as f64, gy as f64)).dot(high::wind());
            wet = smoothstep(-0.20, 0.24, climbing) as f32;
            shelter = (((mean - height) / 150.0).clamp(-1.0, 1.0) * 0.6 + (-h * calm / 22.0).clamp(-1.0, 1.0) * 0.6).clamp(-1.0, 1.0) as f32;
            // Waves have cut the walls of the bay. A little of this gives them flutes.
            let own = calm * carved * bay.as_ref().map_or(1.0, |b| noise::lerp(1.0, 0.05, b.own));
            height += h * own;
            gx += (lean.x * own) as f32;
            gy += (lean.y * own) as f32;
        }
        let (bumps, g) = self.detail.sample(p, dir.as_vec3(), &rough, min_wavelength * (1.0 + 1.6 * cliff as f64));
        height += bumps as f64;
        let (mut sx, mut sy) = (gx, gy);
        if x != f64::MAX {
            sx += g.dot(self.local.east.as_vec3());
            sy += g.dot(self.local.north.as_vec3());
        }
        let mut slope = if x != f64::MAX { (sx * sx + sy * sy).sqrt() } else { g.length() };

        if cliff > 0.02 {
            let (h, s) = self.strata(p, height, cliff * (1.0 - 0.65 * in_range as f32), 1.0 - in_range, min_wavelength);
            height = h;
            slope *= s;
        }
        if beside.1 < 1.7 {
            // Whatever the bumps did, the shore stands higher than the water all the way round.
            let lip = beside.0 + 1.8 * smoothstep(1.0, 1.15, beside.1);
            height += (lip - height).max(0.0) * smoothstep(0.99, 1.04, beside.1) * smoothstep(1.7, 1.4, beside.1);
        }
        if carved > 0.0
            && let Some((away, level, flat)) = self.brook.near(far)
            && flat > 0.0
        {
            // A shallow bed, a step of turf, then a floor that rises gently to the slopes.
            let turf = 0.32 * smoothstep(-0.2, 1.2, away) + 0.03 * away.max(0.0) + 0.35 * at(p, 19.0, self.seed + 172) * smoothstep(2.0, 12.0, away);
            let bed = -0.55 * smoothstep(0.3, -1.6, away);
            let seen = (8.0 / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
            height = noise::lerp(height, level + if away > 0.0 { turf } else { bed * seen }, flat);
            slope *= 1.0 - flat as f32;
            // Cold air gathers on level ground, so no trees stand there.
            shelter += (-1.2 - shelter) * flat as f32;
            if flat > 0.9 {
                (river, bank) = (level, away as f32);
            }
        }
        let mut stone = 0.0;
        if settled > 0.0 && min_wavelength < 12.0 {
            // On the shore made for landing the ground is level and clear.
            let off = far.distance(self.haven.landing);
            if off < 60.0 {
                height = noise::lerp(height, self.haven.level + 2.2, smoothstep(50.0, 24.0, off) * smoothstep(1.0, 1.1, beside.1));
            }
            let own = settled * smoothstep(1.02, 1.12, beside.1);
            let clear = smoothstep(11.0, 24.0, off);
            let (stones, rock) = high::stones(far, min_wavelength, self.seed);
            height += own * (high::drifts(far, min_wavelength, self.seed) * noise::lerp(0.35, 1.0, clear) + stones * clear);
            stone = (rock * own * clear) as f32;
        }
        if in_valley > 0.0 && min_wavelength < 16.0 && bank > -4.0 {
            // Hummocks: old root plates, silted logs, ground that was never levelled.
            let fade = |w: f64| (w / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
            let lumpy = (0.55 + 0.45 * at(p, 85.0, self.seed + 121)) * (1.0 - 0.75 * clearing as f64) * smoothstep(-2.0, 6.0, bank as f64);
            let (a, b) = (at(p, 14.0, self.seed + 122), at(p, 5.5, self.seed + 123));
            height += lumpy * in_valley * (0.55 * (a + 0.35 * a.abs()) * fade(14.0) + 0.22 * b * fade(5.5));
        }
        if in_valley > 0.0 && min_wavelength < 12.0 {
            let stones = (0.10 + 0.9 * smooth(0.02, 0.3, hard) + 0.5 * smooth(14.0, 2.0, bank.abs())) * (1.0 - clearing) * smooth(1.6, 0.7, slope);
            let (h, s) = self.boulders(x, y, stones, min_wavelength);
            height += (h * in_valley as f32) as f64;
            slope = slope.max(s);
            stone = smooth(0.02, 0.12, h) * in_valley as f32;
        }
        let (mut beach, mut crag) = (0.0, 0.0);
        if let Some(b) = &bay {
            (beach, crag) = ((b.sand * b.own) as f32, (b.rocky * b.own) as f32);
            // Whatever the bumps did, no hollow behind the shore lies below the sea.
            if b.inland > 0.0 && !b.stack {
                height = height.max(height + ((0.10 * b.inland).min(0.8) - height).max(0.0) * b.own);
            }
            // Broken rock lies at the foot of the walls and out in the surf.
            let lies = if b.stack { 0.0 } else { 1.0 } * smoothstep(-90.0, -20.0, b.inland) * smoothstep(26.0, 8.0, b.inland) * smoothstep(0.3, 0.8, b.rocky);
            if lies * b.own > 0.0 && min_wavelength < 12.0 {
                let (h, s) = self.boulders(x, y, (2.2 * lies * b.own) as f32, min_wavelength);
                height += h as f64;
                slope = slope.max(s);
                stone = stone.max(smooth(0.02, 0.12, h));
            }
        }
        let (mut gully, mut rim) = (0.0, 0.0);
        if clearing > 0.0 && min_wavelength < 8.0 {
            let d = DVec2::new(x, y) - self.landing;
            let (w, r, rise) = wash(d.dot(self.view), d.perp_dot(self.view), at(p, 5.0, self.seed + 125));
            if w > 0.0 {
                let fade = (8.0 / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
                let rise = rise + 0.05 * at(p, 2.3, self.seed + 126);
                height = noise::lerp(height, height.min(river + rise), w * fade);
                gully = (w * fade) as f32;
            }
            rim = r as f32;
        }
        Ground { height, slope, hard: cliff, relief, bank, river, clearing, gully, rim, stone, lake, carved: carved as f32, beach, shelter, wet, crag, shelf: shelf as f32, inland: bay.as_ref().filter(|b| b.own > 0.99).map(|b| b.inland) }
    }

    /// Channel, gravel bars, banks and terraces. Returns the ground, metres to the water's edge and how level it is here.
    #[allow(clippy::too_many_arguments)]
    fn river_bed(&self, p: DVec3, cell: f64, beach: f64, hard: f32, side: f64, shore: f64, level: f64, half: f64, land: f64, min_wavelength: f64) -> (f64, f32, f32) {
        let size = half / 22.0;
        // The signed distance is sharper beside a stream. Everywhere else only the shore distance is safe: halfway between
        // two streams the side flips, and would pass through zero.
        let dist = noise::lerp(side.abs(), shore + half, smoothstep(60.0, 160.0, half).max(smoothstep(0.8 * cell, 1.8 * cell, shore)));
        // Wavelengths stay fixed: tying one to the width would scramble the pattern, this far from the planet's centre.
        let wave = at(p, 210.0, self.seed + 130);
        let fine = if min_wavelength < 30.0 { at(p, 34.0, self.seed + 131) } else { 0.0 };
        let lake = smoothstep(150.0, 900.0, half);
        let ragged = if lake > 0.0 { lake * noise::fbm(p, 7_000.0, 5, 0.55, self.seed + 132) } else { 0.0 };
        // Keep the line of the river visible a little longer than its true width would allow.
        let half = half.max((0.55 * min_wavelength).min(half * 3.0));
        // Bars build out from one bank while the other is cut.
        // At the clearing the near bank always slopes gently into the pool.
        let bar = smoothstep(-0.25, 0.6, wave * side.signum()).max(beach);
        let edge = half * (1.0 + 0.85 * ragged) + half.min(60.0) * 0.10 * wave - fine * (half * 0.12).min(2.2);
        // Little inlets and spits where the bank is low and soft.
        let seen = |w: f64| (w / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
        let inlets = if beach > 0.0 && (dist - edge).abs() < 30.0 && seen(13.0) > 0.0 {
            beach * smoothstep(30.0, 14.0, (dist - edge).abs()) * (2.3 * seen(13.0) * at(p, 13.0, self.seed + 134) + 1.0 * seen(4.7) * at(p, 4.7, self.seed + 135))
        } else {
            0.0
        };
        let d = dist - edge + inlets;
        let mut h = if d < 0.0 {
            let t = (-d / edge).min(1.0);
            let shallow = noise::lerp(1.0, 0.35, bar * (1.0 - t));
            level - (0.25 + 1.9 * size.min(25.0)) * (1.0 - (1.0 - t) * (1.0 - t)) * shallow
        } else {
            level + noise::lerp(1.7 * (1.0 - (-d / 1.8).exp()), 0.055 * d.min(26.0), bar) + 0.004 * d
        };
        let t = d / size.clamp(0.3, 5.0) + wave * 34.0 + fine * 5.0;
        // Old channels the river has left, now damp hollows.
        let old = at(p, 160.0, self.seed + 133);
        h -= 1.1 * smoothstep(0.0, 0.5, old) * smoothstep(14.0, 24.0, t) * smoothstep(40.0, 30.0, t);
        h -= 1.5 * smoothstep(0.1, 0.5, -old) * smoothstep(62.0, 78.0, t) * smoothstep(106.0, 88.0, t);
        h += 2.3 * smoothstep(34.0, 54.0, t) + 4.6 * smoothstep(128.0, 150.0, t) + 7.5 * smoothstep(255.0, 295.0, t);
        if beach > 0.0 && d > -5.0 && d < 16.0 && seen(6.0) > 0.0 {
            // Hollows that hold water and humps between them.
            let soft = beach * smoothstep(-5.0, -0.5, d) * smoothstep(16.0, 7.0, d);
            h += soft * (0.10 * seen(6.0) * at(p, 6.0, self.seed + 136) + 0.05 * seen(2.1) * at(p, 2.1, self.seed + 137));
        }
        // Seen from afar the channel is narrower than a sample and only the flat remains.
        let wide = (4.0 * half / min_wavelength.max(1.0) - 1.0).clamp(0.0, 1.0);
        h = noise::lerp(level + 2.0, h, wide);
        // The river ends where the sea begins.
        let own = (1.0 - smoothstep(280.0, 560.0, t)) * smoothstep(-6.0, 3.0, land);
        // Terraces are made of silt. Where a brook leaves a cliff, only its bed is cut.
        let own = own * (1.0 - smooth(0.15, 0.5, hard) as f64 * smoothstep(0.0, 25.0, d));
        let h = noise::lerp(land, h, own);
        (h, d as f32, (1.0 - smoothstep(180.0, 420.0, t)) as f32)
    }

    /// Hard and soft beds: turns even slopes into cliffs and ledges. Returns height and how much steeper it became.
    fn strata(&self, p: DVec3, height: f64, hard: f32, small: f64, min_wavelength: f64) -> (f64, f32) {
        let mut h = height;
        let mut steeper = 1.0;
        // Ledges come and go along a cliff.
        let broken = 0.25 + 0.75 * smoothstep(-0.45, 0.35, at(p, 520.0, self.seed + 146));
        for (i, (bed, strength)) in [(230.0, 0.42), (71.0, 0.42), (19.0, 0.6), (6.1, 0.5)].into_iter().take(if small > 0.0 { 4 } else { 2 }).enumerate() {
            // A bed on a cliff is much narrower than it is thick.
            let fade = (bed * if i < 2 { 0.3 } else { 0.45 } / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0);
            if fade == 0.0 {
                break;
            }
            let tilt = at(p, bed * 24.0, self.seed + 140 + i as u32) * 0.9;
            // Beds differ in thickness.
            let t = h / bed + tilt + 0.55 * at(DVec3::new(0.0, tilt * 0.6, h / (bed * 2.3)), 1.0, self.seed + 145);
            let f = t - t.floor();
            // A gentle ledge, then a steep face. Its average is the slope it replaces.
            let face = smoothstep(0.24, 0.76, f);
            // Small ledges break off sooner.
            let own = if i < 2 { broken } else { small * smoothstep(-0.45, 0.15, at(p, bed * 6.0, self.seed + 176 + i as u32)) };
            let k = strength * own * fade * hard as f64;
            h += (face - f) * bed * k;
            let d = if f > 0.24 && f < 0.76 { 2.0 } else { 0.15 };
            steeper *= 1.0 + (d - 1.0) * k as f32;
        }
        (h, steeper)
    }

    /// Half-buried rocks from knee height to house height.
    fn boulders(&self, x: f64, y: f64, density: f32, min_wavelength: f64) -> (f32, f32) {
        let (mut top, mut slope) = (0.0f32, 0.0f32);
        for (i, (cell, chance)) in [(15.0, 0.16), (5.2, 0.24), (1.9, 0.30)].into_iter().enumerate() {
            let fade = (cell * 0.5 / min_wavelength.max(1e-9) - 1.0).clamp(0.0, 1.0) as f32;
            if fade == 0.0 {
                break;
            }
            // Rocks reach at most half a cell, so only the four nearest cells matter.
            let (cx, cy) = ((x / cell - 0.5).floor(), (y / cell - 0.5).floor());
            for (ox, oy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let h = hash((cx + ox) as i32, (cy + oy) as i32, i as i32, self.seed + 150);
                if unit(h) as f32 >= density * chance {
                    continue;
                }
                let u = |k: u32| reroll(h, k);
                let r = cell as f32 * (0.16 + 0.28 * u(1) * u(2));
                let jitter = cell as f32 * 0.5 - r;
                let px = ((x - (cx + ox + 0.5) * cell) as f32 - jitter * (2.0 * u(3) - 1.0)) / r;
                let py = ((y - (cy + oy + 0.5) * cell) as f32 - jitter * (2.0 * u(4) - 1.0)) / r;
                let (s, c) = (u(5) * std::f32::consts::TAU).sin_cos();
                let (a, b) = ((px * c + py * s) * (1.0 + 0.5 * u(6)), (py * c - px * s) * 1.05);
                let d = a * a + b * b;
                if d < 1.0 {
                    let v = r * facets(a, b, u) * fade;
                    if v > top {
                        top = v;
                        slope = 0.4 + 1.6 * d;
                    }
                }
            }
        }
        (top, slope)
    }

    /// How far rain falls short here, 0 to 1. Then how much of that trees feel: the forest around the clearing only turns
    /// paler, and further out it opens. The last number is how much of this is the landmark's own country.
    fn drought(&self, dir: DVec3, p: DVec3, min_wavelength: f64) -> (f32, f32, f32) {
        let (mut short, mut near, mut pale) = (0.0, 1.0, 1.0);
        let mut home = 0.0;
        if self.local.faces(dir) {
            let (x, y) = self.local.to_local(dir);
            home = self.country.weight(x, y);
            if home > 0.0 {
                let away = (DVec2::new(x, y) - self.landing).length();
                (near, pale) = (smoothstep(5_500.0, 15_000.0, away), smoothstep(2_000.0, 6_000.0, away));
                if pale == 0.0 {
                    return (0.0, 0.0, 1.0);
                }
                let of = |grid: &grid::Square| grid.sample(x, y, grid::level_for(grid.cell, min_wavelength, grid.levels.len())).0 as f64;
                let valley = self.valley.weight(x, y);
                short = home * (if valley < 1.0 { of(&self.country_dry) * (1.0 - valley) } else { 0.0 } + if valley > 0.0 { of(&self.valley_dry) * valley } else { 0.0 });
            }
        }
        if home < 1.0 {
            short += (1.0 - home) * region::climate(p, self.seed);
        }
        let short = smoothstep(-0.25, 0.65, short);
        ((short * pale) as f32, (short * near) as f32, home as f32)
    }

    /// What grows on the way up the high ranges, one belt fraying into the next.
    fn belts(&self, p: DVec3, g: &Ground, warmth: f32, min_wavelength: f64, own: f32, s: &mut Surface) {
        // Fingers of each belt reach up the gullies and down the crests. The sun dries one side and leaves the other to the clouds.
        let seen = |w: f64| (w / min_wavelength.max(1.0) - 1.0).clamp(0.0, 1.0);
        let fray = |w: f64, k: u32| if seen(w) > 0.0 { (at(p, w, self.seed + k) * seen(w)) as f32 } else { 0.0 };
        let ragged = 1.5 * fray(640.0, 165) + 1.0 * fray(170.0, 166) + 0.6 * fray(45.0, 167);
        let mild = warmth + 3.4 * g.shelter.max(0.0) + 2.0 * g.shelter.min(0.0) + 2.6 * (g.wet - 0.5) + ragged;
        let climb = ((13.0 - mild) / 18.0).clamp(0.0, 1.0);
        let tall = smooth(0.46, 0.34, climb);
        let low = smooth(0.62, 0.54, climb) - tall;
        let grass = smooth(0.86, 0.74, climb) - tall - low;
        let cushions = 1.0 - tall - low - grass;
        // Roots hold where soil gathers: not on the steepest faces, and longest in the gullies.
        let hold = smooth(1.45, 0.98, g.slope - 0.22 * g.shelter + 0.10 * fray(90.0, 168));
        let dry_side = 1.0 - g.wet;
        let bare = 1.0 - s.snow;
        let open = (s.water <= s.height) as u32 as f32 * smooth(1.0, 6.0, g.bank);
        // On the sunny side the forest thins out into grass.
        let glade = smooth(-0.1, 0.5, fray(330.0, 169) + 0.5 * fray(110.0, 170) + 0.9 * dry_side - 0.62);
        let woods = (tall * (1.0 - 0.75 * glade) + 0.85 * low * (1.0 - 0.9 * glade)) * hold * open * bare * (1.0 - s.sand);
        let damp = tall * (0.62 + 0.30 * g.wet) + low * (0.44 + 0.28 * g.wet) + grass * (0.40 + 0.20 * g.wet) + cushions * (0.42 + 0.16 * g.wet);
        let damp = damp - 0.20 * glade * (tall + low) + 0.12 * g.shelter + 0.10 * fray(120.0, 171);
        let stony = (1.0 - hold).max(cushions * (0.22 + 0.75 * smooth(0.88, 1.0, climb))).max(0.8 * g.stone).max(0.2 * grass * smooth(0.0, -0.8, g.shelter));
        s.climb = climb * own;
        s.forest += (woods.clamp(0.0, 1.0) - s.forest) * own;
        s.rock += (stony.clamp(0.0, 1.0) - s.rock) * own;
        if s.water <= s.height {
            s.moisture += ((damp + 0.25 * smooth(30.0, 3.0, g.bank)).clamp(0.0, 1.0) - s.moisture) * own;
        }
        // Turf grows to the water's edge.
        s.sand *= 1.0 - own * smooth(-0.8, 0.2, g.bank);
    }

    /// Height plus what the ground is made of.
    pub fn surface(&self, dir: DVec3, min_wavelength: f64) -> Surface {
        let g = self.ground(dir, min_wavelength);
        let p = dir * PLANET_RADIUS;
        let h = g.height;
        let patch = at(p, 900.0, self.seed + 160) as f32 * 0.6 + at(p, 5_300.0, self.seed + 161) as f32 * 0.4;
        let small = if min_wavelength < 60.0 { at(p, 60.0, self.seed + 162) as f32 } else { 0.0 };

        let lat = dir.y.abs();
        // Great ranges make their own weather: the higher among their peaks, the more it freezes.
        let frost = if h > 1_200.0 { 6.0 * g.carved as f64 * smoothstep(1_200.0, 3_200.0, h) } else { 0.0 };
        let warmth = 29.0 - 44.0 * (lat * lat) as f32 - 6.3e-3 * h.max(0.0) as f32 + 2.0 * patch - frost as f32;
        let climate = self.globe.rain.sample(dir, 0) + 0.08 * patch;
        let (pale, dry, home) = self.drought(dir, p, min_wavelength);
        let rain = climate - 0.62 * dry * smooth(0.1, 0.5, climate);
        let wet_bank = smooth(60.0, 2.0, g.bank);
        let moisture = noise::lerp(1.0, 0.25, g.beach as f64) as f32 * (rain.min(climate - 0.30 * pale) + 0.35 * wet_bank - 0.18 * g.slope.min(1.5)).clamp(0.0, 1.0);

        // Strips narrower than a sample would show as scattered dots.
        let narrow = |w: f64| (2.0 * w / min_wavelength.max(1.0) - 1.0).clamp(0.0, 1.0) as f32;
        let river = if (g.bank < 10.0 || g.gully > 0.0) && g.river > h { g.river } else { f64::MIN };
        let river = if g.lake > h { river.max(g.lake) } else { river };
        let water = if h < 0.0 { 0.0f64.max(river) } else { river };
        let depth = (water - h).max(0.0) as f32;

        // From far away a slope reads gentler than it is, so expect less of it.
        let blur = smooth(30.0, 3_000.0, min_wavelength as f32);
        let bare = smooth(0.95 - 0.55 * blur, 1.55 - 0.85 * blur, g.slope + 0.16 * small + 0.12 * patch);
        let high = smooth(5.0, -2.0, warmth);
        // Fallen rock below cliffs keeps trees off in tongues.
        let scree = smooth(0.42, 0.62, g.slope + 0.35 * small + 0.25 * patch) * smooth(0.01, 0.12, g.hard);
        let rock = bare.max(scree * 0.9).max(0.85 * g.stone).max(g.hard * smooth(0.35, 0.8, g.slope)).max(high * 0.75 * smooth(0.12, 0.45, g.slope + 0.2 * g.relief));
        // Wind keeps the tops of stones clear.
        let swept = 1.0 - 0.9 * g.stone * g.carved;
        let snow = smooth(-0.5, -5.0, warmth + 2.0 * small) * smooth(1.5, 0.8, g.slope) * swept;
        let cold = ((2.0 - warmth - small) / 18.0).clamp(0.0, 1.0) * swept;
        let beach = smooth(7.0, 2.5, h as f32 + 2.0 * small) * smooth(0.25, 0.1, g.slope) * (h > -30.0) as u32 as f32 * narrow(140.0);
        let bar = smooth(1.5, 0.7, (h - g.river).min(1e6) as f32) * smooth(40.0, 20.0, g.bank) * narrow(30.0);
        // The green comes down to the water in tongues, and creeps over what the river leaves alone.
        let tongue = if min_wavelength < 18.0 && bar > 0.0 {
            smooth(0.05, 0.36, at(p, 9.0, self.seed + 163) as f32 + 0.35 * at(p, 3.0, self.seed + 164) as f32) * smooth(2.0, 7.0, g.bank)
        } else {
            0.4 * smooth(2.0, 7.0, g.bank)
        };
        let bar = (bar * (1.0 - 0.9 * tongue.max(g.rim))).max(smooth(0.25, 0.7, g.gully));
        // Waves wash the foot of the rocks bare.
        let spray = g.crag * smooth(4.6, 2.6, h as f32 + small);
        let rock = rock.max(0.95 * spray);
        let shoal = match g.inland {
            Some(s) if h < 0.0 => noise::lerp(-h, cove::shoal(-s), smoothstep(0.1, 1.2, -h)) as f32,
            _ => -h as f32,
        };
        // The reef takes the swell, so no waves run through the water behind it.
        let shoal = shoal + 40.0 * g.shelf;
        let desert = smooth(0.24, 0.12, climate) * smooth(8.0, 14.0, warmth);
        let beach = (beach * (1.0 - g.crag)).max(g.beach);
        let sand = beach.max(bar).max(desert * (1.0 - 0.8 * rock)) * (1.0 - snow);
        let trees = smooth(0.32, 0.55, rain + 0.10 * small) * smooth(2.0, 8.0, warmth + 2.0 * small);
        let hold = smooth(1.35, 0.75, g.slope) * (1.0 - 0.85 * rock);
        let dry = smooth(1.5, 7.0, g.bank) * smooth(0.6, 2.0, h as f32) * (depth == 0.0) as u32 as f32;
        let forest = trees * hold * dry * (1.0 - g.clearing) * (1.0 - snow) * (1.0 - beach) * (1.0 - g.crag * smooth(8.0, 5.0, h as f32 + small)) * (0.92 + 0.25 * patch).min(1.0);
        // Where it is cool the plants of the wet forest do no better than where it is dry.
        let cool = 0.7 * smooth(8.0, 2.0, warmth);
        let parched = (1.0 - home) * smooth(0.46, 0.18, rain).max(cool) * smooth(-5.0, -1.0, warmth) * (1.0 - g.carved as f32) * (1.0 - forest.clamp(0.0, 1.0));
        let mut s = Surface { height: h, water, rock: rock.min(1.0), snow, cold, sand, forest: forest.clamp(0.0, 1.0), moisture: moisture.max(if depth > 0.0 { 1.0 } else { 0.0 }), bank: g.bank, river: g.river, climb: 0.0, salt: g.beach.max(spray), shoal, dry: parched };
        let own = g.carved * smooth(500.0, 1_100.0, h as f32);
        if own > 0.0 {
            self.belts(p, &g, warmth - 2.0 * patch, min_wavelength, own, &mut s);
        }
        s
    }
}

/// The `k`th random number, 0 to 1, of a thing with hash `h`.
fn reroll(h: u32, k: u32) -> f32 {
    unit((h ^ k.wrapping_mul(0x9e37_79b9)).wrapping_mul(0x85eb_ca6b).rotate_left(13).wrapping_mul(0xc2b2_ae35)) as f32
}

/// Height of a broken rock of radius 1, somewhere within that circle. `u` gives its random numbers.
fn facets(a: f32, b: f32, u: impl Fn(u32) -> f32) -> f32 {
    // Broken faces around a tilted top, all inside a low dome so the edge always meets the ground.
    let d = a * a + b * b;
    let mut v = 0.38 + 0.34 * u(7) + 0.30 * (u(8) - 0.5) * a + 0.24 * (u(9) - 0.5) * b;
    for k in 0..5 {
        let (s, c) = ((k as f32 + 0.7 * u(10 + k)) * (std::f32::consts::TAU / 5.0)).sin_cos();
        let steep = 0.8 + 1.9 * u(15 + k);
        v = v.min((0.50 + 0.32 * u(20 + k) - a * c - b * s) * steep);
    }
    v.min(1.5 * (1.0 - d)).max(0.0)
}

/// A shallow gully that rain and floods washed from the landing down to the river, towards the summit. Takes metres
/// ahead and to the right of the landing and a bit of noise. Returns how much the ground belongs to it, how much to the
/// green along its sides, and metres its floor lies above the river.
fn wash(ahead: f64, right: f64, noise: f64) -> (f64, f64, f64) {
    let length = smoothstep(4.0, 8.5, ahead) * smoothstep(44.0, 36.0, ahead);
    if length == 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let middle = noise::lerp(3.4, -1.0, smoothstep(8.0, 32.0, ahead)) + 1.5 * (ahead * 0.27).sin();
    let half = noise::lerp(2.6, 6.5, smoothstep(5.0, 22.0, ahead)) + 1.2 * noise;
    let off = (right - middle).abs();
    // Two pools stand in it, as high as the river.
    let pool = |a: f64, r: f64, long: f64, wide: f64| {
        let q = DVec2::new((ahead - a) / long, (right - r) / wide).length() + 0.35 * noise;
        smoothstep(1.15, 0.45, q)
    };
    let pools = pool(10.5, 4.0, 3.0, 3.2).max(pool(19.0, 0.8, 4.6, 4.4));
    let floor = noise::lerp(0.42, 0.10, smoothstep(7.0, 30.0, ahead));
    let own = smoothstep(half + 2.2, half - 0.6, off).max(pools);
    let rim = smoothstep(half - 0.2, half + 1.2, off) * smoothstep(half + 6.0, half + 2.5, off);
    (own * length, rim * length, noise::lerp(floor, -0.16, pools))
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
