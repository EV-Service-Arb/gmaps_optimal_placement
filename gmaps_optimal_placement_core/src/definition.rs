//! A study as its host defines it: an area and a category, addressed by the SHA-256 of their
//! canonical form; and the searches a study lacks, which its host buys for a pull.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use crate::payload::Scale;

/// The one Places request a study is built from.
pub const SEARCH_TEXT: &str = "https://places.googleapis.com/v1/places:searchText";

/// Of a [`Area::Point`].
pub const MAX_RADIUS_M: f64 = 50_000.;

/// Of an area's own lattice step; one is a whole number of [`STEP_UNIT_M`].
pub const MAX_STEP_M: u32 = 10_000;
pub const STEP_UNIT_M: u32 = 100;

/// A [`SEARCH_TEXT`] a study lacks: its host buys it, and keys it by [`SEARCH_TEXT`] and `body`.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
	/// `X-Goog-FieldMask`.
	pub mask: String,
	/// Sent verbatim: it is the key.
	pub body: String,
	/// Kept beside the answer, never in its key.
	pub node: Node,
}

/// Where a search is asked from: a node of a sampling lattice.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
	/// [lat, lon].
	pub at: [f64; 2],
	/// The square the sweep restricts to.
	pub tile: crate::grid::Bbox,
	pub step_m: f64,
	/// The step before it was rounded to [`STEP_UNIT_M`].
	pub raw_m: f64,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
	pub area: Area,
	/// None is the area on its own: the grid's layers, and not one billed call.
	pub category: Option<Category>,
	/// A ranking study: where one business ranks for the category's terms, node by node of the
	/// area's sampling. Asked with the category's terms, so it needs one.
	pub target: Option<Target>,
}
impl Definition {
	/// Fails on the first field the conductor could not have handed in.
	pub fn check(&self) -> Result<(), Invalid> {
		let ensure = |ok: bool, why: String| if ok { Ok(()) } else { Err(Invalid(why)) };
		let a = &self.area;
		let slug = a.slug();
		ensure(
			!slug.is_empty() && slug.len() <= 64 && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
			format!("area slug {slug:?} is not [a-z0-9-]{{1,64}}"),
		)?;
		if let Some(s) = a.step_m() {
			ensure(
				s > 0 && s <= MAX_STEP_M && s % STEP_UNIT_M == 0,
				format!("step_m {s} is not a multiple of {STEP_UNIT_M} m up to {MAX_STEP_M} m"),
			)?;
		}
		match a {
			Area::City { place, .. } => ensure(
				!place.is_empty() && place.bytes().all(|b| b.is_ascii_alphanumeric()),
				format!("place {place:?} is not a code of the grid's place column"),
			)?,
			Area::Point { center, radius_m, .. } => {
				center.check()?;
				ensure(
					radius_m.is_finite() && *radius_m > 0. && *radius_m <= MAX_RADIUS_M,
					format!("radius_m {radius_m} is not a distance up to {MAX_RADIUS_M} m"),
				)?;
			}
		}
		if let Some(t) = &self.target {
			ensure(self.category.is_some(), format!("the ranking of {:?} has no category to take its terms from", t.name))?;
			ensure(!t.place_id.is_empty() && !t.name.trim().is_empty(), format!("target {t:?} names no place"))?;
			t.at.check()?;
			ensure(t.radius_km > 0, format!("the ranking of {:?} reaches no ground", t.name))?;
		}
		let Some(c) = &self.category else { return Ok(()) };
		ensure(c.country == a.country(), format!("category {}·{} applied to an area in {}", c.trade.name, c.country, a.country()))?;
		c.check()
	}

	/// What a study is regardless of how its host ordered a set.
	pub fn canonical(mut self) -> Self {
		self.category = self.category.map(Category::canonical);
		self
	}

	/// SHA-256 of the canonical form, hex: the study's address, since one slug or one category can
	/// be redefined under the same name.
	pub fn id(&self) -> String {
		sha256(&self.clone().canonical())
	}

