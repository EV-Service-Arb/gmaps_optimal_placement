#![doc = include_str!("../README.md")]
use std::{
	cell::RefCell,
	rc::{Rc, Weak},
};

use gmaps_optimal_placement_core::{
	HeldOut, LatLng, Model, Payload,
	model::{Ages, HAZE, LEVELS, LayerRef, LayerSpec, Selection, Summary, TradeLayer, categories, fmt, haze, layer_id, ramp, world_x, world_y},
	payload::{PAST, Scale},
};
use js_sys::Function;
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::*;

use crate::scene::Scene;

mod scene;

/// Full, partial and no reuse. No blue: that is the pressure field's.
const REUSE: [&str; 3] = ["#3fb950", "#d29922", "#9aa0a6"];

/// A node a study asks nothing of: the location on its own.
const UNASKED: &str = "#ffffff";
/// Ranks 1–3, 4–10, 11–20 and 20+.
const BADGE: [&str; 4] = ["#1a7f37", "#bf8700", "#e8710a", "#cf222e"];
type Hooks = (
	Closure<dyn Fn(f64, f64, f64, f64)>,
	Closure<dyn Fn(usize)>,
	Closure<dyn Fn(f64, f64) -> Option<String>>,
	Closure<dyn Fn(f64, f64)>,
);
/// What the host is told: what the shown payload is (on every `show`), what is drawn in view, why the
/// map is less than asked, and where a mark was left, whether or not a study is shown.
#[derive(Serialize, Tsify)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum Event {
	Data(Option<Summary>),
	Legend(Box<Legend>),
	Notice(Notice),
	Mark(LatLng),
	/// A competitor's dot was clicked: its index in `Payload.trade.pois`.
	Competitor(usize),
}

