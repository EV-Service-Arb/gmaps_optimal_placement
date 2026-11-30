//! The sweep asks each search of each node's tile, and takes the 60 results Google hands back as all
//! there is.
use gmaps_optimal_placement_core::{Category, Country, Excluded, Gcid, Keyword, Node};
use gmaps_optimal_placement_sources::{Frame, Work, poi};

use crate::Answers;

fn plumber() -> Category {
	Category {
		trade: Gcid {
			id: "gcid:plumber".into(),
			name: "plombier".into(),
		},
		country: Country::FR,
		additional: Vec::new(),
		keywords: vec![Keyword {
			text: "plombier".into(),
			weight: Some(1.),
		}],
		excluded: Excluded::default(),
		demand: None,
	}
}

/// Three pages of twenty are all a search of a tile is asked for, full or not.
#[test]
fn a_full_tile_is_asked_no_further() {
	let dir = std::env::temp_dir().join(format!("gmaps_optimal_placement_test_full_{}", std::process::id()));
	if dir.exists() {
		std::fs::remove_dir_all(&dir).unwrap(); // a killed run's
	}
	let held = Answers::default();
	let work = Work::at(&dir, Box::new(held.clone()));
	let frame = Frame {
		center: [45.77, 3.08],
		radius_m: 4000.,
	};
	let nodes: Vec<Node> = [[45.76, 3.07], [45.78, 3.09]]
		.into_iter()
		.map(|at| Node {
			at,
			tile: Frame { center: at, radius_m: 700. }.bbox(),
			step_m: 1400.,
			raw_m: 1400.,
		})
		.collect();
	let mut asked = 0;
	for page in 0..3 {
		let asks = poi::cached(&plumber(), &nodes, &frame, &work).unwrap().asks;
		assert_eq!(asks.len(), nodes.len(), "page {page} is asked of each tile");
		asked += asks.len();
		for (t, a) in asks.iter().enumerate() {
			let places: Vec<_> = (0..20)
				.map(|i| serde_json::json!({"id": format!("{t}-{page}-{i}"), "displayName": {"text": "Plomberie"}, "location": {"latitude": 45.77, "longitude": 3.08}}))
				.collect();
			let token = (page < 2).then(|| format!("{t}-{page}"));
			held.answer(a, serde_json::json!({ "places": places, "nextPageToken": token }));
		}
	}
	let inv = poi::cached(&plumber(), &nodes, &frame, &work).unwrap();
	assert!(inv.asks.is_empty(), "{} more searches after three full pages", inv.asks.len());
	assert_eq!(inv.calls, asked);
	assert_eq!(inv.pois.len(), asked * 20);
	assert!(inv.held.iter().all(|h| (h.asks, h.held) == (1, 1)), "each tile's one first page is held");
	if dir.exists() {
		std::fs::remove_dir_all(&dir).unwrap();
	}
}
