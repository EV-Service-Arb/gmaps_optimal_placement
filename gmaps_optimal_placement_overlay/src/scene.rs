use std::rc::Rc;

use gmaps_optimal_placement_core::{
	Model, Poi, PoiOut, Scale,
	model::{Field, HAZE, Selection, Traded, colorise, field, fmt},
};
use js_sys::Function;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/paint.js")]
extern "C" {
	fn attach(map: &JsValue, on_view: &Function, on_poi: &Function, on_hover: &Function, on_mark: &Function) -> JsValue;
	fn detach(s: &JsValue);
	fn geometry(s: &JsValue, ring_x: &[f64], ring_y: &[f64]);
	fn cells(s: &JsValue, colors: &[u8], shown: &[u8]);
	#[wasm_bindgen(js_name = field)]
	fn field_js(s: &JsValue, haze: &str, alpha: &[u8], segs: &[f64]);
	fn opacity(s: &JsValue, v: f64);
	#[wasm_bindgen(js_name = fade)]
	fn fade_js(s: &JsValue, on: bool);
	#[wasm_bindgen(js_name = dots)]
	fn dots_js(s: &JsValue, json: &str);
	#[wasm_bindgen(js_name = grid)]
	fn grid_js(s: &JsValue, json: &str);
}

/// What is painted over one `google.maps.Map`: the heat, the pressure field, the sampling lattice
/// and the competitor dots of the study shown. Every number is decided here; `paint.js` projects and
/// fills.
///
/// Both scales are relative to the cells in view, so nothing is drawn until the map has said what
/// that is.
pub struct Scene {
	js: JsValue,
	models: Vec<Rc<Model>>,
	c_lat: Vec<f64>,
	c_lng: Vec<f64>,
	imputed: Vec<u8>,
	view: Option<[f64; 4]>,
	heat: Option<(Vec<f64>, Scale)>,
	press: Option<Vec<Vec<f64>>>,
	hide_imputed: bool,
}
impl Scene {
	/// `on_view(west, south, east, north)` fires whenever the map settles, and once on attach if it
	/// already has bounds; `on_poi(i)` on a dot's click, beside its info window; `on_hover(lat, lng)`
	/// answers the hint under the cursor, and `on_mark(lat, lng)` fires on a right click.
	pub fn attach(map: &JsValue, on_view: &Function, on_poi: &Function, on_hover: &Function, on_mark: &Function) -> Self {
		Self {
			js: attach(map, on_view, on_poi, on_hover, on_mark),
			models: Vec::new(),
			c_lat: Vec::new(),
			c_lng: Vec::new(),
			imputed: Vec::new(),
			view: None,
			heat: None,
			press: None,
			hide_imputed: false,
		}
	}

	/// Every canvas, listener and marker this put on the map, taken off it.
	pub fn detach(&self) {
		detach(&self.js);
	}

	/// The studies painted, replacing whatever was. Heat and field are cleared with them: their arrays
	/// were per cell of the old set.
	pub fn show(&mut self, models: Vec<Rc<Model>>) {
		let cat = |f: fn(&Model) -> &[f64]| models.iter().flat_map(|m| f(m).iter().copied()).collect::<Vec<f64>>();
		geometry(&self.js, &cat(|m| &m.ring_x), &cat(|m| &m.ring_y));
		self.c_lat = cat(|m| &m.c_lat);
		self.c_lng = cat(|m| &m.c_lng);
		self.imputed = models.iter().flat_map(|m| m.payload.imputed.iter().copied()).collect();
		self.models = models;
		self.heat = None;
		self.press = None;
	}

	/// One array per study shown, in `show`'s order.
	pub fn heat(&mut self, heat: Option<(&[&[f64]], Scale)>) {
		self.heat = heat.map(|(per, scale)| {
			assert_eq!(per.len(), self.models.len(), "one heat array per study shown");
			(per.concat(), scale)
		});
	}

	/// Competitor pressure, one array per study shown. `None` takes the field off.
	pub fn field(&mut self, press: Option<&[&[f64]]>) {
		self.press = press.map(|per| {
			assert_eq!(per.len(), self.models.len(), "one pressure array per study shown");
			per.iter().map(|p| p.to_vec()).collect()
		});
	}

	pub fn view(&mut self, west_south_east_north: [f64; 4]) {
		self.view = Some(west_south_east_north);
	}

	/// Whether a POI is in the view the map last settled on; never before it has.
	pub fn sees(&self, poi: &Poi) -> bool {
		self.view.is_some_and(|[w, s, e, n]| poi.lat >= s && poi.lat <= n && poi.lng >= w && poi.lng <= e)
	}

