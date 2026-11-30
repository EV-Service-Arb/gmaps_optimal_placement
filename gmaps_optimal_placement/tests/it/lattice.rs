//! Every search of a study is asked from the nodes of a sampling lattice: a city's is the city's own
//! whatever covers it, a point's is anchored on the point. Over the `testing` fixture.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gmaps_optimal_placement::{Region, Work, testing};
use gmaps_optimal_placement_core::{Area, Ask, Country, Cover, Definition, LatLng, Payload, Sampling, Target, payload::PAST};

use crate::{Answers, Dir, plumber};

fn city(place: &str, cover: Cover) -> Area {
	Area::City {
		slug: format!("c{place}"),
		country: Country::FR,
		place: place.into(),
		cover,
		step_m: None,
	}
}

fn point(center: LatLng) -> Area {
	sampled(center, Sampling::Lattice)
}

fn sampled(center: LatLng, sampling: Sampling) -> Area {
	Area::Point {
		slug: "point".into(),
		country: Country::FR,
		center,
		radius_m: testing::RADIUS_M,
		sampling,
		step_m: None,
	}
}

/// Every node's ring, k steps from `at`, asserting it is on one.
fn rings_about(p: &Payload, at: LatLng) -> Vec<usize> {
	let s = p.sampling.step_m;
	p.sampling
		.nodes
		.iter()
		.map(|n| {
			let d = ((n.at[1] - at.lng) * 111_320. * at.lat.to_radians().cos()).hypot((n.at[0] - at.lat) * 111_320.);
			let k = (d / s).round();
			assert!((d - k * s).abs() < 0.1, "{:?} is {d} m from {at:?}, off every ring of {s} m", n.at);
			k as usize
		})
		.collect()
}

struct Fixture {
	dir: Dir,
	held: Answers,
}
impl Fixture {
	fn new(name: &str) -> Self {
		let dir = Dir::new(name);
		testing::fixture(&dir.0).unwrap();
		Self { dir, held: Answers::default() }
	}

	fn work(&self) -> Work {
		Work::at(&self.dir.0, Box::new(self.held.clone()))
	}

	fn asks(&self, def: &Definition) -> Vec<Ask> {
		gmaps_optimal_placement::load(def).unwrap().asks(&self.work()).unwrap()
	}

	fn build(&self, def: &Definition) -> Payload {
		gmaps_optimal_placement::load(def).unwrap().build(&self.work()).unwrap()
	}
}

fn def(area: Area, traded: bool) -> Definition {
	Definition {
		area,
		category: traded.then(plumber),
		target: None,
	}
}

/// The node an ask stands on or restricts to, by its body.
fn node_of(p: &Payload, a: &Ask) -> usize {
	let b: serde_json::Value = serde_json::from_str(&a.body).unwrap();
	p.sampling
		.nodes
		.iter()
		.position(|n| match (&b["locationBias"], &b["locationRestriction"]) {
			(c, serde_json::Value::Null) => c["circle"]["center"] == serde_json::json!({"latitude": n.at[0], "longitude": n.at[1]}),
			(_, r) => r["rectangle"]["low"] == serde_json::json!({"latitude": n.tile.lat[0], "longitude": n.tile.lon[0]}),
		})
		.unwrap_or_else(|| panic!("{} is asked from no node of the study", a.body))
}

/// A city is the place the grid's inhabited cell nearest its point is in.
#[test]
fn a_point_is_in_the_place_of_the_cell_nearest_it() {
	let f = Fixture::new("place_at");
	let p = f.build(&def(city(testing::ROYAT, Cover::Core), false));
	let at = LatLng { lat: p.center[0], lng: p.center[1] };
	assert_eq!(gmaps_optimal_placement::place_at(Country::FR, at, &f.work()).unwrap(), testing::ROYAT);
	let nowhere = LatLng { lat: 45.0, lng: 1.0 };
	assert!(gmaps_optimal_placement::place_at(Country::FR, nowhere, &f.work()).is_err(), "nobody lives near {nowhere:?}");
}

