//! The map island. Rust owns every number and the whole control surface. `map_core.js` owns the
//! `google.maps` instance and the pins; what is painted over it is
//! `gmaps_optimal_placement_overlay::Overlay`'s, the renderer the conductor's map paints through too,
//! and the legend is what it tells.
use std::rc::Rc;

use gmaps_optimal_placement_core::{
	Model,
	model::{Report, Summary, fmt},
};
use gmaps_optimal_placement_overlay::Legend;
pub use imp::{activate, at, close, communes, make_area, open, quote, rank, restep, run};
use leptos::prelude::*;

use crate::{
	pins::Pin,
	run::Quote,
	tabs::{Keymap, Pool},
};

/// What the step control offers besides the one read off the people.
const STEPS: [u32; 14] = [200, 300, 400, 500, 600, 800, 1000, 1200, 1500, 2000, 2500, 3000, 4000, 5000];

/// A pairing, by its labels; no category is the location on its own.
type At = (Option<String>, String);

/// One study, as the controls stood when its tab was last left. `activate` swaps this against the
/// live signals; the map instance underneath is never rebuilt.
#[derive(Clone)]
pub struct Tab {
	/// The two labels, which is what `/payload/{category}/{location}` is keyed by. No category is a
	/// location on its own, under `/place/{location}`.
	#[cfg(feature = "hydrate")]
	pub at: (Option<String>, String),
	/// The payload's own name.
	pub label: String,
	#[cfg(feature = "hydrate")]
	pub model: Rc<Model>,
	/// As served: what the overlay is shown.
	#[cfg(feature = "hydrate")]
	pub json: Rc<str>,
	/// A `Summary.layers[].id`.
	#[cfg(feature = "hydrate")]
	pub layer: Option<String>,
	#[cfg(feature = "hydrate")]
	pub hide_imputed: bool,
	#[cfg(feature = "hydrate")]
	pub tiers: Vec<String>,
	#[cfg(feature = "hydrate")]
	pub pins: Vec<Pin>,
	#[cfg(feature = "hydrate")]
	pub selected: Option<String>,
}

/// Everything the view reads and the effects write. Copy, so a closure captures it by value.
#[derive(Clone, Copy)]
pub struct State {
	/// The active study, which the reports read.
	pub model: StoredValue<Option<Rc<Model>>, LocalStorage>,
	/// `Model` is an `Rc`, so the tabs cannot live in a `Send` signal.
	pub tabs: RwSignal<Vec<Tab>, LocalStorage>,
	pub active: RwSignal<usize>,
	/// The two axes served, whether or not any pairing of them has a tab.
	pub categories: RwSignal<Vec<String>>,
	pub locations: RwSignal<Vec<String>>,
	pub picker: RwSignal<Option<Pool>>,
	/// A run and what it buys, until it is confirmed or not.
	pub confirm: RwSignal<Option<(At, Quote)>>,
	/// The server was told a run needs no confirming, and that the panel may pull.
	pub certain: RwSignal<bool>,
	/// A run is under way.
	pub running: RwSignal<bool>,
	/// What the run under way has done so far, and of which study.
	pub(crate) pulling: RwSignal<Option<(At, crate::run::Progress)>>,
	/// How far back is old, as typed: a `Timeframe`, when it parses. Global, like the opacity.
	pub older: RwSignal<String>,
	pub settings: RwSignal<bool>,
	pub keys: RwSignal<Keymap>,
	/// Which binding the settings panel is waiting on. A clicked button does not take focus in every
	/// browser, so the next keypress is read off the document rather than off the button.
	pub arming: RwSignal<Option<&'static str>>,
	/// Global: how you look at a map, not a property of a study.
	pub opacity: RwSignal<f64>,
	/// Each cell's alpha its place on the ramp. Global, like the opacity.
	pub fade: RwSignal<bool>,
	/// The competitor-pressure field over the heat. Global, like the opacity.
	pub field: RwSignal<bool>,
	/// The competitor dots. Global, like the field.
	pub dots: RwSignal<bool>,
	/// The sampling lattice. Global, like the dots.
	pub grid: RwSignal<bool>,
	/// `older`, once it parses, in seconds: what the lattice's reuse is read against.
	pub older_s: RwSignal<Option<u64>>,
	/// The term a ranking's badges read; none is their weighted average.
	pub rank_term: RwSignal<Option<usize>>,
	/// The rankings served, each by its category's label and its own.
	pub rankings: RwSignal<Vec<(String, String)>>,
	/// The countries a base is compiled in for, which a new area is in.
	pub countries: RwSignal<Vec<String>>,
	/// The competitor whose dot was last clicked, by its index in the payload.
	pub competitor: RwSignal<Option<usize>>,
	/// The new-area form is up.
	pub area_form: RwSignal<bool>,
	/// The last mark left on the map: where a new point is.
	pub marked: RwSignal<Option<[f64; 2]>>,
	pub layer: RwSignal<Option<String>>,
	pub hide_imputed: RwSignal<bool>,
	/// The tiers whose marks are shown.
	pub tiers: RwSignal<Vec<String>>,
	/// Bumped by every study the overlay is shown, so what is pushed into it is pushed again even
	/// where the next tab's control reads the same.
	#[cfg(feature = "hydrate")]
	pub shown: RwSignal<u32>,
	pub summary: RwSignal<Option<Summary>>,
	pub legend: RwSignal<Option<Legend>>,
	pub report: RwSignal<Option<Report>>,
	/// Which pin's card is open. `None` while a sweep is shown.
	pub selected: RwSignal<Option<String>>,
	pub pins: RwSignal<Vec<Pin>>,
	pub banner: RwSignal<Option<String>>,
	/// Flips once `map_core` has a map instance and the overlay is on it.
	#[cfg(feature = "hydrate")]
	pub mounted: RwSignal<bool>,
	pub next_id: StoredValue<u32>,
	/// The `⧉` glyph, flipped for a beat by a copy that landed or one that did not.
	pub copied: RwSignal<Option<bool>>,
}
impl State {
	fn new() -> Self {
		Self {
			model: StoredValue::new_local(None),
			tabs: RwSignal::new_local(Vec::new()),
			active: RwSignal::new(0),
			categories: RwSignal::new(Vec::new()),
			locations: RwSignal::new(Vec::new()),
			picker: RwSignal::new(None),
			confirm: RwSignal::new(None),
			certain: RwSignal::new(false),
			running: RwSignal::new(false),
			pulling: RwSignal::new(None),
			older: RwSignal::new(String::new()), // the server says
			settings: RwSignal::new(false),
			keys: RwSignal::new(Keymap::default()),
			arming: RwSignal::new(None),
			opacity: RwSignal::new(0.62),
			fade: RwSignal::new(false),
			field: RwSignal::new(false),
			dots: RwSignal::new(true),
			grid: RwSignal::new(true),
			older_s: RwSignal::new(None),
			rank_term: RwSignal::new(None),
			rankings: RwSignal::new(Vec::new()),
			countries: RwSignal::new(Vec::new()),
			competitor: RwSignal::new(None),
			area_form: RwSignal::new(false),
			marked: RwSignal::new(None),
			layer: RwSignal::new(None),
			hide_imputed: RwSignal::new(false),
			tiers: RwSignal::new(Vec::new()),
			#[cfg(feature = "hydrate")]
			shown: RwSignal::new(0),
			summary: RwSignal::new(None),
			legend: RwSignal::new(None),
			report: RwSignal::new(None),
			selected: RwSignal::new(None),
			pins: RwSignal::new(Vec::new()),
			banner: RwSignal::new(None),
			#[cfg(feature = "hydrate")]
			mounted: RwSignal::new(false),
			next_id: StoredValue::new(0),
			copied: RwSignal::new(None),
		}
	}