/// What is drawn in view. `cells` 0, `levels` null and `in_view` 0 are each a layer that draws
/// nothing.
#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Legend {
	pub heat: Option<Heat>,
	pub pressure: Option<Pressure>,
	pub competitors: Option<Competitors>,
	/// How old the answers naming the competitors shown are, as of the study's `show`; null without
	/// one shown.
	pub ages: Option<Ages>,
	/// The sampling lattice drawn; null while it is off.
	pub grid: Option<Grid>,
	/// A ranking study's figures, over the term `rank_term` picked.
	pub rank: Option<Ranking>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Grid {
	pub step_m: f64,
	/// The area names its step; else it is read off the people under it.
	pub own: bool,
	pub nodes: usize,
	/// Nodes whose asks are all held and none older than `older`, some, and none; null without a
	/// category.
	pub reuse: Option<[usize; 3]>,
	/// The colour of each of those three.
	pub colors: [String; 3],
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Ranking {
	pub name: String,
	pub terms: Vec<String>,
	/// Into `terms`; null is their weighted average.
	pub term: Option<usize>,
	pub arp: Option<String>,
	pub atrp: Option<String>,
	pub top3: Option<String>,
	/// Nodes held, and nodes asked.
	pub held: usize,
	pub nodes: usize,
	/// The badges' buckets, best first: 1–3, 4–10, 11–20, 20+.
	pub colors: [String; 4],
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Heat {
	/// A `Summary.layers[].id`.
	pub id: String,
	pub name: String,
	pub note: String,
	pub scale: Scale,
	pub stops: Vec<String>,
	pub cells: usize,
	pub ticks: Option<Vec<String>>,
	/// The competitor a coverage layer is about.
	pub focus: Option<String>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Pressure {
	pub stops: Vec<String>,
	pub note: String,
	pub levels: Option<Vec<Level>>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Level {
	pub q: f64,
	pub value: String,
}

#[derive(Clone, Deserialize, PartialEq, Serialize, Tsify)]
pub struct Competitors {
	pub in_view: usize,
}

/// Why the map is less than asked; a null `text` clears it.
#[derive(Serialize, Tsify)]
pub struct Notice {
	text: Option<String>,
	missing: Option<usize>,
}

#[wasm_bindgen]
pub struct Overlay {
	inner: Rc<RefCell<Inner>>,
}
#[wasm_bindgen]
impl Overlay {
	#[wasm_bindgen(constructor)]
	pub fn new(#[wasm_bindgen(unchecked_param_type = "google.maps.Map")] map: JsValue, #[wasm_bindgen(unchecked_param_type = "(event: Event) => void")] emit: Function) -> Overlay {
		let inner = Rc::new_cyclic(|me: &Weak<RefCell<Inner>>| {
			let (v, p, h, m) = (me.clone(), me.clone(), me.clone(), me.clone());
			let on_view = Closure::<dyn Fn(f64, f64, f64, f64)>::new(move |w, s, e, n| {
				let Some(inner) = v.upgrade() else { return };
				run(&inner, |i| {
					i.scene.view([w, s, e, n]);
					i.repaint()
				});
			});
			let on_poi = Closure::<dyn Fn(usize)>::new(move |at: usize| {
				let Some(inner) = p.upgrade() else { return };
				run(&inner, |i| {
					i.focus = at;
					let mut out = i.repaint();
					out.push(Event::Competitor(at));
					out
				});
			});
			let on_hover = Closure::<dyn Fn(f64, f64) -> Option<String>>::new(move |lat, lng| {
				let inner = h.upgrade()?;
				inner.borrow().hint([lat, lng])
			});
			let on_mark = Closure::<dyn Fn(f64, f64)>::new(move |lat, lng| {
				let Some(inner) = m.upgrade() else { return };
				run(&inner, |_| vec![Event::Mark(LatLng { lat, lng })]);
			});
			let scene = Scene::attach(
				&map,
				on_view.as_ref().unchecked_ref(),
				on_poi.as_ref().unchecked_ref(),
				on_hover.as_ref().unchecked_ref(),
				on_mark.as_ref().unchecked_ref(),
			);
			RefCell::new(Inner {
				scene,
				emit,
				model: None,
				noticed: false,
				heat: None,
				tune: Tune::default(),
				now_s: 0.,
				field: false,
				focus: 0,
				dots: false,
				grid: true,
				older_s: None,
				rank_term: None,
				pulling: None,
				hide_imputed: false,
				legend: None,
				hooks: Some((on_view, on_poi, on_hover, on_mark)),
			})
		});
		Overlay { inner }
	}

	/// A payload as placement wrote it, or none to take the study off the map. One that does not
	/// parse or build a model is a notice. `pulled` is a pull's answer: one carrying a notice was
	/// stopped part-way, and leaves the map on the study it had.
	pub fn show(&self, payload: Option<String>, pulled: bool) {
		run(&self.inner, |i| {
			let Some(payload) = payload else {
				return i.apply(None);
			};
			let built = serde_json::from_str::<Payload>(&payload)
				.map_err(|e| format!("the payload did not parse — {e}"))
				.and_then(|p| Model::try_new(p).map_err(|e| format!("{e:#}")));
			match built {
				Err(e) => vec![i.notice(Some(&e), None)],
				Ok(m) => match (&m.payload.notice, pulled) {
					(Some(n), true) => vec![i.notice(Some(&format!("nothing was replaced — {}", n.text)), n.missing)],
					(n, _) => {
						let mut out: Vec<Event> = match n {
							Some(n) => vec![i.notice(Some(&n.text), n.missing)],
							None => i.noticed.then(|| i.notice(None, None)).into_iter().collect(),
						};
						out.extend(i.apply(Some(Rc::new(m))));
						out
					}
				},
			}
		});
	}

	/// The heat layer by its `Summary.layers` id, or none. An id the shown study lacks is the host's mistake.
	pub fn heat(&self, id: Option<String>) -> Result<(), JsError> {
		if let Some(id) = &id
			&& !self.inner.borrow().model.as_ref().is_some_and(|m| m.layers().iter().any(|l| layer_id(&l.name) == *id))
		{
			return Err(JsError::new(&format!("the shown study offers no layer {id:?}")));
		}
		run(&self.inner, |i| {
			i.heat = id;
			i.repaint()
		});
		Ok(())
	}

	/// A tier, search or kind the shown study lacks is the host's mistake.
	pub fn tune(&self, #[wasm_bindgen(unchecked_param_type = "Tune")] t: JsValue) -> Result<(), JsError> {
		let t = String::from(js_sys::JSON::stringify(&t).map_err(|e| JsError::new(&format!("tune: {e:?}")))?);
		let tune: Tune = serde_json::from_str(&t).map_err(|e| JsError::new(&format!("tune({t}): {e}")))?;
		if let Some(t) = self.inner.borrow().model.as_ref().and_then(|m| m.traded()) {
			let all = t.selection();
			let terms: Vec<String> = t.trade.terms.iter().map(|x| x.text.clone()).collect();
			for (asked, known, what) in [
				(tune.tiers.clone(), &all.tiers, "tier"),
				(tune.terms.clone(), &terms, "search"),
				(tune.kinds.clone(), &all.kinds, "kind"),
			] {
				if let Some(stray) = asked.iter().flatten().find(|k| !known.contains(k)) {
					return Err(JsError::new(&format!("tune: the shown study has no {what} {stray:?}, only {known:?}")));
				}
			}
		}
		run(&self.inner, |i| {
			i.tune = tune;
			i.place_dots();
			i.repaint()
		});
		Ok(())
	}

	pub fn pressure(&self, on: bool) {
		run(&self.inner, |i| {
			i.field = on;
			i.repaint()
		});
	}

	pub fn competitors(&self, on: bool) {
		run(&self.inner, |i| {
			i.dots = on;
			i.place_dots();
			i.repaint()
		});
	}

	/// The sampling lattice: each node's tile and the node, coloured by what of it is held.
	pub fn grid(&self, on: bool) {
		run(&self.inner, |i| {
			i.grid = on;
			i.repaint()
		});
	}

	/// How old, in seconds, a held answer may be and still count as reused; null: any.
	pub fn older(&self, secs: Option<f64>) {
		run(&self.inner, |i| {
			i.older_s = secs;
			i.repaint()
		});
	}

	/// The term a ranking's badges read, by `Legend.rank.terms` index; null: their weighted average. One
	/// past the shown study's terms is the host's mistake.
	#[wasm_bindgen(js_name = rankTerm)]
	pub fn rank_term(&self, term: Option<usize>) -> Result<(), JsError> {
		if let Some(t) = term
			&& !self.inner.borrow().model.as_ref().and_then(|m| m.payload.rank.as_ref()).is_some_and(|r| t < r.terms.len())
		{
			return Err(JsError::new(&format!("the shown study ranks on no term {t}")));
		}
		run(&self.inner, |i| {
			i.rank_term = term;
			i.repaint()
		});
		Ok(())
	}

	/// A pull under way: each node's searches answered and asked, in pairs, by `Payload.sampling.nodes`
	/// index; null once it ends. A node it asks of is badged with both, coloured by how far along it is.
	pub fn pulling(&self, nodes: Option<Vec<u32>>) -> Result<(), JsError> {
		let drawn = self.inner.borrow().model.as_ref().map_or(0, |m| m.payload.sampling.nodes.len());
		if let Some(n) = &nodes
			&& n.len() != 2 * drawn
		{
			return Err(JsError::new(&format!("pulling: {} numbers for {drawn} nodes, two apiece", n.len())));
		}
		run(&self.inner, |i| {
			i.pulling = nodes;
			i.repaint()
		});
		Ok(())
	}

	pub fn opacity(&self, x: f64) {
		self.inner.borrow().scene.opacity(x);
	}

	/// Each cell as transparent as it is low on the ramp, under the opacity.
	pub fn fade(&self, on: bool) {
		self.inner.borrow().scene.fade(on);
	}

	#[wasm_bindgen(js_name = hideImputed)]
	pub fn hide_imputed(&self, on: bool) {
		run(&self.inner, |i| {
			i.hide_imputed = on;
			i.scene.hide_imputed(on);
			i.repaint()
		});
	}

	pub fn dispose(&self) {
		let mut i = self.inner.borrow_mut();
		i.scene.detach();
		i.hooks = None;
	}
}

/// `tune()`'s argument: which of the marks are shown — the dots, the counts and the ages. Each a list
/// of those shown; null: every one.
#[derive(Clone, Default, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct Tune {
	/// By `Summary.trade.tiers[].name`.
	#[serde(default)]
	tiers: Option<Vec<String>>,
	/// The searches a mark is sized on, by `Summary.trade.terms[].text`.
	#[serde(default)]
	terms: Option<Vec<String>>,
	/// The Places kinds, by `Summary.trade.categories[].kind`.
	#[serde(default)]
	kinds: Option<Vec<String>>,
}

struct Inner {
	scene: Scene,
	emit: Function,
	model: Option<Rc<Model>>,
	/// Whether the notice on screen is the shown study's, so the payload after it can clear it.
	noticed: bool,
	heat: Option<String>,
	tune: Tune,
	/// Unix seconds of the study's `show`, which the ages are read as of.
	now_s: f64,
	field: bool,
	/// Which competitor the coverage layers are about. The loudest until one is clicked.
	focus: usize,
	dots: bool,
	grid: bool,
	older_s: Option<f64>,
	rank_term: Option<usize>,
	/// Of a pull under way, each node's searches answered and asked, in pairs.
	pulling: Option<Vec<u32>>,
	hide_imputed: bool,
	legend: Option<Legend>,
	/// Kept alive while attached: `paint.js` calls them on settle, on a dot's click, under the cursor
	/// and on a right click.
	hooks: Option<Hooks>,
}
impl Inner {
	/// What the cell under the cursor says; nothing off the study, or over a hidden cell.
	fn hint(&self, at: [f64; 2]) -> Option<String> {
		let m = self.model.as_ref()?;
		Some(m.tooltip(m.cell_at(at, self.hide_imputed)?))
	}

	fn notice(&mut self, text: Option<&str>, missing: Option<usize>) -> Event {
		self.noticed = text.is_some();
		Event::Notice(Notice {
			text: text.map(str::to_owned),
			missing,
		})
	}

	fn apply(&mut self, model: Option<Rc<Model>>) -> Vec<Event> {
		let changed = match (&model, &self.model) {
			(Some(a), Some(b)) => !Rc::ptr_eq(a, b),
			(a, b) => a.is_some() != b.is_some(),
		};
		self.scene.show(model.iter().cloned().collect());
		if changed {
			self.focus = 0;
			self.rank_term = None;
			self.pulling = None; // of another lattice, until the host says
			self.now_s = js_sys::Date::now() / 1000.;
		}
		self.model = model;
		if self
			.heat
			.as_ref()
			.is_some_and(|h| !self.model.as_ref().is_some_and(|m| m.layers().iter().any(|l| layer_id(&l.name) == *h)))
		{
			self.heat = None;
		}
		self.place_dots();
		let mut out = vec![Event::Data(self.model.as_ref().map(|m| Summary::of(m)))];
		self.legend = None; // a new study's legend is said even when it reads the same
		out.extend(self.repaint());
		out
	}

	/// The payload's selection under `tune`; `None` without a trade.
	fn selection(&self, m: &Model) -> Option<Selection> {
		let t = m.traded()?;
		let mut sel = t.selection();
		if let Some(on) = &self.tune.tiers {
			sel.tiers.retain(|t| on.contains(t));
		}
		if let Some(on) = &self.tune.terms {
			sel.terms = t.trade.terms.iter().map(|x| on.contains(&x.text)).collect();
		}
		if let Some(on) = &self.tune.kinds {
			sel.kinds.retain(|k| on.contains(k));
		}
		Some(sel)
	}

	/// Coloured by Google category, as gop's own map colours them, so the panel's category list is
	/// a legend for what is on the map; what the selection hides off it.
	fn place_dots(&self) {
		let Some((t, sel)) = self.model.as_ref().filter(|_| self.dots).and_then(|m| Some((m.traded()?, self.selection(m)?))) else {
			self.scene.dots("[]");
			return;
		};
		let cats = categories(t.trade);
		self.scene.dots(&scene::dots(t, &sel, |p| {
			cats.iter().find(|c| c.kind == p.poi.kind).expect("the list was built from these same pois").color.clone()
		}));
	}

	fn repaint(&mut self) -> Vec<Event> {
		let Some(m) = self.model.clone() else {
			self.scene.heat(None);
			self.scene.field(None);
			self.scene.grid("[]");
			self.scene.draw();
			return self.say(Legend {
				heat: None,
				pressure: None,
				competitors: None,
				ages: None,
				grid: None,
				rank: None,
			});
		};
		let (grid, rank) = self.lattice(&m);
		let spec: Option<LayerSpec> = m.layers().into_iter().find(|l| Some(layer_id(&l.name)) == self.heat);
		let values: Vec<f64> = match spec.as_ref().map(|s| s.source) {
			None => vec![0.; m.n()],
			Some(LayerRef::Study(i)) => m.layer(i).to_vec(),
			Some(LayerRef::Trade(t)) => m.traded().expect("a model offers trade layers only with a trade").values(t, self.focus).into_owned(),
		};
		let heat = [values.as_slice()];
		self.scene.heat(spec.as_ref().map(|s| (heat.as_slice(), s.scale)));
		let press = m.traded().filter(|_| self.field).map(|t| [t.trade.pressure.as_slice()]);
		self.scene.field(press.as_ref().map(|p| p.as_slice()));
		let Some(drawn) = self.scene.draw() else { return Vec::new() };

		let heat = spec.zip(drawn.heat).map(|(s, (ticks, cells))| {
			let focus = matches!(s.source, LayerRef::Trade(TradeLayer::Share | TradeLayer::Seen))
				.then(|| Some(m.payload.trade.as_ref()?.pois.get(self.focus)?.poi.name.clone()))
				.flatten();
			Heat {
				id: layer_id(&s.name),
				name: s.name,
				note: s.note,
				scale: s.scale,
				stops: (0..=10)
					.map(|q| {
						let c = ramp(q as f64 / 10.);
						format!("rgb({:.0},{:.0},{:.0})", c[0], c[1], c[2])
					})
					.collect(),
				cells,
				ticks: (cells > 0).then(|| ticks.map(fmt).to_vec()),
				focus,
			}
		});
		let pressure = press.map(|_| Pressure {
			stops: (0..=4).map(|q| format!("rgba({},{},{},{:.3})", HAZE[0], HAZE[1], HAZE[2], haze(q as f64 / 4.))).collect(),
			note: "Competitor pressure, as a percentile among the cells in view.".to_owned(),
			levels: drawn.levels.map(|l| LEVELS.iter().zip(l).map(|(&q, v)| Level { q, value: fmt(v) }).collect()),
		});
		let shown = m.traded().zip(self.selection(&m));
		let competitors = shown.as_ref().filter(|_| self.dots).map(|(t, sel)| Competitors {
			in_view: (0..t.trade.pois.len()).filter(|&i| t.counts(sel, i) && self.scene.sees(&t.trade.pois[i].poi)).count(),
		});
		let ages = shown.as_ref().and_then(|(t, sel)| t.ages(sel, self.now_s));
		self.say(Legend {
			heat,
			pressure,
			competitors,
			ages,
			grid,
			rank,
		})
	}

	/// The lattice onto the scene, each node's ring by its reuse and its badge by the target's rank, and
	/// what the legend says of both.
	fn lattice(&self, m: &Model) -> (Option<Grid>, Option<Ranking>) {
		let s = &m.payload.sampling;
		let rank = m.payload.rank.as_ref();
		let ranks = rank.map(|r| r.at_nodes(self.rank_term));
		let reuse: Option<Vec<usize>> = s.held.as_ref().map(|h| h.iter().map(|h| reuse(h, self.older_s, self.now_s)).collect());
		if !self.grid && rank.is_none() && self.pulling.is_none() {
			self.scene.grid("[]");
			return (None, None);
		}
		let nodes: Vec<serde_json::Value> = s
			.nodes
			.iter()
			.enumerate()
			.map(|(n, node)| {
				let pulled = self.pulling.as_ref().map(|p| (p[2 * n], p[2 * n + 1])).filter(|(_, asked)| *asked > 0);
				let badge = match pulled {
					Some((done, asked)) => Some((format!("{done}/{asked}"), REUSE[if done == asked { 0 } else if done > 0 { 1 } else { 2 }])),
					None => ranks.as_ref().and_then(|r| r[n]).map(|v| match v >= f64::from(PAST) {
						true => ("20+".to_owned(), BADGE[3]),
						false => (format!("{v:.0}"), BADGE[[3., 10., 20.].iter().position(|b| v.round() <= *b).expect("under PAST")]),
					}),
				};
				let (lat, lon) = (node.tile.lat, node.tile.lon);
				serde_json::json!({
					"x": world_x(node.at[1]), "y": world_y(node.at[0]),
					"t": self.grid.then(|| [world_x(lon[0]), world_y(lat[1]), world_x(lon[1]), world_y(lat[0])]),
					"c": reuse.as_ref().map_or(UNASKED, |r| REUSE[r[n]]),
					"b": badge.as_ref().map(|b| &b.0), "bc": badge.as_ref().map(|b| b.1),
				})
			})
			.collect();
		self.scene.grid(&serde_json::to_string(&nodes).expect("a Vec<Value> serialises"));
		let grid = self.grid.then(|| Grid {
			step_m: s.step_m,
			own: s.own,
			nodes: s.nodes.len(),
			reuse: reuse.as_ref().map(|r| [0, 1, 2].map(|k| r.iter().filter(|x| **x == k).count())),
			colors: REUSE.map(str::to_owned),
		});
		let rank = rank.map(|r| {
			let sum = r.summary(self.rank_term);
			let one = |v: Option<f64>| v.map(|v| format!("{v:.1}"));
			Ranking {
				name: r.name.clone(),
				terms: r.terms.iter().map(|t| t.text.clone()).collect(),
				term: self.rank_term,
				arp: one(sum.arp),
				atrp: one(sum.atrp),
				top3: sum.top3.map(|v| format!("{:.0}%", v * 100.)),
				held: ranks.as_ref().map_or(0, |r| r.iter().flatten().count()),
				nodes: s.nodes.len(),
				colors: BADGE.map(str::to_owned),
			}
		});
		(grid, rank)
	}

	/// The legend, unless it reads as the last one did.
	fn say(&mut self, legend: Legend) -> Vec<Event> {
		match self.legend.as_ref() == Some(&legend) {
			true => Vec::new(),
			false => {
				self.legend = Some(legend.clone());
				vec![Event::Legend(Box::new(legend))]
			}
		}
	}
}

/// A node's reuse: full, partial, none — an index into [`REUSE`].
fn reuse(h: &HeldOut, older_s: Option<f64>, now_s: f64) -> usize {
	let fresh = h.oldest_s.is_some_and(|at| older_s.is_none_or(|o| at as f64 >= now_s - o));
	match (h.held, fresh) {
		(0, _) => 2,
		(n, true) if n == h.asks => 0,
		_ => 1,
	}
}

/// `f` under the borrow, its events after it.
fn run(inner: &Rc<RefCell<Inner>>, f: impl FnOnce(&mut Inner) -> Vec<Event>) {
	let events = f(&mut inner.borrow_mut());
	emit(inner, events);
}

/// With no borrow held: the host's `emit` may call straight back in.
fn emit(inner: &Rc<RefCell<Inner>>, events: Vec<Event>) {
	let on = inner.borrow().emit.clone();
	for e in events {
		// through JSON, so a `None` reaches the host as the `null` its type says
		let e = js_sys::JSON::parse(&serde_json::to_string(&e).expect("what is told serialises")).expect("serde_json writes JSON");
		on.call1(&JsValue::NULL, &e).expect("the host's emit does not throw");
	}
}