/// Core and Hull of one city stand on the city's one lattice: every tile Core asks, Hull asks too,
/// to the byte.
#[test]
fn core_and_hull_of_one_city_ask_identical_tiles() {
	let f = Fixture::new("covers");
	let (core, hull) = (def(city(testing::CHAMALIERES, Cover::Core), true), def(city(testing::CHAMALIERES, Cover::Hull), true));
	let (a, b) = (f.asks(&core), f.asks(&hull));
	let (pc, ph) = (f.build(&core), f.build(&hull));
	assert!(!a.is_empty(), "nothing is held yet");
	assert_ne!((pc.center, pc.radius_m), (ph.center, ph.radius_m), "two covers frame two circles");
	assert_eq!(pc.sampling.step_m, ph.sampling.step_m);
	let shared: Vec<&Ask> = a.iter().filter(|x| ph.sampling.nodes.iter().any(|n| n.at == pc.sampling.nodes[node_of(&pc, x)].at)).collect();
	assert!(!shared.is_empty(), "the two circles overlap");
	for x in shared {
		assert!(b.contains(x), "a node both stand on is asked differently:\n{x:?}");
	}
}

/// The step is read off how many live inside a city's Core, so a tile holds about as many people
/// wherever it is.
#[test]
fn a_denser_city_gets_a_smaller_step() {
	let f = Fixture::new("density");
	let step = |place| f.build(&def(city(place, Cover::Core), false)).sampling.step_m;
	let (dense, sparse) = (step(testing::CHAMALIERES), step(testing::ROYAT));
	assert!(dense < sparse, "Chamalières steps {dense} m, Royat {sparse} m");
}

/// A city at a step of its own stands on that step, and shares its lattice with no study of the
/// city at the step read off its people.
#[test]
fn a_city_at_a_step_of_its_own_stands_on_it_and_shares_nothing() {
	let f = Fixture::new("stepped");
	let read = city(testing::CHAMALIERES, Cover::Core);
	let Area::City { slug, country, place, cover, .. } = read.clone() else {
		unreachable!("city() is a city")
	};
	let own = Area::City {
		slug,
		country,
		place,
		cover,
		step_m: Some(600),
	};
	let (pr, po) = (f.build(&def(read.clone(), false)), f.build(&def(own.clone(), false)));
	assert_eq!(po.sampling.step_m, 600.);
	assert_ne!(pr.sampling.step_m, 600., "the fixture's read step is another, or this shows nothing");
	assert!(po.sampling.nodes.len() > pr.sampling.nodes.len(), "a finer step stands on more nodes");
	assert!(read.shared());
	assert!(!own.shared());
}

/// A point's lattice is its own: a node stands on the point, wherever it is put.
#[test]
fn a_point_lattice_is_anchored_on_its_own_centre() {
	let f = Fixture::new("anchored");
	for center in [testing::CENTER, LatLng { lat: 45.7812345, lng: 3.0712345 }] {
		let p = f.build(&def(point(center), false));
		assert!(p.sampling.nodes.len() > 4, "a point gets several nodes: {}", p.sampling.nodes.len());
		assert!(
			p.sampling.nodes.iter().any(|n| n.at == [center.lat, center.lng]),
			"no node at {center:?}: {:?}",
			p.sampling.nodes.iter().map(|n| n.at).collect::<Vec<_>>()
		);
	}
}

/// A point on rings stands on a node at its centre and 6k on the ring k steps out, each node's tile a
/// square of one step about it.
#[test]
fn a_rings_point_stands_on_its_centre_and_on_rings_a_step_apart() {
	let f = Fixture::new("rings");
	let center = LatLng { lat: 45.7812345, lng: 3.0712345 };
	let p = f.build(&def(sampled(center, Sampling::Rings), false));
	let ks = rings_about(&p, center);
	let outer = *ks.iter().max().unwrap();
	assert!(outer >= 2, "a point gets several rings: {ks:?}");
	for k in 0..=outer {
		assert_eq!(ks.iter().filter(|&&x| x == k).count(), (6 * k).max(1), "ring {k} of {ks:?}");
	}
	assert!(p.sampling.nodes.iter().any(|n| n.at == [center.lat, center.lng]), "no node at {center:?}");
	for n in &p.sampling.nodes {
		let side = |b: [f64; 2], m: f64| (b[1] - b[0]) * m;
		assert!((side(n.tile.lat, 111_320.) - p.sampling.step_m).abs() < 0.1, "{n:?}");
		assert!((side(n.tile.lon, 111_320. * center.lat.to_radians().cos()) - p.sampling.step_m).abs() < 0.1, "{n:?}");
	}
}