	/// `<trade>·<CC>·<slug>`, then `·<target> <r> km` for a ranking; the slug alone without a category.
	pub fn name(&self) -> String {
		match (&self.category, &self.target) {
			(Some(c), None) => format!("{}·{}·{}", c.trade.name, c.country, self.area.slug()),
			(Some(c), Some(t)) => format!("{}·{}·{}·{} {} km", c.trade.name, c.country, self.area.slug(), t.name, t.radius_km),
			(None, _) => self.area.slug().to_owned(),
		}
	}
}

/// Keywords in [`keywords`]' form, each weight positive and finite.
pub fn weighed(k: &[Keyword]) -> Result<(), Invalid> {
	let texts: Vec<String> = k.iter().map(|k| k.text.clone()).collect();
	ensure(keywords(&texts)? == texts, "keywords are not as a category stores them".to_owned())?;
	for k in k {
		if let Some(w) = k.weight {
			ensure(weight(w), format!("the keyword {:?} weighs {w}", k.text))?;
		}
	}
	Ok(())
}

/// The trade's name as a keyword: the term every other is weighed against.
pub fn trade_keyword(trade: &Gcid) -> Result<String, Invalid> {
	Ok(keywords(std::slice::from_ref(&trade.name))?.remove(0))
}

/// Where a study stands. Its searches are asked from the nodes of a sampling lattice
/// (docs/ARCHITECTURE.md, Held, and a pull).
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Area {
	/// A commune, by the code the grid's place column names it with. Its lattice is the city's alone,
	/// so every study of it shares what any of them bought, unless it is at a step of its own.
	City {
		slug: String,
		country: Country,
		place: String,
		cover: Cover,
		/// None: read off the people under it.
		#[serde(default, skip_serializing_if = "Option::is_none")]
		step_m: Option<u32>,
	},
	/// A circle named by hand, on a lattice of its own that nothing else shares.
	Point {
		slug: String,
		country: Country,
		center: LatLng,
		radius_m: f64,
		sampling: Sampling,
		/// None: read off the people under it.
		#[serde(default, skip_serializing_if = "Option::is_none")]
		step_m: Option<u32>,
	},
}
impl Area {
	/// Whether its lattice is a city's own, which every study of the city asks the same tiles of; a
	/// study of one that is not is sold at the host's premium.
	pub fn shared(&self) -> bool {
		matches!(self, Self::City { step_m: None, .. })
	}

	pub fn step_m(&self) -> Option<u32> {
		match self {
			Self::City { step_m, .. } | Self::Point { step_m, .. } => *step_m,
		}
	}

	pub fn slug(&self) -> &str {
		match self {
			Self::City { slug, .. } | Self::Point { slug, .. } => slug,
		}
	}

	pub fn country(&self) -> Country {
		match self {
			Self::City { country, .. } | Self::Point { country, .. } => *country,
		}
	}
}

/// The circle a city study frames, out of the city's people.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize, strum::Display)]
#[serde(rename_all = "lowercase")]
pub enum Cover {
	/// About the city's centre: the smallest radius holding 80 % of its people.
	Core,
	/// About any centre: the smallest circle holding 90 % of its people.
	Hull,
}

/// How a point's nodes are laid out.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sampling {
	/// A square lattice anchored on the centre.
	Lattice,
	/// A node on the centre, a ranking's on its target, and 6k on the ring k steps out (docs/rings.typ).
	Rings,
}

/// The business a ranking study follows, and how far from it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
	/// Places' id.
	pub place_id: String,
	pub name: String,
	pub at: LatLng,
	/// Its rank is read at every node this close to `at`.
	pub radius_km: u8,
}

