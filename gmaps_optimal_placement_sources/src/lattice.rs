//! Where a study's searches are asked from: the nodes of a square lattice, one step apart, or of
//! rings a step apart about its origin (docs/rings.typ). The sweep restricts to the tile of one step
//! around a node; the probe and a ranking stand on the node itself.
//!
//! The step is read off population, so a tile holds about [`PEOPLE_PER_NODE`] people. A city's
//! lattice is its own — square, origin at its centre, step off its Core circle — whatever the study,
//! so every study of that city asks the same tiles.
use eyre::{Result, ensure};
use gmaps_optimal_placement_core::{Area, Cover, Definition, Sampling, grid::Bbox};

use crate::{Frame, GridSource, Work, frame::M_PER_DEG, grid};

/// About what one tile holds: under the 60 results a search hands back in a dense centre.
pub const PEOPLE_PER_NODE: f64 = 10_000.;
/// Of a city's people, inside each cover.
const CORE: f64 = 0.8;
const HULL: f64 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lattice {
	/// [lat, lon].
	origin: [f64; 2],
	step_m: f64,
	sampling: Sampling,
}
impl Lattice {
	pub fn step_m(&self) -> f64 {
		self.step_m
	}

	/// The `locationBias` radius: a tile's area, as a circle, to the decimetre it is asked with.
	pub fn bias_m(&self) -> f64 {
		(self.step_m / std::f64::consts::PI.sqrt() * 10.).round() / 10.
	}

	/// Every node whose tile meets `frame`.
	pub fn covering(&self, frame: &Frame) -> Vec<Node> {
		self.about(frame, 1).into_iter().filter(|n| frame.meets(n.tile)).collect()
	}

	/// Every node inside `frame`.
	pub fn within(&self, frame: &Frame) -> Vec<Node> {
		self.about(frame, 0).into_iter().filter(|n| frame.contains(n.at)).collect()
	}

	/// Every node over `frame`, `pad` more steps out.
	fn about(&self, frame: &Frame, pad: i64) -> Vec<Node> {
		match self.sampling {
			Sampling::Lattice => self.span(frame, pad).map(|(i, j)| self.node(i, j)).collect(),
			Sampling::Rings => {
				let reach = Frame { center: self.origin, radius_m: 0. }.distance_m(frame.center) + frame.radius_m;
				let rings = (reach / self.step_m).ceil() as i64 + pad;
				(0..=rings).flat_map(|k| (0..(6 * k).max(1)).map(move |j| self.on_ring(k, j))).collect()
			}
		}
	}

	/// Node indices over `frame`'s bbox, `pad` more on each side, south to north, west to east.
	fn span(&self, frame: &Frame, pad: i64) -> impl Iterator<Item = (i64, i64)> {
		let (dlat, dlon) = self.deg();
		let b = frame.bbox();
		let idx = |v: f64, o: f64, d: f64| ((v - o) / d).floor() as i64;
		let (j0, j1) = (idx(b.lat[0], self.origin[0], dlat) - pad, idx(b.lat[1], self.origin[0], dlat) + 1 + pad);
		let (i0, i1) = (idx(b.lon[0], self.origin[1], dlon) - pad, idx(b.lon[1], self.origin[1], dlon) + 1 + pad);
		(j0..=j1).flat_map(move |j| (i0..=i1).map(move |i| (i, j)))
	}

	/// Node (i, j): `i` steps east and `j` north of the origin, flat around it. Every coordinate is
	/// the origin plus a whole number of half steps, rounded to 1e-7° (a centimetre): the request body
	/// is the cache key, so two hosts have to write the same bytes, and two neighbouring tiles share
	/// an edge to the bit.
	fn node(&self, i: i64, j: i64) -> Node {
		let (dlat, dlon) = self.deg();
		let r = |v: f64| (v * 1e7).round() / 1e7;
		let lat = |k: i64| r(self.origin[0] + k as f64 * dlat / 2.);
		let lon = |k: i64| r(self.origin[1] + k as f64 * dlon / 2.);
		Node {
			at: [lat(2 * j), lon(2 * i)],
			tile: Bbox {
				lat: [lat(2 * j - 1), lat(2 * j + 1)],
				lon: [lon(2 * i - 1), lon(2 * i + 1)],
			},
		}
	}

	/// Node `j` of ring `k`: `k` steps out, at `j` sixths of a turn over `k` from east, flat around the
	/// origin. Its tile is one step square about it, rounded as [`Self::node`]'s are.
	fn on_ring(&self, k: i64, j: i64) -> Node {
		let (dlat, dlon) = self.deg();
		let r = |v: f64| (v * 1e7).round() / 1e7;
		let turn = std::f64::consts::TAU * j as f64 / (6 * k).max(1) as f64;
		let (lat, lon) = (self.origin[0] + k as f64 * turn.sin() * dlat, self.origin[1] + k as f64 * turn.cos() * dlon);
		Node {
			at: [r(lat), r(lon)],
			tile: Bbox {
				lat: [r(lat - dlat / 2.), r(lat + dlat / 2.)],
				lon: [r(lon - dlon / 2.), r(lon + dlon / 2.)],
			},
		}
	}

	/// One step, in degrees of latitude and of longitude.
	fn deg(&self) -> (f64, f64) {
		(self.step_m / M_PER_DEG, self.step_m / (M_PER_DEG * self.origin[0].to_radians().cos()))
	}
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
	/// [lat, lon].
	pub at: [f64; 2],
	pub tile: Bbox,
}

