//! Asking Google the study's own question, from where a searcher would stand.
//!
//! The inventory sweep restricts to a rectangle, which no searcher stands in — so it says nothing
//! about how far a customer will look. The probe biases a circle around a node instead, and that is
//! the only observation that identifies the distance coefficient.
//!
//! The mask is `places.id,nextPageToken`: both are Text Search Essentials (IDs only), which the
//! free monthly allowance covers. Every attribute joins by id from the inventory already fetched.
use std::time::SystemTime;

use eyre::Result;
use gmaps_optimal_placement_core::{Ask, HeldOut, Node};

use crate::{
	poi::{self, Ranking, Region},
	work::{Kind, Work},
};

pub const MASK: &str = "places.id,nextPageToken";
/// One page of 20. The partial likelihood scores the top 5 and the page's own tail is the
/// denominator, so a second page doubles the call count to lengthen a list nobody's choice turns
/// on — and `SearchTextRequestPerDayPerProject` defaults to 100, which one page per node fits.
const PAGES: usize = 1;

/// The request plan: one search per (node, term). Pure, so the fit can look each one up in the cache
/// without a key.
pub fn plan(nodes: &[Node], terms: &[String], radius_m: f64) -> Vec<(Ranking, Node, serde_json::Value)> {
	let mut out = Vec::with_capacity(nodes.len() * terms.len());
	for node in nodes {
		for term in terms {
			let body = serde_json::json!({
				"textQuery": term,
				"pageSize": 20,
				"locationBias": {"circle": {"center": {"latitude": node.at[0], "longitude": node.at[1]}, "radius": radius_m}},
			});
			out.push((
				Ranking {
					from: Region::Node(node.at, radius_m),
					term: term.clone(),
					ids: Vec::new(),
				},
				*node,
				body,
			));
		}
	}
	out
}

/// One search of the plan, out of what is held.
pub enum Asked {
	/// Its ordering, possibly of nothing, and when it was fetched.
	Held(Ranking, SystemTime),
	/// What buying it asks.
	Lacking(Ask),
}

/// The plan, in its order, out of what the work dir's `Held` holds.
pub fn cached(work: &Work, plan: &[(Ranking, Node, serde_json::Value)]) -> Result<Vec<Asked>> {
	plan.iter()
		.map(|(r, node, body)| {
			let s = poi::search_text(work, body, *node, MASK, PAGES, Kind::Ordering)?;
			Ok(match (s.first, s.lacks) {
				(Some(at), _) => Asked::Held(
					Ranking {
						ids: s.hits.into_iter().map(|(id, ..)| id).collect(),
						..r.clone()
					},
					at,
				),
				(None, Some(ask)) => Asked::Lacking(ask),
				(None, None) => unreachable!("a search with no first page held lacks it"),
			})
		})
		.collect()
}

/// Of each node's `terms` searches in `asked`, the plan's own order, what is held.
pub fn held(asked: &[Asked], terms: usize) -> Vec<HeldOut> {
	asked
		.chunks(terms)
		.map(|node| {
			let mut h = poi::Held::default();
			for a in node {
				h.of(match a {
					Asked::Held(_, at) => Some(*at),
					Asked::Lacking(_) => None,
				});
			}
			h.out(terms)
		})
		.collect()
}

/// What of the plan has been answered, as orderings of something: a study that has never been
/// probed yields nothing, which is how a fit runs on the inventory sweep alone.
pub fn orderings(asked: Vec<Asked>) -> Vec<Ranking> {
	asked
		.into_iter()
		.filter_map(|a| match a {
			Asked::Held(r, _) if !r.ids.is_empty() => Some(r),
			_ => None,
		})
		.collect()
}