	pub fn pin(&self, id: &str) -> Option<Pin> {
		self.pins.with_untracked(|v| v.iter().find(|p| p.id == id).cloned())
	}

	pub fn fresh_id(&self) -> String {
		let n = self.next_id.get_value();
		self.next_id.set_value(n + 1);
		format!("t{n}")
	}

	fn drop_pins(&self) {
		self.pins.set(Vec::new());
		self.report.set(None);
		self.selected.set(None);
	}

	fn rank(&self) {
		let picks = self.model.with_value(|m| m.as_ref()?.traded()?.rank_sites(10));
		let Some((picked, pool)) = picks else { return };
		self.pins.set(
			picked
				.iter()
				.enumerate()
				.map(|(k, r)| Pin {
					id: self.fresh_id(),
					at: [r.lat, r.lng],
					label: Some((k + 1).to_string()),
				})
				.collect(),
		);
		self.selected.set(None);
		self.model.with_value(|m| {
			let Some(m) = m else { return };
			self.report.set(Some(Report {
				title: "Top 10 sites".to_owned(),
				rows: picked
					.iter()
					.enumerate()
					.map(|(k, r)| gmaps_optimal_placement_core::model::Row {
						label: format!("{}. {}", k + 1, m.payload.place[r.cell]),
						sub: None,
						value: fmt(r.score),
					})
					.collect(),
				note: format!("Greedy pick, kept ≥1.5 km apart, from {pool} cells tried. Click a numbered pin for its full report. These are cell centroids, not addresses."),
			}));
		});
	}

	#[cfg(feature = "hydrate")]
	/// Open a pin's card.
	pub fn open(&self, id: &str) {
		self.copied.set(None);
		self.selected.set(Some(id.to_owned()));
		self.refresh_card();
	}

	#[cfg(feature = "hydrate")]
	/// The selected pin's report. Reads nothing reactively, so the effect that opens the card cannot
	/// re-enter itself through `selected`.
	pub fn refresh_card(&self) {
		let Some(pin) = self.selected.get_untracked().and_then(|id| self.pin(&id)) else { return };
		self.model.with_value(|m| {
			let Some(m) = m else { return };
			self.report.set(Some(match m.traded() {
				// a ranked pick is a cell centroid, and there is no business to score at one
				Some(t) => t.site_report(pin.at, pin.label.as_deref(), pin.label.is_none().then_some("")),
				None => m.cell_report(pin.at, pin.label.as_deref()),
			}));
		});
	}
}