	pub fn hide_imputed(&mut self, on: bool) {
		self.hide_imputed = on;
	}

	pub fn opacity(&self, v: f64) {
		opacity(&self.js, v);
	}

	pub fn fade(&self, on: bool) {
		fade_js(&self.js, on);
	}

	/// The lattice's nodes, replacing whatever is there: each `{x, y}` in world coordinates, its tile
	/// `t` as [west, north, east, south] or null, its ring's colour `c`, and a badge `b` coloured `bc` or null.
	pub fn grid(&self, json: &str) {
		grid_js(&self.js, json);
	}

	/// The marker set, replacing whatever is there; see [`dots`].
	pub fn dots(&self, json: &str) {
		dots_js(&self.js, json);
	}

	/// Colour against the cells in view and hand the result to the canvases.
	pub fn draw(&mut self) -> Option<Drawn> {
		let [w, s, e, n] = self.view?;
		let in_view: Vec<bool> = self.c_lat.iter().zip(&self.c_lng).map(|(&lat, &lng)| lat >= s && lat <= n && lng >= w && lng <= e).collect();

		let heat = match &self.heat {
			Some((values, scale)) => {
				let c = colorise(values, &self.imputed, self.hide_imputed, *scale, &in_view);
				cells(&self.js, &c.colors, &c.shown);
				Some((c.ticks, c.count))
			}
			None => {
				cells(&self.js, &[], &[]);
				None
			}
		};

		let levels = match &self.press {
			Some(per) => {
				let all = per.concat();
				match field(&all, &in_view) {
					Some(Field { alpha, levels }) => {
						let segs: Vec<f64> = self.models.iter().zip(per).flat_map(|(m, p)| m.contours(p, &levels)).collect();
						field_js(&self.js, &format!("{},{},{}", HAZE[0], HAZE[1], HAZE[2]), &alpha, &segs);
						Some(levels)
					}
					None => {
						field_js(&self.js, "", &[], &[]);
						None
					}
				}
			}
			None => {
				field_js(&self.js, "", &[], &[]);
				None
			}
		};
		Some(Drawn { heat, levels })
	}
}

/// What a draw put on screen, for the legend.
pub struct Drawn {
	/// The heat's five ticks over the cells in view, and how many cells that is.
	pub heat: Option<([f64; 5], usize)>,
	/// The pressure values the iso-lines run at. `None` when nothing in view is under pressure.
	pub levels: Option<[f64; 3]>,
}

/// Every competitor of the study, as `paint.js`'s markers want them, in the payload's order — which is
/// the index a marker hook reports. Its size says its tier and how much it counts on the searches
/// `sel` selects, `show` whether `sel` shows it; `color` says whatever the caller argues by.
pub fn dots(t: Traded, sel: &Selection, color: impl Fn(&PoiOut) -> String) -> String {
	let out: Vec<serde_json::Value> = t
		.trade
		.pois
		.iter()
		.enumerate()
		.map(|(i, p)| {
			let ti = t
				.trade
				.tiers
				.iter()
				.position(|x| x.name == p.poi.tier)
				.expect("the model rejected a payload whose tiers disagree");
			let kind = match (p.poi.kind_label.as_str(), p.poi.kind.as_str()) {
				("", "") => "no category",
				("", k) => k,
				(l, _) => l,
			};
			let w = t.weight(sel, i);
			// area, not radius, follows the weight; a mark never shrinks out of sight
			let scale = (if ti == 0 { 7. } else { 4.5 }) * w.sqrt().clamp(0.5, 2.);
			let searches: Vec<serde_json::Value> = t
				.trade
				.terms
				.iter()
				.zip(t.contributions(i))
				.zip(&sel.terms)
				.map(|((term, c), on)| serde_json::json!({ "text": term.text, "w": fmt(*c), "on": on }))
				.collect();
			serde_json::json!({
				"lat": p.poi.lat, "lng": p.poi.lng, "name": p.poi.name, "addr": p.poi.addr,
				"kind": kind, "tier": p.poi.tier, "rating": p.poi.rating, "n_rev": p.poi.n_rev,
				"web": p.poi.web, "tel": p.poi.tel, "big": ti == 0, "scale": scale, "show": t.counts(sel, i),
				"w": fmt(w), "searches": searches, "color": color(p),
			})
		})
		.collect();
	serde_json::to_string(&out).expect("a Vec<Value> serialises")
}