/// A ranking over a point on rings stands on rings about its target, not about the point, out to its
/// radius, and asks from each of those nodes.
#[test]
fn a_ranking_over_rings_is_centred_on_its_target() {
	let f = Fixture::new("rings_target");
	let at = LatLng { lat: 45.7822345, lng: 3.0732345 };
	let ranking = Definition {
		target: Some(Target {
			place_id: "me".into(),
			name: "Plomberie Moi".into(),
			at,
			radius_km: 1,
		}),
		..def(sampled(testing::CENTER, Sampling::Rings), true)
	};
	let asks = f.asks(&ranking);
	let p = f.build(&ranking);
	assert_eq!(p.center, [at.lat, at.lng]);
	assert!(p.sampling.nodes.iter().any(|n| n.at == [at.lat, at.lng]), "no node at the target");
	let ks = rings_about(&p, at);
	assert!(ks.iter().all(|&k| k as f64 * p.sampling.step_m <= 1000.), "{ks:?}");
	assert!(ks.contains(&1), "{ks:?}");
	assert_eq!(asks.len(), p.sampling.nodes.len(), "one term, one search a node");
	for a in &asks {
		node_of(&p, a);
	}
}

/// A ranking asks only from its nodes, as the probe does — ids only, one page, the lattice's bias —
/// and reads its target's place on each page: what is past the page is 20+, and what is not held
/// is nothing. Those orderings are the probe's, so a fit harvests them.
#[test]
fn a_target_study_reads_rank_per_node_from_held_probe_orderings() {
	let f = Fixture::new("target");
	let ranking = Definition {
		target: Some(Target {
			place_id: "me".into(),
			name: "Plomberie Moi".into(),
			at: testing::CENTER,
			radius_km: 1,
		}),
		..def(point(testing::CENTER), true)
	};
	let asks = f.asks(&ranking);
	assert!(asks.len() > 2, "{asks:?}");
	for a in &asks {
		assert_eq!(a.mask, "places.id,nextPageToken", "a ranking asks ids only");
		assert!(a.body.contains("locationBias"), "{}", a.body);
		assert!(!a.body.contains("locationRestriction"), "{}", a.body);
	}
	let lacking = f.build(&ranking);
	assert_eq!(lacking.notice.as_ref().and_then(|n| n.missing), Some(asks.len()));
	assert_eq!(lacking.sampling.nodes.len(), asks.len(), "one term, one search a node");

	let then = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
	f.held.answer(&asks[0], serde_json::json!({"places": [{"id": "other"}, {"id": "me"}]}), then);
	f.held.answer(&asks[1], serde_json::json!({"places": [{"id": "other"}]}), SystemTime::now());
	let p = f.build(&ranking);
	let (n0, n1) = (node_of(&p, &asks[0]), node_of(&p, &asks[1]));
	let rank = p.rank.as_ref().expect("a ranking study carries its ranks");
	assert_eq!(rank.place_id, "me");
	for (n, r) in rank.ranks[0].iter().enumerate() {
		let want = match n {
			_ if n == n0 => Some(2),
			_ if n == n1 => Some(PAST),
			_ => None,
		};
		assert_eq!(*r, want, "node {n}");
	}
	let s = rank.summary(None);
	assert_eq!((s.arp, s.atrp, s.top3), (Some(2.), Some(11.5), Some(0.5)));
	let held = p.sampling.held.as_ref().expect("a ranking reports what it holds");
	assert_eq!((held[n0].asks, held[n0].held, held[n0].oldest_s), (1, 1, Some(1_800_000_000)));
	assert_eq!(held.iter().map(|h| h.held).sum::<usize>(), 2);

	let e = gmaps_optimal_placement::load(&ranking).unwrap().observations(&f.work()).unwrap().expect("two orderings are held");
	let from: Vec<Region> = e.rankings.iter().map(|r| r.from).collect();
	let at = p.sampling.nodes[n0].at;
	assert!(from.iter().any(|r| matches!(r, Region::Node(a, b) if *a == at && *b == p.sampling.bias_m)), "{from:?}");
}