#[island]
pub fn MapView() -> impl IntoView {
	let s = State::new();
	imp::wire(s);
	// no trade under the tab: the field, the dots and the sweep are its competitors' and its demand's
	let traded = move || s.summary.with(|l| l.as_ref().is_some_and(|l| l.trade.is_some()));
	let show_queries = RwSignal::new(false);
	let show_categories = RwSignal::new(true);
	let show_ages = RwSignal::new(false);

	view! {
		<crate::tabs::TabBar state=s />
		<div id="map"></div>
		{move || s.picker.get().map(|pool| view! { <crate::tabs::Picker state=s pool=pool /> })}
		{move || s.settings.get().then(|| view! { <crate::tabs::Settings state=s /> })}
		{move || {
			s.confirm.get().map(|(at, quote)| view! { <crate::run::Confirm state=s at=at quote=quote /> })
		}}
		{move || s.banner.get().map(|b| view! { <div id="banner">{b}</div> })}

		<div class="panel" id="ctl">
			<h4>"Layer"</h4>
			<select on:change=move |ev| {
				s.layer.set(Some(event_target_value(&ev)))
			}>
				{move || {
					s.summary
						.get()
						.map(|l| {
							l.layers
								.into_iter()
								.map(|row| {
									let id = row.id.clone();
									view! {
										<option
											value=row.id
											prop:selected=move || s.layer.with(|l| l.as_ref() == Some(&id))
										>
											{row.name}
										</option>
									}
								})
								.collect_view()
						})
				}}
			</select>

			<label>
				"Overlay opacity — " <span>{move || format!("{:.0}%", s.opacity.get() * 100.)}</span>
			</label>
			<input
				type="range"
				min="0"
				max="100"
				step="5"
				prop:value=move || s.opacity.get() * 100.
				on:input=move |ev| {
					if let Ok(v) = event_target_value(&ev).parse::<f64>() {
						s.opacity.set(v / 100.);
					}
				}
			/>
			<div class="row">
				<input
					type="checkbox"
					id="fade"
					prop:checked=move || s.fade.get()
					on:change=move |ev| s.fade.set(event_target_checked(&ev))
				/>
				<label for="fade">"Fade low cells"</label>
			</div>

			{move || {
				Some(
					s
						.summary
						.get()?
						.trade?
						.tiers
						.into_iter()
						.enumerate()
						.map(|(i, t)| {
							let (label, shown, name) = (
								format!("{} ({})", t.name, t.fetched_s.len()),
								t.name.clone(),
								t.name,
							);
							view! {
								<div class="row">
									<input
										type="checkbox"
										id=format!("tier{i}")
										prop:checked=move || s.tiers.with(|v| v.contains(&shown))
										on:change=move |ev| {
											s.tiers
												.update(|v| match event_target_checked(&ev) {
													true => v.push(name.clone()),
													false => v.retain(|t| *t != name),
												});
										}
									/>
									<label for=format!("tier{i}")>{label}</label>
								</div>
							}
						})
						.collect_view(),
				)
			}}

			// what Google filed each one as, which is what the dots are coloured by. The tiers above
			// are the study's reading of these, and a category split across two of them is the study
			// being asked to justify itself.
			{move || {
				let (summary, tiers) = (s.summary.get(), s.tiers.get());
				let trade = summary?.trade?;
				let rows: Vec<_> = trade
					.categories
					.into_iter()
					.filter_map(|c| {
						let n: usize = c
							.counts
							.iter()
							.zip(&trade.tiers)
							.filter(|(_, t)| tiers.contains(&t.name))
							.map(|(n, _)| n)
							.sum();
						(n > 0)
							.then(|| {
								view! {
									<div class="cat">
										<span class="sw" style=format!("background:{}", c.color)></span>
										<label>{format!("{} ({n})", c.label)}</label>
									</div>
								}
							})
					})
					.collect();
				let open = show_categories.get();
				(!rows.is_empty())
					.then(|| {
						view! {
							<h4 class="fold" on:click=move |_| show_categories.update(|v| *v = !*v)>
								{if open { "▾ " } else { "▸ " }}
								"Google categories"
							</h4>
							{open.then_some(rows)}
						}
					})
			}}

			{move || {
				let ages = s.legend.get()?.ages?;
				let open = show_ages.get();
				Some(
					view! {
						<h4 class="fold" on:click=move |_| show_ages.update(|v| *v = !*v)>
							{if open { "▾ " } else { "▸ " }}
							{format!("Data age · oldest {:.0} d", ages.oldest_days)}
						</h4>
						{open.then(|| age_chart(&ages))}
					},
				)
			}}

			<div class="row">
				<input
					type="checkbox"
					id="hideImp"
					prop:checked=move || s.hide_imputed.get()
					on:change=move |ev| s.hide_imputed.set(event_target_checked(&ev))
				/>
				<label for="hideImp">
					"Hide imputed cells (" {move || s.summary.get().map(|l| l.imputed.to_string())} ")"
				</label>
			</div>
			<div class="row">
				<input
					type="checkbox"
					id="dots"
					prop:disabled=move || !traded()
					prop:checked=move || s.dots.get()
					on:change=move |ev| s.dots.set(event_target_checked(&ev))
				/>
				<label for="dots">
					"Competitors"
					{move || {
						s.legend.get().and_then(|l| l.competitors).map(|c| format!(" ({} in view)", c.in_view))
					}}
				</label>
			</div>
			<div class="row">
				<input
					type="checkbox"
					id="field"
					prop:disabled=move || !traded()
					prop:checked=move || s.field.get()
					on:change=move |ev| s.field.set(event_target_checked(&ev))
				/>
				<label for="field">"Competitor pressure field"</label>
			</div>
			<div class="row">
				<input
					type="checkbox"
					id="grid"
					prop:checked=move || s.grid.get()
					on:change=move |ev| s.grid.set(event_target_checked(&ev))
				/>
				<label for="grid">
					"Sampling grid"
					{move || {
						s.legend
							.get()
							.and_then(|l| l.grid)
							.map(|g| format!(" ({} nodes, {} m apart)", g.nodes, g.step_m))
					}}
				</label>
			</div>
			{move || {
				let g = s.legend.get()?.grid?;
				let mut steps = STEPS.to_vec();
				if g.own && !steps.contains(&(g.step_m as u32)) {
					steps.push(g.step_m as u32);
					steps.sort_unstable();
				}
				Some(
					view! {
						<div class="row">
							<label for="step">"Step"</label>
							<select
								id="step"
								on:change=move |ev| {
									let v = event_target_value(&ev);
									restep(
										s,
										(!v.is_empty()).then(|| v.parse().expect("an option's value is a step")),
									);
								}
							>
								<option value="" prop:selected=!g.own>
									{if g.own { "auto".to_owned() } else { format!("auto · {} m", g.step_m) }}
								</option>
								{steps
									.into_iter()
									.map(|m| {
										view! {
											<option value=m.to_string() prop:selected=g.own && g.step_m == f64::from(m)>
												{format!("{m} m")}
											</option>
										}
									})
									.collect_view()}
							</select>
						</div>
						{g
							.own
							.then(|| {
								view! {
									<p class="note">
										"A step of its own shares no search with the location's other studies: each is bought at the premium a point's are."
									</p>
								}
							})}
					},
				)
			}}
			{move || {
				let g = s.legend.get()?.grid?;
				let reuse = g.reuse?;
				Some(
					view! {
						<p class="note" id="reuse">
							{["held whole", "held in part", "not held"]
								.into_iter()
								.zip(reuse)
								.zip(g.colors)
								.map(|((what, n), c)| {
									view! {
										<span class="cat">
											<span class="sw" style=format!("background:{c}")></span>
											{format!("{n} {what} ")}
										</span>
									}
								})
								.collect_view()}
						</p>
					},
				)
			}}
			{move || s.legend.get().and_then(|l| l.rank).map(|r| view! { <Ranked state=s rank=r /> })}

			<button
				class="sec"
				style:display=move || {
					if s
						.summary
						.with(|l| {
							l.as_ref().and_then(|l| l.trade.as_ref()).is_some_and(|t| !t.queries.is_empty())
						})
					{
						"block"
					} else {
						"none"
					}
				}
				on:click=move |_| show_queries.update(|v| *v = !*v)
			>
				"Search queries"
			</button>
			{move || {
				show_queries
					.get()
					.then(|| {
						s.summary
							.get()
							.and_then(|l| l.trade)
							.map(|t| {
								t.queries
									.into_iter()
									.map(|q| {
										view! {
											<div class="cat">
												<label>{format!("{} ({})", q.text, q.hits)}</label>
											</div>
										}
									})
									.collect_view()
							})
					})
			}}

			{move || {
				let notice = s
					.model
					.with_value(|m| m.as_ref()?.payload.notice.as_ref().map(|n| n.text.clone()));
				let text = match (s.summary.get()?, notice) {
					(_, Some(n)) => n,
					(l, None) if l.trade.is_none() => {
						"No category — this is the statistical grid alone, and it cost no Places call. Open the same city under a category for demand, the competitors on it, and the sweeps."
							.to_owned()
					}
					_ => return None,
				};
				Some(view! { <p class="note">{text}</p> })
			}}

			<button prop:disabled=move || !traded() on:click=move |_| s.rank()>
				"Rank top 10 sites"
			</button>
			<button class="sec" on:click=move |_| s.drop_pins()>
				"Clear pins & report"
			</button>

			{move || {
				let heat = s.legend.get()?.heat?;
				Some(
					view! {
						<div id="bar" style=gradient(&heat.stops)></div>
						<div id="ticks">
							{heat.ticks.into_iter().flatten().map(|t| view! { <span>{t}</span> }).collect_view()}
						</div>
						<div class="note">
							<b>{plain(&heat.name)}</b>
							{heat.focus.map(|f| view! { <span class="k">{format!(" — {f}")}</span> })}
							<br />
							{heat.note}
							<br />
							<span class="k">
								{format!(
									"{} cells in view · colour = {}",
									heat.cells,
									match heat.scale {
										gmaps_optimal_placement_core::Scale::Linear => "linear",
										gmaps_optimal_placement_core::Scale::Percentile => "percentile",
									},
								)}
							</span>
						</div>
					},
				)
			}}
			{move || {
				let p = s.legend.get()?.pressure?;
				let levels = p.levels?;
				Some(
					view! {
						<div id="haze" style=gradient(&p.stops)></div>
						<div class="note">
							{p.note} " Lines at the 50th, 75th, 90th: "
							{levels.into_iter().map(|l| l.value).collect::<Vec<_>>().join(" · ")}
						</div>
					},
				)
			}}
			<crate::run::Pull state=s />
		</div>

		{move || s.report.get().map(|r| view! { <crate::pins::Card state=s report=r /> })}
		{move || s.competitor.get().map(|i| view! { <Competitor state=s at=i /> })}
		{move || s.area_form.get().then(|| view! { <crate::tabs::NewArea state=s /> })}
	}
}

