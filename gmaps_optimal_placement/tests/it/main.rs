mod clermont;
mod lattice;
mod pull;

use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::SystemTime};

use gmaps_optimal_placement::Held;
use gmaps_optimal_placement_core::{Ask, Category, Country, Demand, Excluded, Gcid, Keyword, Node, grid::Bbox};

/// An answer, when it was fetched, and the node it was asked from.
type Kept = (serde_json::Value, SystemTime, Node);

/// Answers a test hands in as its host would have bought them, each as of when it was fetched.
#[derive(Clone, Default)]
struct Answers(Rc<RefCell<HashMap<String, Kept>>>);
impl Answers {
	fn answer(&self, ask: &Ask, answer: serde_json::Value, at: SystemTime) {
		self.0.borrow_mut().insert(ask.body.clone(), (answer, at, ask.node));
	}
}
impl Held for Answers {
	fn held(&self, ask: &Ask) -> eyre::Result<Option<(serde_json::Value, SystemTime)>> {
		Ok(self.0.borrow().get(&ask.body).map(|(a, at, _)| (a.clone(), *at)))
	}

	fn nodes(&self, within: Bbox) -> eyre::Result<Vec<Node>> {
		let inside = |n: &Node| (within.lat[0]..=within.lat[1]).contains(&n.at[0]) && (within.lon[0]..=within.lon[1]).contains(&n.at[1]);
		let mut out: Vec<Node> = Vec::new();
		for n in self.0.borrow().values().map(|(.., n)| *n).filter(inside) {
			if !out.contains(&n) {
				out.push(n);
			}
		}
		Ok(out)
	}
}

/// A work dir of its own, gone with the test.
struct Dir(PathBuf);
impl Dir {
	fn new(name: &str) -> Self {
		let p = std::env::temp_dir().join(format!("gmaps_optimal_placement_test_{name}_{}", std::process::id()));
		if p.exists() {
			std::fs::remove_dir_all(&p).unwrap(); // a killed run's
		}
		std::fs::create_dir_all(&p).unwrap();
		Self(p)
	}
}
impl Drop for Dir {
	fn drop(&mut self) {
		std::fs::remove_dir_all(&self.0).unwrap();
	}
}

/// One keyword at weight 1, and a demand that is the head count.
fn plumber() -> Category {
	Category {
		trade: Gcid {
			id: "gcid:plumber".into(),
			name: "Plombier".into(),
		},
		country: Country::FR,
		additional: Vec::new(),
		keywords: vec![Keyword {
			text: "plombier".into(),
			weight: Some(1.),
		}],
		excluded: Excluded::default(),
		demand: Some(Demand {
			expr: "ind".into(),
			columns: Vec::new(),
			layers: Vec::new(),
		}),
	}
}