/// A node within a twentieth of a step of one an answer is held from is that one: a study of a point
/// nudged by less asks from the held node, to the byte, and buys nothing it stands on twice.
#[test]
fn a_node_within_a_twentieth_of_a_step_of_a_held_one_is_that_one() {
	let f = Fixture::new("nudged");
	let first = def(point(testing::CENTER), true);
	let shop = serde_json::json!({"places": [{
		"id": "shop",
		"displayName": {"text": "Plomberie"},
		"location": {"latitude": testing::CENTER.lat, "longitude": testing::CENTER.lng},
		"rating": 4.5,
		"userRatingCount": 10,
	}]});
	for a in f.asks(&first) {
		f.held.answer(&a, shop.clone(), SystemTime::now());
	}
	let held = f.build(&first);
	let step = held.sampling.step_m;
	let off = 0.03 * step / 111_320.;
	let nudged = def(
		point(LatLng {
			lat: testing::CENTER.lat + off,
			lng: testing::CENTER.lng + off,
		}),
		true,
	);
	let (p, asks) = (f.build(&nudged), f.asks(&nudged));
	assert_eq!(p.sampling.step_m, step);
	let mut same = 0;
	for n in &p.sampling.nodes {
		let Some(h) = held
			.sampling
			.nodes
			.iter()
			.find(|h| (h.at[0] - n.at[0]).abs() * 111_320. < 0.1 * step && (h.at[1] - n.at[1]).abs() * 111_320. < 0.1 * step)
		else {
			continue;
		};
		assert_eq!((n.at, n.tile), (h.at, h.tile), "a node {off}° off a held one stands apart from it");
		same += 1;
	}
	assert!(same > 4, "{same} of {} nodes are the held lattice's", p.sampling.nodes.len());
	for a in &asks {
		let n = &p.sampling.nodes[node_of(&p, a)];
		assert!(!held.sampling.nodes.iter().any(|h| h.at == n.at), "{} is held, and asked again", a.body);
	}
}

/// What a study holds is reported node by node before anything is bought: the location alone draws
/// its lattice, and a category says how much of each node's first pages is held, and how old.
#[test]
fn sampling_reports_reuse_per_node() {
	let f = Fixture::new("reuse");
	let alone = f.build(&def(city(testing::CHAMALIERES, Cover::Core), false));
	assert!(!alone.sampling.nodes.is_empty(), "the lattice is the location's");
	assert!(alone.sampling.held.is_none(), "with nothing asked of it");

	let traded = def(city(testing::CHAMALIERES, Cover::Core), true);
	let asks = f.asks(&traded);
	let before = f.build(&traded);
	assert_eq!(before.sampling.nodes.len(), alone.sampling.nodes.len(), "a category moves no node");
	let held = before.sampling.held.as_ref().expect("a category asks of every node");
	assert!(held.iter().all(|h| h.held == 0 && h.asks == 1), "one query, nothing held");

	let then = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
	f.held.answer(&asks[0], serde_json::json!({"places": []}), then);
	let after = f.build(&traded);
	let n = node_of(&after, &asks[0]);
	let held = after.sampling.held.as_ref().unwrap();
	assert_eq!((held[n].held, held[n].oldest_s), (1, Some(1_700_000_000)));
	assert_eq!(held.iter().filter(|h| h.held > 0).count(), 1);
}