/// A ranking's figures beside the map, and which term its badges read.
#[component]
fn Ranked(state: State, rank: gmaps_optimal_placement_overlay::Ranking) -> impl IntoView {
	let figure = |v: Option<String>| v.unwrap_or_else(|| "–".to_owned());
	view! {
		<h4>{format!("Rank of {}", rank.name)}</h4>
		<select
			id="rankTerm"
			on:change=move |ev| state.rank_term.set(event_target_value(&ev).parse().ok())
		>
			<option value="" prop:selected=rank.term.is_none()>
				"weighted average"
			</option>
			{rank
				.terms
				.iter()
				.enumerate()
				.map(|(i, t)| {
					view! {
						<option value=i.to_string() prop:selected=rank.term == Some(i)>
							{t.clone()}
						</option>
					}
				})
				.collect_view()}
		</select>
		<table id="rankFigures">
			<tr>
				<td class="k" title="average rank where it was found">
					"ARP"
				</td>
				<td>{figure(rank.arp)}</td>
			</tr>
			<tr>
				<td class="k" title="average rank, 20+ counted as 21">
					"ATRP"
				</td>
				<td>{figure(rank.atrp)}</td>
			</tr>
			<tr>
				<td class="k">"in the top 3"</td>
				<td>{figure(rank.top3)}</td>
			</tr>
		</table>
		<p class="note">
			{["1–3", "4–10", "11–20", "20+"]
				.into_iter()
				.zip(rank.colors)
				.map(|(what, c)| {
					view! {
						<span class="cat">
							<span class="sw" style=format!("background:{c}")></span>
							{format!("{what} ")}
						</span>
					}
				})
				.collect_view()} <br /> {format!("{} of {} nodes held", rank.held, rank.nodes)}
		</p>
	}
}

/// A competitor's card: who it is, and a ranking of it over the area shown.
#[component]
fn Competitor(state: State, at: usize) -> impl IntoView {
	let poi = state.model.with_value(|m| Some(m.as_ref()?.payload.trade.as_ref()?.pois.get(at)?.poi.clone()));
	let km = RwSignal::new(3u8);
	let traded = move || crate::map::at(state).is_some_and(|a| a.0.is_some());
	poi.map(|p| {
		let (name, addr) = (p.name.clone(), p.addr.clone());
		view! {
			<div class="panel" id="competitor">
				<div class="acts">
					<button class="act no" title="close" on:click=move |_| state.competitor.set(None)>
						"✕"
					</button>
				</div>
				<h4>{name}</h4>
				<div class="note">{addr}</div>
				<div class="row">
					<label for="rankKm">"within"</label>
					<input
						type="number"
						id="rankKm"
						min="1"
						max="50"
						step="1"
						prop:value=move || km.get().to_string()
						on:input=move |ev| {
							if let Ok(v) = event_target_value(&ev).parse::<u8>() {
								km.set(v.clamp(1, 50));
							}
						}
					/>
					<span>"km"</span>
				</div>
				<button
					id="rankIt"
					prop:disabled=move || !traded()
					on:click=move |_| {
						crate::map::rank(
							state,
							gmaps_optimal_placement_core::Target {
								place_id: p.id.clone(),
								name: p.name.clone(),
								at: gmaps_optimal_placement_core::LatLng {
									lat: p.lat,
									lng: p.lng,
								},
								radius_km: km.get_untracked(),
							},
						)
					}
				>
					"Rank this business"
				</button>
			</div>
		}
	})
}

/// The `★` is a hint in the dropdown, not part of the layer's name.
fn plain(name: &str) -> String {
	name.replace(" ★", "").trim().to_owned()
}

fn gradient(stops: &[String]) -> String {
	assert!(stops.len() > 1, "a ramp has two ends");
	let at = |i: usize| 100. * i as f64 / (stops.len() - 1) as f64;
	let stops: Vec<String> = stops.iter().enumerate().map(|(i, c)| format!("{c} {:.0}%", at(i))).collect();
	format!("background:linear-gradient(90deg,{})", stops.join(","))
}