/// What a study stands on: the circle it frames — a ranking's is its target's surroundings — and the
/// lattice it asks from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
	pub frame: Frame,
	pub lattice: Lattice,
}

/// Out of the grid alone, which is the same under one vintage on every host.
pub fn ground(def: &Definition, source: GridSource, vintage: u16, work: &Work) -> Result<Ground> {
	let ranked = def.target.as_ref().map(|t| Frame {
		center: [t.at.lat, t.at.lng],
		radius_m: f64::from(t.radius_km) * 1000.,
	});
	let people_in = |frame: &Frame| -> Result<f64> {
		let g = grid::load(source, vintage, frame.bbox(), work)?;
		let people = &g.columns[source.people(vintage)?];
		Ok(g.cells.iter().zip(people).filter(|(c, _)| frame.contains(centre(&c.ring))).map(|(_, p)| p).sum())
	};
	Ok(match &def.area {
		Area::City { place, cover, .. } => {
			let cells = grid::city(source, vintage, place, work)?;
			let total: f64 = cells.iter().map(|(_, p)| p).sum();
			ensure!(total > 0., "nobody lives in place {place:?}");
			let r6 = |v: f64| (v * 1e6).round() / 1e6;
			let mean = |k: usize| r6(cells.iter().map(|(at, p)| at[k] * p).sum::<f64>() / total);
			let at = [mean(0), mean(1)];
			let core = Frame {
				center: at,
				radius_m: holding(&cells, at, CORE * total),
			};
			let rho = people_in(&core)? / core.area_m2();
			Ground {
				frame: match (ranked, cover) {
					(Some(frame), _) => frame,
					(None, Cover::Core) => core,
					(None, Cover::Hull) => hull(&cells, HULL * total),
				},
				lattice: Lattice {
					origin: at,
					step_m: step(rho),
					sampling: Sampling::Lattice,
				},
			}
		}
		Area::Point { center, radius_m, sampling, .. } => {
			let area = Frame {
				center: [center.lat, center.lng],
				radius_m: *radius_m,
			};
			let rho = people_in(&area)? / area.area_m2();
			// several nodes in the circle however few live in it
			let most = ((radius_m / 2. / 100.).floor() * 100.).max(100.);
			let frame = ranked.unwrap_or(area);
			Ground {
				frame,
				lattice: Lattice {
					origin: match sampling {
						Sampling::Lattice => area.center,
						Sampling::Rings => frame.center,
					},
					step_m: step(rho).min(most),
					sampling: *sampling,
				},
			}
		}
	})
}

/// [`PEOPLE_PER_NODE`] at density `rho` (people per m²), to 100 m.
fn step(rho: f64) -> f64 {
	((PEOPLE_PER_NODE / rho).sqrt() / 100.).round().max(1.) * 100.
}

/// The smallest radius about `at` whose cells hold `people`, to the metre above.
fn holding(cells: &[([f64; 2], f64)], at: [f64; 2], people: f64) -> f64 {
	let probe = Frame { center: at, radius_m: 0. };
	let mut d: Vec<(f64, f64)> = cells.iter().map(|(c, p)| (probe.distance_m(*c), *p)).collect();
	d.sort_by(|a, b| a.0.total_cmp(&b.0));
	let mut acc = 0.;
	for (dist, p) in d {
		acc += p;
		if acc >= people {
			return dist.ceil();
		}
	}
	unreachable!("the cells hold everyone, and {people} is a share of them")
}

/// The smallest circle holding `people`, its centre searched coarse to fine: a 9 × 9 net over the
/// cells' extent, then 5 × 5 about the best, halving until the step is under 20 m.
fn hull(cells: &[([f64; 2], f64)], people: f64) -> Frame {
	let (lo, hi) = cells.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), (c, _)| {
		([lo[0].min(c[0]), lo[1].min(c[1])], [hi[0].max(c[0]), hi[1].max(c[1])])
	});
	let r6 = |v: f64| (v * 1e6).round() / 1e6;
	let at = |c: [f64; 2]| Frame {
		center: [r6(c[0]), r6(c[1])],
		radius_m: holding(cells, [r6(c[0]), r6(c[1])], people),
	};
	let mut d = [(hi[0] - lo[0]) / 8., (hi[1] - lo[1]) / 8.];
	let net = |mid: [f64; 2], d: [f64; 2], k: i32| (-k..=k).flat_map(move |y| (-k..=k).map(move |x| [mid[0] + f64::from(y) * d[0], mid[1] + f64::from(x) * d[1]]));
	let best = |c: &mut dyn Iterator<Item = [f64; 2]>| c.map(at).min_by(|a, b| a.radius_m.total_cmp(&b.radius_m)).expect("a net is never empty");
	let mut out = best(&mut net([(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.], d, 4));
	while d[0] * M_PER_DEG >= 20. {
		d = [d[0] / 2., d[1] / 2.];
		out = best(&mut net(out.center, d, 2));
	}
	out
}

/// [lat, lon] of a cell's ring.
fn centre(ring: &[[f64; 2]; 4]) -> [f64; 2] {
	let (lon, lat) = ring.iter().fold((0., 0.), |(x, y), p| (x + p[0] / 4., y + p[1] / 4.));
	[lat, lon]
}
