//! What the browser is handed: the study, already evaluated.
//!
//! The shape lives here rather than beside the CLI because the map reads it back, and the map is
//! wasm — it may not link a single line of I/O.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::grid::Bbox;

/// "20+": past the one page a ranking asks, and what ATRP counts it as.
pub const PAST: u8 = 21;

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Payload {
	pub name: String,
	/// [lat, lon] of the frame's circle, and its radius.
	pub center: [f64; 2],
	pub radius_m: f64,
	pub zoom: u8,
	/// 8 numbers per cell: (lon, lat) SW, SE, NE, NW.
	pub ring: Vec<f64>,
	pub place: Vec<String>,
	pub imputed: Vec<u8>,
	pub layers: Vec<LayerOut>,
	pub sampling: SamplingOut,
	/// Absent when a location was opened without one. Everything above is the location's, comes out
	/// of the statistical archive, and costs nothing to ask for.
	pub trade: Option<Trade>,
	/// A ranking study's: where its target ranks from each node.
	pub rank: Option<RankOut>,
	/// Why the map is less than what was asked for — a spent day of Places quota, or searches the
	/// work dir does not hold and this build would not buy.
	#[serde(default)]
	pub notice: Option<Notice>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Notice {
	pub text: String,
	/// Searches the work dir is missing and nobody bought — at least this many. Set when that is
	/// the reason.
	pub missing: Option<usize>,
}

/// The half of a payload a category decides, and the whole of the half that is billed. One `Option`
/// rather than eight, because a demand surface with no competitors under it is not a state this
/// tool has anything to say about.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Trade {
	/// Catchment decay, metres: [`crate::rank::LAMBDA_M`].
	pub lambda_m: f64,
	/// Competitor pressure, one per cell, over every competitor and every search at the tiers' own
	/// weights: the library's, computed at build.
	pub pressure: Vec<f64>,
	/// None: the category says nothing about demand, and nothing that reads it is offered.
	pub demand: Option<Demand>,
	pub tiers: Vec<TierOut>,
	/// The category's scored keywords, each weighed against its trade's name at 1. `w` is already
	/// scored against them; the what-if needs them because the business it scores does not exist yet.
	pub terms: Vec<TermOut>,
	/// The category's keywords it searches on and does not score.
	pub unweighted: Vec<String>,
	/// The inventory sweep's queries, most competitors on this map first.
	pub queries: Vec<QueryOut>,
	pub pois: Vec<PoiOut>,
	/// Places searches the inventory sweep was answered with — what re-asking it buys again.
	pub searches: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Demand {
	/// The expression itself — the map has no other honest caption for it.
	pub note: String,
	pub values: Vec<f64>,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct TermOut {
	pub text: String,
	pub weight: f64,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct QueryOut {
	pub text: String,
	/// Distinct competitors on the map it returned, over every tile. The queries overlap by design.
	pub hits: usize,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct LayerOut {
	pub name: String,
	pub note: String,
	pub scale: Scale,
	pub values: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct TierOut {
	pub name: String,
	pub weight: f64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct PoiOut {
	#[serde(flatten)]
	pub poi: Poi,
	/// How much this one counts, from `rank`, normalised so the median of its tier is 1.
	pub w: f64,
	/// What the probe saw of this business from each of `SamplingOut::nodes`, and nothing modelled: a
	/// competitor's real reach is lumpy and one radial decay cannot say so. Empty until one of those
	/// nodes was probed, which is what decides whether the map offers an observed coverage layer.
	pub seen: Vec<f64>,
}

/// Whoever is already selling the service. The inventory that produces one is `gmaps_optimal_placement_sources`.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct Poi {
	pub id: String,
	pub name: String,
	pub addr: String,
	pub lat: f64,
	pub lng: f64,
	pub rating: Option<f64>,
	pub n_rev: f64,
	pub kind: String,
	pub kind_label: String,
	pub web: String,
	pub tel: String,
	pub tier: String,
	/// Unix seconds the freshest answer naming it was written. Provenance, like `imputed`: nothing is
	/// evicted, so without it a map drawn from two-year-old competitors looks like one drawn this morning.
	pub fetched_s: u64,
}

/// Where a study's searches are asked from: the nodes of its lattice that it reads.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct SamplingOut {
	pub step_m: f64,
	/// The area names `step_m`; else it is read off the people under it.
	pub own: bool,
	/// The `locationBias` radius a node is asked with: its tile's area, as a circle.
	pub bias_m: f64,
	pub nodes: Vec<NodeOut>,
	/// One per node, of what the study asks from it; absent without a category.
	pub held: Option<Vec<HeldOut>>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct NodeOut {
	/// [lat, lon].
	pub at: [f64; 2],
	/// The square the sweep restricts to.
	pub tile: Bbox,
}

/// Of the searches a study asks from one node — the sweep's first pages, or a ranking's — what is
/// held. The page reads full, partial or no reuse off it against its own age.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct HeldOut {
	pub asks: usize,
	pub held: usize,
	/// Unix seconds the oldest held one was fetched.
	pub oldest_s: Option<u64>,
}

/// Where one business ranks, node by node of `SamplingOut::nodes`.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize)]
pub struct RankOut {
	pub place_id: String,
	pub name: String,
	/// The category's weighted terms, in the order `ranks` is indexed by.
	pub terms: Vec<TermOut>,
	/// Per term, per node: its place on the one page asked, 1 to 20, or [`PAST`]; None where that
	/// search is not held.
	pub ranks: Vec<Vec<Option<u8>>>,
}
impl RankOut {
	/// One rank per node: `term`'s, or with none the terms' weighted average. None where nothing is held.
	pub fn at_nodes(&self, term: Option<usize>) -> Vec<Option<f64>> {
		self.over(term, |r| Some(f64::from(r)))
	}

	pub fn summary(&self, term: Option<usize>) -> Summary {
		let mean = |v: Vec<f64>| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
		let all: Vec<f64> = self.at_nodes(term).into_iter().flatten().collect();
		let found: Vec<f64> = self.over(term, |r| (r < PAST).then_some(f64::from(r))).into_iter().flatten().collect();
		Summary {
			arp: mean(found),
			top3: mean(all.iter().map(|r| f64::from(u8::from(*r <= 3.))).collect()),
			atrp: mean(all),
		}
	}

	/// Per node, the weighted mean of `read` over the terms held there that it reads.
	fn over(&self, term: Option<usize>, read: impl Fn(u8) -> Option<f64>) -> Vec<Option<f64>> {
		let n = self.ranks.first().map_or(0, Vec::len);
		let terms: Vec<(usize, f64)> = match term {
			Some(t) => vec![(t, 1.)],
			None => self.terms.iter().map(|t| t.weight).enumerate().collect(),
		};
		(0..n)
			.map(|node| {
				let (sum, w) = terms
					.iter()
					.filter_map(|&(t, w)| Some((read(self.ranks[t][node]?)?, w)))
					.fold((0., 0.), |(s, ws), (r, w)| (s + r * w, ws + w));
				(w > 0.).then(|| sum / w)
			})
			.collect()
	}
}

/// A ranking's figures, over one term or the weighted average of all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
	/// Over the nodes where it was found.
	pub arp: Option<f64>,
	/// Over every node held, [`PAST`] counted as such.
	pub atrp: Option<f64>,
	/// Share of the nodes held where it is in the top 3.
	pub top3: Option<f64>,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scale {
	/// Rank, not magnitude — these quantities are heavy-tailed and a linear ramp shows one hot pixel.
	Percentile,
	Linear,
}