/// Competitors per age bucket, as the overlay laid the bars out.
fn age_chart(ages: &gmaps_optimal_placement_core::model::Ages) -> impl IntoView + use<> {
	let bars = ages
		.bars
		.iter()
		.map(|b| {
			view! {
				<div
					title=format!("{} competitors, {} old", b.count, b.span)
					style=format!(
						"left:{:.2}%;width:calc({:.2}% - 1px);height:{:.1}%;background:oklch(0.74 {:.3} 235)",
						b.left,
						b.width,
						b.height,
						0.16 * b.fresh,
					)
				>
					{b.count}
				</div>
			}
		})
		.collect_view();
	let ticks = ages
		.ticks
		.iter()
		.map(|t| view! { <span style=format!("left:{:.2}%", t.left)>{t.label.clone()}</span> })
		.collect_view();
	view! { <div class="ages">{bars}{ticks}</div> }
}

#[cfg(not(feature = "hydrate"))]
mod imp {
	use super::State;
	use crate::run::Again;

	/// Server-side the island renders its empty shell; nothing runs until the wasm lands.
	pub fn wire(_: State) {}
	pub fn open(_: State, _: Option<String>, _: String) {}
	pub fn at(_: State) -> Option<(Option<String>, String)> {
		None
	}
	pub fn quote(_: State, _: (Option<String>, String)) {}
	pub fn run(_: State, _: (Option<String>, String), _: Again) {}
	pub fn activate(_: State, _: usize) {}
	pub fn close(_: State, _: usize) {}
	pub fn rank(_: State, _: gmaps_optimal_placement_core::Target) {}
	pub fn make_area(_: State, _: gmaps_optimal_placement_core::Area) {}
	pub fn restep(_: State, _: Option<u32>) {}
	pub async fn communes(_: String) -> Result<Vec<(String, String, u64)>, String> {
		unreachable!("a local resource is fetched in the page alone")
	}
}

#[cfg(feature = "hydrate")]
mod imp {
	use std::rc::Rc;

	use gmaps_optimal_placement_core::{LatLng, model::Summary};
	use gmaps_optimal_placement_overlay::{Legend, Overlay};
	use leptos::prelude::*;
	use wasm_bindgen::{closure::WasmClosure, prelude::*};

	use web_sys::EventSource;

	use super::{State, Tab};
	use crate::{
		pins::Pin,
		run::{Again, Progress, Quote},
		tabs::Pool,
	};

	const YELLOW: &str = "#ffd400";

	thread_local! {
		/// Once the map is mounted. Not in `State`: its `emit` runs inside every call made of it.
		static OVERLAY: std::cell::OnceCell<Overlay> = const { std::cell::OnceCell::new() };
	}

	/// Whatever is on the map, once it is.
	fn overlay(f: impl FnOnce(&Overlay)) {
		OVERLAY.with(|o| o.get().map(f));
	}

	/// What the overlay tells. What the shown payload is and why it is short are the payload's, which
	/// the island holds already.
	#[derive(serde::Deserialize)]
	#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
	enum Told {
		Data(serde::de::IgnoredAny),
		Legend(Legend),
		Notice(serde::de::IgnoredAny),
		Mark(LatLng),
		Competitor(usize),
	}

	#[wasm_bindgen(module = "/src/map_core.js")]
	extern "C" {
		/// The map, or a banner string saying why there is none.
		#[wasm_bindgen(js_name = mount)]
		async fn mount_js(el: web_sys::HtmlElement, lat: f64, lng: f64, zoom: u8, on_pin: &js_sys::Function) -> JsValue;
		#[wasm_bindgen(js_name = recenter)]
		fn recenter_js(el: &web_sys::HtmlElement, lat: f64, lng: f64, zoom: u8);
		#[wasm_bindgen(js_name = pins)]
		fn pins_js(el: &web_sys::HtmlElement, json: &str);
	}

	fn host() -> Option<web_sys::HtmlElement> {
		document().get_element_by_id("map").and_then(|e| e.dyn_into().ok())
	}

	/// Leaked once: the map holds these for the page's whole life, and the island never unmounts.
	fn leak<T: ?Sized + WasmClosure>(c: Closure<T>) -> js_sys::Function {
		c.into_js_value().unchecked_into()
	}

	pub fn wire(s: State) {
		Effect::new(move |ran: Option<()>| {
			if ran.is_some() {
				return;
			}
			leptos::task::spawn_local(async move { boot(s).await });
		});

		let on_key = leak(Closure::<dyn Fn(web_sys::KeyboardEvent)>::new(move |ev: web_sys::KeyboardEvent| key(s, &ev)));
		document().add_event_listener_with_callback("keydown", &on_key).expect("the document takes a keydown listener");

		Effect::new(move |_| {
			let tiers = s.tiers.get();
			s.shown.track();
			if !s.model.with_value(|m| m.as_ref().is_some_and(|m| m.traded().is_some())) {
				return;
			}
			let tune = js_sys::JSON::parse(&serde_json::json!({ "tiers": tiers }).to_string()).expect("serde_json writes JSON");
			overlay(|o| {
				if let Err(e) = o.tune(tune) {
					s.banner.set(Some(format!("⚠ {}", String::from(JsValue::from(e).unchecked_into::<js_sys::Error>().message()))));
				}
			});
		});

		Effect::new(move |_| {
			let layer = s.layer.get();
			s.shown.track();
			overlay(|o| {
				if let Err(e) = o.heat(layer) {
					s.banner.set(Some(format!("⚠ {}", String::from(JsValue::from(e).unchecked_into::<js_sys::Error>().message()))));
				}
			});
		});

		Effect::new(move |_| {
			let on = s.hide_imputed.get();
			s.shown.track();
			overlay(|o| o.hide_imputed(on));
		});

		Effect::new(move |_| {
			let (field, dots, opacity, fade) = (s.field.get(), s.dots.get(), s.opacity.get(), s.fade.get());
			s.mounted.track();
			overlay(|o| {
				o.pressure(field);
				o.competitors(dots);
				o.opacity(opacity);
				o.fade(fade);
			});
		});

		Effect::new(move |_| {
			let (grid, older) = (s.grid.get(), s.older_s.get());
			s.mounted.track();
			overlay(|o| {
				o.grid(grid);
				o.older(older.map(|o| o as f64));
			});
		});

		Effect::new(move |_| {
			let pulling = s.pulling.get();
			s.shown.track();
			let shown = at(s);
			let nodes = pulling.filter(|(of, _)| Some(of) == shown.as_ref()).and_then(|(_, p)| {
				s.model.with_value(|m| {
					let drawn = &m.as_ref()?.payload.sampling.nodes;
					if let Some(stray) = p.nodes.iter().find(|n| !drawn.iter().any(|d| d.at == n.0)) {
						s.banner.set(Some(format!("⚠ the pull asks from {:?}, a node this map does not draw", stray.0)));
					}
					Some(drawn.iter().flat_map(|d| p.of(d.at)).collect::<Vec<u32>>())
				})
			});
			overlay(|o| {
				if let Err(e) = o.pulling(nodes) {
					s.banner.set(Some(format!("⚠ {}", String::from(JsValue::from(e).unchecked_into::<js_sys::Error>().message()))));
				}
			});
		});

		Effect::new(move |_| {
			let term = s.rank_term.get();
			s.shown.track();
			overlay(|o| {
				if let Err(e) = o.rank_term(term) {
					s.banner.set(Some(format!("⚠ {}", String::from(JsValue::from(e).unchecked_into::<js_sys::Error>().message()))));
				}
			});
		});

		Effect::new(move |_| {
			s.selected.track();
			s.refresh_card();
		});

		Effect::new(move |_| {
			let out: Vec<serde_json::Value> = s
				.pins
				.get()
				.iter()
				.map(|p| serde_json::json!({"id": p.id, "lat": p.at[0], "lng": p.at[1], "color": YELLOW, "label": p.label, "title": p.label}))
				.collect();
			if let Some(el) = host().filter(|_| s.mounted.get()) {
				pins_js(&el, &serde_json::to_string(&out).expect("a Vec<Value> serialises"));
			}
		});
	}