/// A trade set up for a country: everything a study of it reads, whichever area it is applied to.
/// Its competitors are tiered by which of its Google categories' searches found them, first match
/// wins (docs/ARCHITECTURE.md, Placement).
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
	/// Tier 1, what its searches return, and the weight of 1 the rest is weighed against: searched by
	/// its name and by each keyword. Its name is what a study is called by.
	pub trade: Gcid,
	pub country: Country,
	/// A tier each after the trade's, in this order: what the search of its exact name returns.
	pub additional: Vec<Additional>,
	/// [`keywords`]' form, the trade's name among them at weight 1.
	pub keywords: Vec<Keyword>,
	pub excluded: Excluded,
	/// None: no demand surface, and nothing that reads one.
	pub demand: Option<Demand>,
}
impl Category {
	/// Keywords are a set; the additional categories' order is not, as first match wins.
	fn canonical(mut self) -> Self {
		self.keywords.sort_by(|a, b| a.text.cmp(&b.text));
		self
	}

	/// SHA-256 of the canonical form, hex: one setting of a trade, told apart from its others.
	pub fn id(&self) -> String {
		sha256(&self.clone().canonical())
	}

	/// Fails on the first field a study of it could not be built from.
	pub fn check(&self) -> Result<(), Invalid> {
		let c = self;
		let named = format!("category {}·{}", c.trade.name, c.country);
		let googles: Vec<&Gcid> = std::iter::once(&c.trade).chain(c.additional.iter().map(|x| &x.google)).collect();
		ensure(googles.len() <= 10, format!("{named} carries {} additional Google categories, not ≤ 9", c.additional.len()))?;
		for (i, g) in googles.iter().enumerate() {
			ensure(g.id.starts_with("gcid:") && g.id.len() > 5, format!("Google category {:?} is not a gcid", g.id))?;
			ensure(!g.name.trim().is_empty(), format!("Google category {} has no name", g.id))?;
			ensure(!googles[..i].iter().any(|o| o.id == g.id), format!("{named} carries {} twice", g.id))?;
		}
		for x in &c.additional {
			ensure(weight(x.weight), format!("{named}'s {} weighs {}", x.google.id, x.weight))?;
		}
		weighed(&c.keywords)?;
		let own = trade_keyword(&c.trade)?;
		ensure(
			c.keywords.iter().any(|k| k.text == own && k.weight == Some(1.)),
			format!("{named} does not carry its trade's name {own:?} as a keyword at weight 1"),
		)?;
		c.excluded.check()?;
		c.demand.as_ref().map_or(Ok(()), Demand::check)
	}
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Keyword {
	pub text: String,
	/// What ranking for it is worth against the trade's name; None: scanned, not scored.
	pub weight: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Additional {
	pub google: Gcid,
	/// A competitor of its tier against one of the trade's.
	pub weight: f64,
}

/// Places the sweep turns up that are never competitors, checked before any tier.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Excluded {
	/// Lowercase; a place whose name holds one.
	pub words: Vec<String>,
	/// Places types (`hardware_store`); a place whose primary type is one.
	pub types: Vec<String>,
}
impl Excluded {
	pub fn check(&self) -> Result<(), Invalid> {
		for (i, w) in self.words.iter().enumerate() {
			ensure(!w.is_empty() && *w == w.trim().to_lowercase(), format!("the excluded word {w:?} is not trimmed lowercase"))?;
			ensure(!self.words[..i].contains(w), format!("the word {w:?} is excluded twice"))?;
		}
		for (i, t) in self.types.iter().enumerate() {
			ensure(
				!t.is_empty() && t.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
				format!("the excluded type {t:?} is not a Places type"),
			)?;
			ensure(!self.types[..i].contains(t), format!("the type {t:?} is excluded twice"))?;
		}
		Ok(())
	}
}

/// What the country's grid means to the trade, per cell.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Demand {
	/// Over the grid's columns and `columns`.
	pub expr: String,
	/// Derived before `expr` reads them, in order.
	pub columns: Vec<Column>,
	/// Heat layers the trade adds to the country's.
	pub layers: Vec<Layer>,
}
impl Demand {
	pub fn check(&self) -> Result<(), Invalid> {
		ensure(!self.expr.trim().is_empty(), "the demand is empty".to_owned())?;
		for (i, col) in self.columns.iter().enumerate() {
			let ident = col.name.bytes().next().is_some_and(|b| b.is_ascii_lowercase()) && col.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
			ensure(ident, format!("the column {:?} is not [a-z][a-z0-9_]*", col.name))?;
			ensure(!col.expr.trim().is_empty(), format!("the column {} is empty", col.name))?;
			ensure(!self.columns[..i].iter().any(|o| o.name == col.name), format!("the column {} is derived twice", col.name))?;
		}
		for (i, l) in self.layers.iter().enumerate() {
			ensure(
				!l.name.trim().is_empty() && !l.expr.trim().is_empty(),
				format!("the layer {:?} has no name or no expression", l.name),
			)?;
			ensure(!self.layers[..i].iter().any(|o| o.name == l.name), format!("the layer {} is added twice", l.name))?;
		}
		Ok(())
	}
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
	pub name: String,
	pub expr: String,
}

