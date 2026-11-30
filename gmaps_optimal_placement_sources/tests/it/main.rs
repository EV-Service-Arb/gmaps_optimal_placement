mod acs_fixture;
mod geostat_fixture;
mod sweep;
mod tiers;

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::SystemTime};

use gmaps_optimal_placement_core::{Ask, Node, grid::Bbox};
use gmaps_optimal_placement_sources::Held;

/// Answers a test hands in as the host would have bought them, fetched now.
#[derive(Clone, Default)]
struct Answers(Rc<RefCell<HashMap<String, (serde_json::Value, Node)>>>);
impl Answers {
	fn answer(&self, ask: &Ask, answer: serde_json::Value) {
		self.0.borrow_mut().insert(ask.body.clone(), (answer, ask.node));
	}
}
impl Held for Answers {
	fn held(&self, ask: &Ask) -> eyre::Result<Option<(serde_json::Value, SystemTime)>> {
		Ok(self.0.borrow().get(&ask.body).map(|(a, _)| (a.clone(), SystemTime::now())))
	}

	fn nodes(&self, within: Bbox) -> eyre::Result<Vec<Node>> {
		let inside = |n: &Node| (within.lat[0]..=within.lat[1]).contains(&n.at[0]) && (within.lon[0]..=within.lon[1]).contains(&n.at[1]);
		let mut out: Vec<Node> = Vec::new();
		for n in self.0.borrow().values().map(|(_, n)| *n).filter(inside) {
			if !out.contains(&n) {
				out.push(n);
			}
		}
		Ok(out)
	}
}