	/// The two axes served, and the rankings beside them.
	#[derive(serde::Deserialize)]
	struct Axes {
		categories: Vec<String>,
		locations: Vec<String>,
		rankings: Vec<Ranking>,
		countries: Vec<String>,
		certain: bool,
		old: String,
	}

	#[derive(serde::Deserialize)]
	struct Ranking {
		category: String,
		label: String,
	}

	/// The axes and the saved keys; the first study is picked the way every later one is.
	async fn boot(s: State) {
		let served = match get::<Axes>("/studies.json").await {
			Ok(d) => d,
			Err(e) => return s.banner.set(Some(format!("⚠ what is served never arrived — {e}"))),
		};
		s.categories.set(served.categories);
		s.locations.set(served.locations);
		s.rankings.set(served.rankings.into_iter().map(|r| (r.category, r.label)).collect());
		s.countries.set(served.countries);
		s.certain.set(served.certain);
		s.older.set(served.old);
		match crate::tabs::load_keys().await {
			Ok(Some(k)) => s.keys.set(k),
			Ok(None) => {}
			Err(e) => s.banner.set(Some(format!("⚠ keys — {e}"))),
		}
		s.picker.set(Some(Pool::Study));
	}

	/// Open a study's tab. Mounts the map on the first one.
	async fn add(s: State, tab: Tab) -> Option<usize> {
		let model = tab.model.clone();
		s.tabs.update(|v| v.push(tab));
		if !s.mounted.get_untracked() && !mount(s, &model).await {
			return None;
		}
		Some(s.tabs.with_untracked(Vec::len) - 1)
	}

	/// A study, as a tab that is not open yet.
	async fn fetch(s: State, at: (Option<String>, String)) -> Option<Tab> {
		// a pairing the server has not built yet reads the grid archive and every POI page, which is
		// tens of seconds of nothing to look at
		s.banner.set(Some(format!("building {} …", named(&at))));
		let url = match &at.0 {
			Some(t) => pair("payload", t, &at.1),
			None => format!("/place/{}", js_sys::encode_uri_component(&at.1)),
		};
		built(s, at, text(gloo_net::http::Request::get(&url).build()).await)
	}

	fn named((trade, location): &(Option<String>, String)) -> String {
		match trade {
			Some(t) => format!("{t} in {location}"),
			None => location.clone(),
		}
	}

	fn pair(route: &str, trade: &str, location: &str) -> String {
		format!("/{route}/{}/{}", js_sys::encode_uri_component(trade), js_sys::encode_uri_component(location))
	}

	/// The tab of what the server answered for `at`; the banner, where that is none.
	fn built(s: State, at: (Option<String>, String), answer: Result<String, String>) -> Option<Tab> {
		let built = answer.and_then(|json| {
			let payload = serde_json::from_str(&json).map_err(|e| format!("it did not parse — {e}"))?;
			let model = gmaps_optimal_placement_core::Model::try_new(payload).map_err(|e| format!("{e:#}"))?;
			Ok((Rc::<str>::from(json), Rc::new(model)))
		});
		let (json, model) = match built {
			Ok(b) => b,
			Err(e) => {
				s.banner.set(Some(format!("⚠ {} — {e}", named(&at))));
				return None;
			}
		};
		s.banner.set(None);
		let summary = Summary::of(&model);
		Some(Tab {
			at,
			label: model.payload.name.clone(),
			layer: summary.layers.first().map(|l| l.id.clone()),
			hide_imputed: false,
			tiers: model.traded().map_or_else(Vec::new, |t| t.selection().tiers),
			pins: Vec::new(),
			selected: None,
			json,
			model,
		})
	}

	/// The live signals, back into the tab they belong to.
	fn stash(s: State) {
		let i = s.active.get_untracked();
		s.tabs.update(|v| {
			let Some(t) = v.get_mut(i) else { return };
			t.layer = s.layer.get_untracked();
			t.hide_imputed = s.hide_imputed.get_untracked();
			t.tiers = s.tiers.get_untracked();
			t.pins = s.pins.get_untracked();
			t.selected = s.selected.get_untracked();
		});
	}