#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
	pub name: String,
	pub expr: String,
	pub scale: Scale,
	pub note: String,
}

/// One of Google's Business Profile categories, named in the country's language.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Gcid {
	pub id: String,
	pub name: String,
}

/// ISO 3166-1 alpha-2, of the countries a base is compiled in for.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize, strum::Display, strum::EnumString, strum::VariantArray)]
#[schemars(rename = "BaseCountry")]
pub enum Country {
	FR,
	US,
}

#[cfg_attr(feature = "ts", derive(tsify::Tsify))]
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct LatLng {
	pub lat: f64,
	pub lng: f64,
}
impl LatLng {
	fn check(&self) -> Result<(), Invalid> {
		ensure((-90. ..=90.).contains(&self.lat) && (-180. ..=180.).contains(&self.lng), format!("{self:?} is not on the globe"))
	}
}

/// A definition its host could not have handed in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invalid(pub String);
impl std::fmt::Display for Invalid {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.0)
	}
}
impl std::error::Error for Invalid {}

/// A category's keywords as stored: each trimmed, its inner whitespace one space, lowercased, at
/// most 80 chars; at most 50, none twice. A keyword names no city: the grid point is the location,
/// and a city term is one location's own.
pub fn keywords(raw: &[String]) -> Result<Vec<String>, Invalid> {
	let mut out: Vec<String> = Vec::with_capacity(raw.len());
	for typed in raw {
		let k = typed.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
		ensure(!k.is_empty(), "a keyword is not empty".to_owned())?;
		ensure(k.chars().count() <= 80, format!("{k:?} is over 80 characters"))?;
		ensure(!out.contains(&k), format!("{typed:?} is the keyword {k:?} twice"))?;
		out.push(k);
	}
	ensure(out.len() <= 50, format!("{} keywords: a category takes 50", out.len()))?;
	Ok(out)
}

fn sha256(v: &impl Serialize) -> String {
	let bytes = serde_json::to_vec(v).expect("a definition serialises");
	Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn weight(w: f64) -> bool {
	w.is_finite() && w > 0.
}

fn ensure(ok: bool, why: String) -> Result<(), Invalid> {
	if ok { Ok(()) } else { Err(Invalid(why)) }
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A study's address is its definition's: one that moves is every work dir's studies keyed anew.
	#[test]
	fn a_study_keeps_its_address() {
		let def = Definition {
			area: Area::City {
				slug: "lyon".into(),
				country: Country::FR,
				place: "69123".into(),
				cover: Cover::Core,
				step_m: None,
			},
			category: Some(Category {
				trade: Gcid {
					id: "gcid:plumber".into(),
					name: "Plombier".into(),
				},
				country: Country::FR,
				additional: vec![],
				keywords: vec![
					Keyword {
						text: "plombier".into(),
						weight: Some(1.),
					},
					Keyword {
						text: "fuite d'eau".into(),
						weight: None,
					},
				],
				excluded: Excluded::default(),
				demand: None,
			}),
			target: None,
		};
		def.check().unwrap();
		assert_eq!(def.id(), PINNED);
	}

	const PINNED: &str = "4cc3bc70159218af26bb878954a44af415fcde498a6e7bac9bc617a93725072d";
}