	/// A tab, into the live signals and onto the overlay.
	fn adopt(s: State, i: usize) {
		let t = s.tabs.with_untracked(|v| v[i].clone());
		s.active.set(i);
		s.model.set_value(Some(t.model.clone()));
		overlay(|o| o.show(Some(t.json.to_string()), false));
		s.layer.set(t.layer);
		s.hide_imputed.set(t.hide_imputed);
		s.tiers.set(t.tiers);
		s.pins.set(t.pins);
		s.report.set(None);
		s.selected.set(t.selected);
		s.competitor.set(None);
		s.rank_term.set(None);
		s.summary.set(Some(Summary::of(&t.model)));
		s.shown.update(|n| *n += 1);
		// a tab carries its own, so switching away from a refusal does not leave it over the next map
		s.banner.set(t.model.payload.notice.as_ref().map(|n| format!("⚠ {}", n.text)));
		document().set_title(&t.model.payload.name);
		if let Some(el) = host().filter(|_| s.mounted.get_untracked()) {
			recenter_js(&el, t.model.payload.center[0], t.model.payload.center[1], t.model.payload.zoom);
		}
	}

	pub fn activate(s: State, i: usize) {
		if i == s.active.get_untracked() {
			return;
		}
		stash(s);
		adopt(s, i);
	}

	/// An already-open study is switched to rather than fetched twice.
	///
	/// Not `leptos::task::spawn_local`: the picker closes itself on the way in, and a task owned by a
	/// component that is being disposed is dropped rather than run.
	pub fn open(s: State, trade: Option<String>, location: String) {
		wasm_bindgen_futures::spawn_local(async move {
			let at = (trade, location);
			if let Some(i) = s.tabs.with_untracked(|v| v.iter().position(|t| t.at == at)) {
				return activate(s, i);
			}
			stash(s);
			let Some(tab) = fetch(s, at).await else { return };
			if let Some(i) = add(s, tab).await {
				adopt(s, i);
			}
		});
	}

	/// The active tab's pairing.
	pub fn at(s: State) -> Option<(Option<String>, String)> {
		s.tabs.with_untracked(|v| Some(v.get(s.active.get_untracked())?.at.clone()))
	}

	/// What a run of `at` buys, to be confirmed; run at once where the server was told it is certain.
	pub fn quote(s: State, at: (Option<String>, String)) {
		wasm_bindgen_futures::spawn_local(async move {
			let trade = at.0.clone().expect("Run is disabled without a category");
			s.banner.set(Some(format!("pricing {} …", named(&at))));
			let quote = text(gloo_net::http::Request::post(&pair("quote", &trade, &at.1)).build())
				.await
				.and_then(|json| serde_json::from_str::<Quote>(&json).map_err(|e| format!("it did not parse — {e}")));
			match quote {
				Err(e) => s.banner.set(Some(format!("⚠ {} — {e}", named(&at)))),
				Ok(_) if s.certain.get_untracked() => run(s, at, Again::Every),
				Ok(quote) => {
					s.banner.set(None);
					s.confirm.set(Some((at, quote)));
				}
			}
		});
	}

	/// `at` bought, and `again` of what is held of it, into its tab.
	pub fn run(s: State, at: (Option<String>, String), again: Again) {
		wasm_bindgen_futures::spawn_local(async move {
			let trade = at.0.clone().expect("Run is disabled without a category");
			s.banner.set(Some(format!("running {}: the conductor buys it, which takes minutes …", named(&at))));
			s.running.set(true);
			let heard = EventSource::new(&pair("pulling", &trade, &at.1)).expect("an EventSource of this page's own origin opens");
			let on = {
				let at = at.clone();
				Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
					let said = ev.data().as_string().expect("an event's data is text");
					let p: Option<Progress> = serde_json::from_str(&said).expect("the server's own Progress");
					s.pulling.set(p.map(|p| (at.clone(), p)));
				})
			};
			heard.set_onmessage(Some(on.as_ref().unchecked_ref()));
			let answer = text(gloo_net::http::Request::post(&pair("run", &trade, &at.1)).json(&again)).await;
			heard.close();
			drop(on);
			s.pulling.set(None);
			s.running.set(false);
			let Some(tab) = built(s, at.clone(), answer) else { return };
			stash(s);
			let i = match s.tabs.with_untracked(|v| v.iter().position(|t| t.at == at)) {
				Some(i) => {
					s.tabs.update(|v| {
						let (pins, hide_imputed) = (std::mem::take(&mut v[i].pins), v[i].hide_imputed);
						v[i] = Tab { pins, hide_imputed, ..tab };
					});
					Some(i)
				}
				None => add(s, tab).await,
			};
			if let Some(i) = i {
				adopt(s, i);
			}
		});
	}

	pub fn close(s: State, i: usize) {
		let active = s.active.get_untracked();
		// the tab being closed is discarded, so only a different one is worth writing back
		if i != active {
			stash(s);
		}
		s.tabs.update(|v| {
			v.remove(i);
		});
		let left = s.tabs.with_untracked(Vec::len);
		if left == 0 {
			return blank(s);
		}
		let next = if i < active { active - 1 } else { active.min(left - 1) };
		adopt(s, next);
	}

	/// No tabs: the panel, the report and the map all say so.
	fn blank(s: State) {
		s.active.set(0);
		s.model.set_value(None);
		overlay(|o| o.show(None, false));
		s.summary.set(None);
		s.legend.set(None);
		s.report.set(None);
		s.selected.set(None);
		s.pins.set(Vec::new());
		s.tiers.set(Vec::new());
		s.layer.set(None);
		document().set_title("studies");
	}

	/// A ranking of `target` over the active tab's area, as a study of its own, opened.
	pub fn rank(s: State, target: gmaps_optimal_placement_core::Target) {
		wasm_bindgen_futures::spawn_local(async move {
			let Some((Some(c), l)) = at(s) else { unreachable!("a card ranks only under a category") };
			let made = text(gloo_net::http::Request::post(&pair("rank", &c, &l)).json(&target))
				.await
				.and_then(|j| serde_json::from_str::<String>(&j).map_err(|e| format!("it did not parse — {e}")));
			let label = match made {
				Ok(label) => label,
				Err(e) => return s.banner.set(Some(format!("⚠ ranking {} — {e}", target.name))),
			};
			s.rankings.update(|v| {
				let r = (c.clone(), label.clone());
				if !v.contains(&r) {
					v.push(r);
				}
			});
			s.competitor.set(None);
			open(s, Some(c), label);
		});
	}

	/// Every place a city can be in `country`: code, name, people.
	pub async fn communes(country: String) -> Result<Vec<(String, String, u64)>, String> {
		get(&format!("/communes/{}", js_sys::encode_uri_component(&country))).await
	}

	/// `area` as a location of its own, under every category, opened on its own.
	pub fn make_area(s: State, area: gmaps_optimal_placement_core::Area) {
		wasm_bindgen_futures::spawn_local(async move {
			let made = text(gloo_net::http::Request::post("/area").json(&area))
				.await
				.and_then(|j| serde_json::from_str::<String>(&j).map_err(|e| format!("it did not parse — {e}")));
			let label = match made {
				Ok(label) => label,
				Err(e) => return s.banner.set(Some(format!("⚠ a new area — {e}"))),
			};
			s.locations.update(|v| {
				if !v.contains(&label) {
					v.push(label.clone());
				}
			});
			s.area_form.set(false);
			open(s, None, label);
		});
	}

	/// The active tab's location at `step`, none being the one read off its people, opened under its
	/// category.
	pub fn restep(s: State, step: Option<u32>) {
		let (trade, location) = at(s).expect("the step is set over a study shown");
		wasm_bindgen_futures::spawn_local(async move {
			let made = text(gloo_net::http::Request::post(&format!("/step/{}", js_sys::encode_uri_component(&location))).json(&step))
				.await
				.and_then(|j| serde_json::from_str::<String>(&j).map_err(|e| format!("it did not parse — {e}")));
			let label = match made {
				Ok(label) => label,
				Err(e) => return s.banner.set(Some(format!("⚠ {location} at another step — {e}"))),
			};
			s.locations.update(|v| {
				if !v.contains(&label) {
					v.push(label.clone());
				}
			});
			open(s, trade, label);
		});
	}

	/// A pin and its card.
	fn mark(s: State, at: [f64; 2]) {
		s.marked.set(Some(at));
		let id = s.fresh_id();
		s.pins.update(|v| v.push(Pin { id: id.clone(), at, label: None }));
		s.open(&id);
	}

	fn persist_keys(s: State) {
		let keys = s.keys.get_untracked();
		leptos::task::spawn_local(async move {
			if let Err(e) = crate::tabs::save_keys(keys).await {
				s.banner.set(Some(format!("⚠ the key file was not written — {e}")));
			}
		});
	}

	/// Digits jump by position; everything else is looked up in the keymap. A modifier or a text
	/// input means the key was not meant for the map.
	fn key(s: State, ev: &web_sys::KeyboardEvent) {
		let k = ev.key();
		if ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
			return;
		}
		if k == "Escape" {
			s.arming.set(None);
			s.picker.set(None);
			s.confirm.set(None);
			s.settings.set(false);
			return;
		}
		if s.settings.get_untracked() {
			// a rebind takes one character; anything else leaves the row armed
			if let Some(label) = s.arming.get_untracked().filter(|_| k.chars().count() == 1) {
				ev.prevent_default();
				s.arming.set(None);
				s.keys.update(|m| m.set(label, k));
				persist_keys(s);
			}
			return;
		}
		if s.picker.get_untracked().is_some() || s.confirm.get_untracked().is_some() {
			return;
		}
		if ev
			.target()
			.and_then(|t| t.dyn_into::<web_sys::Element>().ok())
			.is_some_and(|t| matches!(t.tag_name().as_str(), "INPUT" | "SELECT" | "TEXTAREA"))
		{
			return;
		}
		if k == "Backspace" {
			if let Some(id) = s.selected.get_untracked() {
				ev.prevent_default();
				crate::pins::forget(s, id);
			}
			return;
		}
		let n = s.tabs.with_untracked(Vec::len);
		if let Ok(d) = k.parse::<usize>() {
			let i = if d == 0 { n.checked_sub(1) } else { (d <= n).then(|| d - 1) };
			if let Some(i) = i {
				ev.prevent_default();
				activate(s, i);
			}
			return;
		}
		let m = s.keys.get_untracked();
		let at = s.active.get_untracked();
		let ours = match k {
			_ if k == m.open => {
				s.picker.set(Some(Pool::Study));
				true
			}
			_ if k == m.find => {
				s.picker.set(Some(Pool::Open));
				true
			}
			_ if n == 0 => false,
			_ if k == m.prev => {
				activate(s, (at + n - 1) % n);
				true
			}
			_ if k == m.next => {
				activate(s, (at + 1) % n);
				true
			}
			_ if k == m.close => {
				close(s, at);
				true
			}
			_ => false,
		};
		// a field focused by a keydown receives that key's character, so without this the key that
		// opened it is the field's first character
		if ours {
			ev.prevent_default();
		}
	}

	async fn get<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
		serde_json::from_str(&text(gloo_net::http::Request::get(url).build()).await?).map_err(|e| format!("it did not parse — {e}"))
	}

	async fn text(req: Result<gloo_net::http::Request, gloo_net::Error>) -> Result<String, String> {
		match req.map_err(|e| e.to_string())?.send().await {
			Err(e) => Err(e.to_string()),
			Ok(r) if !r.ok() => Err(r.text().await.unwrap_or_else(|_| r.status_text())),
			Ok(r) => r.text().await.map_err(|e| format!("it never arrived whole — {e}")),
		}
	}

	/// The one `google.maps` instance and the overlay on it, on the first study to arrive. Their
	/// callbacks read the live signals, so they outlive every tab switch.
	async fn mount(s: State, model: &gmaps_optimal_placement_core::Model) -> bool {
		let Some(el) = host() else {
			s.banner.set(Some("⚠ the map host element is missing".to_owned()));
			return false;
		};
		let on_pin = leak(Closure::<dyn Fn(String)>::new(move |id: String| s.open(&id)));
		let emit = leak(Closure::<dyn Fn(JsValue)>::new(move |e: JsValue| {
			let e = String::from(js_sys::JSON::stringify(&e).expect("the overlay tells plain data"));
			match serde_json::from_str::<Told>(&e).expect("the overlay tells its own Event") {
				Told::Legend(l) => s.legend.set(Some(l)),
				Told::Mark(at) => mark(s, [at.lat, at.lng]),
				Told::Competitor(i) => s.competitor.set(Some(i)),
				Told::Data(_) | Told::Notice(_) => {}
			}
		}));

		let (c, zoom) = (model.payload.center, model.payload.zoom);
		let map = mount_js(el, c[0], c[1], zoom, &on_pin).await;
		if let Some(msg) = map.as_string() {
			s.banner.set(Some(msg));
			return false;
		}
		OVERLAY.with(|o| assert!(o.set(Overlay::new(map, emit)).is_ok(), "mounted once"));
		s.mounted.set(true);
		true
	}
}
