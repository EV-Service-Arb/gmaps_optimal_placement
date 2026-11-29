//! The tab bar, the study picker and the key bindings behind them.
//!
//! A tab is one study's snapshot of the controls — λ, layer, tiers, pins, the open card — and the
//! `Model` those controls read. Switching writes the live signals back into the tab being left and
//! reads the next one into them; there is never a second `google.maps` instance.
//!
//! ```text
//!   GET /studies.json   categories, locations: the two axes the CLI was given
//!        │
//!   ┌────┴──── t ─→ Pool::Study    a field per axis, what and where; Load spends the pair
//!   │  Picker                      ↑ also where the page starts
//!   │                              the category field ends in NO_TRADE — the city, unpriced
//!   └───────── f ─→ Pool::Open     filter the open tabs, switch to one
//! ```
//!
//! One field per axis rather than one list of every pairing: a study is a point on a product, and an
//! agglomeration times a trade list is a long list to read when what you know is one coordinate.
//! Both fields are live at once, so a pairing is two choices in either order — which is what a step
//! sequence could not do, having already spent the first choice by the time the second is on
//! screen. Neither field loads anything on its own; Load spends the pair, and marks whichever
//! field is still empty. Run buys the pair again, whole (`run`), then loads it. Both open on the active tab's.
//!
//! [`NO_TRADE`] sits at the end of the category field rather than at its head: a city on its own is the
//! cheap question, not the usual one, and the highlight opens on whatever a field's first row is.
//!
//! Chrome consumes `Ctrl+T`, `Ctrl+W` and `Ctrl+1..9` before a page sees them, so the defaults are
//! bare keys. The map affords it: the keymap stands aside while a text input has the caret.
#[cfg(feature = "ssr")]
use std::path::PathBuf;

use ev_lib::uikit_leptos::{Button, ButtonVariant, Command, CommandEmpty, CommandInput, CommandItem, CommandList};
use leptos::prelude::*;
use serde::{Deserialize, Serialize};

use crate::map::State;

/// The last row of the category field: a location built from the statistical archive alone, which
/// is every layer a trade did not add and not one billed call.
pub const NO_TRADE: &str = "(no category · grid only)";

/// The last row of the location field: an area not studied yet.
const NEW_AREA: &str = "+ new area";

/// The picker's frame. Tailwind over the kit's tokens, like the `Command`s inside it; `map.css` does
/// not reach in.
const PICKER: &str = "absolute top-12 left-1/2 z-9 flex -translate-x-1/2 items-start gap-2 rounded-lg border border-border bg-background p-2 text-ink shadow-lg";

/// Which set the picker is filtering, and so how many fields it puts up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pool {
	/// The product served, as one field per axis. Loading the pair opens the tab.
	Study,
	/// The open tabs; loading one switches to it.
	#[cfg(feature = "hydrate")]
	Open,
}
/// The bare keys, one per action. Digits jump to a tab by position and are not rebindable — there is
/// nothing to rebind them to.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)] // a binding added since the file was written was never rebound
pub struct Keymap {
	pub prev: String,
	pub next: String,
	pub close: String,
	pub open: String,
	pub find: String,
}
impl Keymap {
	/// In the order the settings panel lists them.
	fn rows(&self) -> [(&'static str, &str); 5] {
		[
			("previous tab", &self.prev),
			("next tab", &self.next),
			("close the tab", &self.close),
			("open a study", &self.open),
			("find an open tab", &self.find),
		]
	}

	#[cfg(feature = "hydrate")]
	pub fn set(&mut self, label: &str, key: String) {
		let slot = match label {
			"previous tab" => &mut self.prev,
			"next tab" => &mut self.next,
			"close the tab" => &mut self.close,
			"open a study" => &mut self.open,
			"find an open tab" => &mut self.find,
			other => unreachable!("the panel only lists rows(): {other:?}"),
		};
		*slot = key;
	}
}

impl Default for Keymap {
	fn default() -> Self {
		Self {
			prev: "[".to_owned(),
			next: "]".to_owned(),
			close: "w".to_owned(),
			open: "t".to_owned(),
			find: "f".to_owned(),
		}
	}
}

/// Config, not data: a keyboard layout is how this machine is driven, and it does not sit beside the
/// pins.
#[server(input = leptos::server_fn::codec::Json)]
pub async fn save_keys(keys: Keymap) -> Result<(), ServerFnError> {
	let json = serde_json::to_string_pretty(&keys).map_err(|e| ServerFnError::new(format!("{e}")))?;
	std::fs::write(path()?, json).map_err(|e| ServerFnError::new(format!("writing the key file: {e}")))
}

#[server]
pub async fn load_keys() -> Result<Option<Keymap>, ServerFnError> {
	match std::fs::read_to_string(path()?) {
		Ok(s) => Ok(Some(serde_json::from_str(&s).map_err(|e| ServerFnError::new(format!("parsing the key file: {e}")))?)),
		Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
		Err(e) => Err(ServerFnError::new(format!("reading the key file: {e}"))),
	}
}

#[component]
pub fn TabBar(state: State) -> impl IntoView {
	view! {
		<div id="tabs">
			{move || {
				state
					.tabs
					.get()
					.into_iter()
					.enumerate()
					.map(|(i, t)| {
						view! {
							<span
								class="tab"
								class:on=move || state.active.get() == i
								on:click=move |_| crate::map::activate(state, i)
							>
								<span class="name" title=t.label.clone()>
									{t.label.clone()}
								</span>
								<span
									class="x"
									title="close"
									on:click=move |ev| {
										ev.stop_propagation();
										crate::map::close(state, i);
									}
								>
									"●"
								</span>
							</span>
						}
					})
					.collect_view()
			}}
			<span
				class="tab add"
				title="open a study"
				on:click=move |_| state.picker.set(Some(Pool::Study))
			>
				"+"
			</span>
			<span
				id="gear"
				title="key bindings"
				on:click=move |_| {
					state.arming.set(None);
					state.settings.update(|v| *v = !*v);
				}
			>
				"⚙"
			</span>
		</div>
	}
}

/// `Pool::Study` is one uikit `Command` per axis and a Load: each field filters and picks on its own,
/// and only Load spends the pair. `Pool::Open` is one `Command` whose pick is the switch. `Escape`
/// is `map::key`'s, which the field lets through.
#[component]
pub fn Picker(state: State, pool: Pool) -> impl IntoView {
	let root = NodeRef::<leptos::html::Div>::new();
	// the overlay is modal, so typing goes to its first field
	Effect::new(move |_| {
		use leptos::wasm_bindgen::JsCast;
		if let Some(el) = root.get() {
			el.query_selector("input")
				.expect("a valid selector")
				.expect("every pool puts up a field")
				.unchecked_into::<leptos::web_sys::HtmlElement>()
				.focus()
				.expect("the picker's field takes focus");
		}
	});
	match pool {
		Pool::Study => {
			// the outer `None` is no pick; the inner one is NO_TRADE, the row the server has no file for
			let (t, l) = crate::map::at(state).unzip();
			let (trade, location) = (RwSignal::new(t), RwSignal::new(l));
			let tried = RwSignal::new(false);
			let load = move |_| match (trade.get_untracked(), location.get_untracked()) {
				(Some(trade), Some(location)) => {
					state.picker.set(None);
					crate::map::open(state, trade, location);
				}
				_ => tried.set(true),
			};
			let run = move |_| match (trade.get_untracked(), location.get_untracked()) {
				(Some(trade), Some(location)) => {
					state.picker.set(None);
					crate::map::quote(state, (trade, location));
				}
				_ => tried.set(true),
			};
			view! {
				<div id="picker" class=PICKER node_ref=root>
					<Command class="w-64 border border-border">
						<CommandInput
							placeholder="what is being sold"
							invalid=Signal::derive(move || tried.get() && trade.with(Option::is_none))
						/>
						<CommandList>
							<CommandEmpty>"no such category"</CommandEmpty>
							{move || {
								state
									.categories
									.get()
									.into_iter()
									.map(Some)
									.chain([None])
									.map(|t| {
										let name = match &t {
											Some(t) => t.clone(),
											None => NO_TRADE.to_owned(),
										};
										let at = t.clone();
										view! {
											<Pick
												name
												picked=Signal::derive(move || trade.with(|p| p.as_ref() == Some(&at)))
												on_select=Callback::new(move |_| trade.set(Some(t.clone())))
											/>
										}
									})
									.collect_view()
							}}
						</CommandList>
					</Command>
					<Command class="w-64 border border-border">
						<CommandInput
							placeholder="and where"
							invalid=Signal::derive(move || tried.get() && location.with(Option::is_none))
						/>
						<CommandList>
							<CommandEmpty>"no such location"</CommandEmpty>
							{move || {
								state
									.locations
									.get()
									.into_iter()
									.map(|l| {
										let at = l.clone();
										view! {
											<Pick
												name=l.clone()
												picked=Signal::derive(move || location.with(|p| p.as_ref() == Some(&at)))
												on_select=Callback::new(move |_| location.set(Some(l.clone())))
											/>
										}
									})
									.collect_view()
							}}
							<CommandItem
								value=NEW_AREA.to_owned()
								on_select=Callback::new(move |_| {
									state.picker.set(None);
									state.area_form.set(true);
								})
							>
								<span class="truncate">{NEW_AREA}</span>
							</CommandItem>
						</CommandList>
					</Command>
					{move || {
						(!state.rankings.with(Vec::is_empty))
							.then(|| {
								view! {
									<Command class="w-72 border border-border">
										<CommandInput placeholder="or a ranking" />
										<CommandList>
											<CommandEmpty>"no such ranking"</CommandEmpty>
											{state
												.rankings
												.get()
												.into_iter()
												.map(|(c, l)| {
													let name = format!("{l} · {c}");
													view! {
														<CommandItem
															value=name.clone()
															on_select=Callback::new(move |_| {
																state.picker.set(None);
																crate::map::open(state, Some(c.clone()), l.clone());
															})
														>
															<span class="truncate" title=name.clone()>
																{name.clone()}
															</span>
														</CommandItem>
													}
												})
												.collect_view()}
										</CommandList>
									</Command>
								}
							})
					}}
					<Button on_click=Callback::new(load)>"Load"</Button>
					<Button
						variant=ButtonVariant::Outline
						title="buy everything this study is built from, whatever of it is held"
						disabled=Signal::derive(move || trade.with(|t| matches!(t, Some(None))))
						on_click=Callback::new(run)
					>
						"Run"
					</Button>
				</div>
			}
			.into_any()
		}
		#[cfg(feature = "hydrate")]
		Pool::Open => view! {
			<div id="picker" class=PICKER node_ref=root>
				<Command class="w-80 border border-border">
					<CommandInput placeholder="find an open tab" />
					<CommandList>
						<CommandEmpty>"no such tab"</CommandEmpty>
						{move || {
							state
								.tabs
								.get()
								.into_iter()
								.enumerate()
								.map(|(i, t)| {
									let label = t.label;
									view! {
										<CommandItem
											value=label.clone()
											on_select=Callback::new(move |_| {
												state.picker.set(None);
												crate::map::activate(state, i);
											})
										>
											<span class="truncate">{label.clone()}</span>
										</CommandItem>
									}
								})
								.collect_view()
						}}
					</CommandList>
				</Command>
			</div>
		}
		.into_any(),
	}
}

/// Click a key, then press the new one — the press is read off the document, in `map::key`.
#[component]
pub fn Settings(state: State) -> impl IntoView {
	view! {
		<div id="settings" class="panel">
			<h4>"Keys"</h4>
			{move || {
				state
					.keys
					.get()
					.rows()
					.map(|(label, key)| {
						let key = key.to_owned();
						view! {
							<div class="row">
								<label>{label}</label>
								<button class="sec" on:click=move |_| state.arming.set(Some(label))>
									{move || {
										if state.arming.get() == Some(label) { "…".to_owned() } else { key.clone() }
									}}
								</button>
							</div>
						}
					})
					.collect_view()
			}}
			<div class="note">
				"1–9 jump to a tab, 0 to the last. Click a key, then press the new one."
			</div>
			<button on:click=move |_| {
				state.arming.set(None);
				state.settings.set(false);
			}>"Close"</button>
		</div>
	}
}

/// A location of a kind the page makes: a city by its commune, framed by its Core or its Hull, or a
/// point on the map, by a name and a radius.
#[component]
pub fn NewArea(state: State) -> impl IntoView {
	use gmaps_optimal_placement_core::{Area, Cover, LatLng, Sampling};
	let mode = RwSignal::new(Mode::Core);
	let country = RwSignal::new(state.countries.with_untracked(|c| c.first().cloned()));
	let query = RwSignal::new(String::new());
	let commune: RwSignal<Option<(String, String)>> = RwSignal::new(None);
	let name = RwSignal::new(String::new());
	let radius_km = RwSignal::new(2.);
	let rings = RwSignal::new(false);
	// fetched once a city is asked for: the first list is a scan of the whole archive
	let communes = LocalResource::new(move || {
		let c = country.get();
		async move {
			match c {
				Some(c) => crate::map::communes(c).await,
				None => Err("no country is served".to_owned()),
			}
		}
	});
	let found = move || -> Result<Vec<(String, String, u64)>, String> {
		let q = fold(&query.get());
		let mut all: Vec<(String, String, u64)> = communes.get().ok_or_else(|| "listing the communes …".to_owned())??;
		all.retain(|(_, n, _)| !q.is_empty() && fold(n).contains(&q));
		all.sort_by(|a, b| b.2.cmp(&a.2));
		all.truncate(8);
		Ok(all)
	};
	let made = move || -> Option<Area> {
		let country = country.get()?.parse().ok()?;
		Some(match mode.get() {
			Mode::Core | Mode::Hull => {
				let (place, name) = commune.get()?;
				Area::City {
					slug: slug(&name)?,
					country,
					place,
					cover: if mode.get() == Mode::Core { Cover::Core } else { Cover::Hull },
				}
			}
			Mode::Point => {
				let at = state.marked.get()?;
				Area::Point {
					slug: slug(&name.get())?,
					country,
					center: LatLng { lat: at[0], lng: at[1] },
					radius_m: radius_km.get() * 1000.,
					sampling: if rings.get() { Sampling::Rings } else { Sampling::Lattice },
				}
			}
		})
	};
	view! {
		<div class="panel" id="newArea">
			<div class="acts">
				<button class="act no" title="close" on:click=move |_| state.area_form.set(false)>
					"✕"
				</button>
			</div>
			<h4>"New area"</h4>
			<div class="row">
				{[(Mode::Core, "city · Core"), (Mode::Hull, "city · Hull"), (Mode::Point, "point")]
					.into_iter()
					.map(|(m, label)| {
						let id = format!("mode-{label}");
						view! {
							<input
								type="radio"
								name="mode"
								id=id.clone()
								prop:checked=move || mode.get() == m
								on:change=move |_| mode.set(m)
							/>
							<label for=id>{label}</label>
						}
					})
					.collect_view()}
			</div>
			{move || {
				(state.countries.with(Vec::len) > 1)
					.then(|| {
						view! {
							<select on:change=move |ev| {
								country.set(Some(event_target_value(&ev)))
							}>
								{state
									.countries
									.get()
									.into_iter()
									.map(|c| {
										let on = c.clone();
										view! {
											<option prop:selected=move || {
												country.with(|x| x.as_ref() == Some(&on))
											}>{c}</option>
										}
									})
									.collect_view()}
							</select>
						}
					})
			}}
			{move || match mode.get() {
				Mode::Core | Mode::Hull => {
					view! {
						<input
							type="text"
							id="commune"
							placeholder="commune"
							prop:value=move || query.get()
							on:input=move |ev| {
								query.set(event_target_value(&ev));
								commune.set(None);
							}
						/>
						{move || match found() {
							Err(e) => view! { <div class="note">{e}</div> }.into_any(),
							Ok(rows) => {
								rows
									.into_iter()
									.map(|(code, n, people)| {
										let (c, picked) = ((code.clone(), n.clone()), code.clone());
										view! {
											<div
												class="cat commune"
												class:on=move || commune.with(|p| p.as_ref().is_some_and(|p| p.0 == picked))
												on:click=move |_| commune.set(Some(c.clone()))
											>
												{format!("{n} · {code} · {people} people")}
											</div>
										}
									})
									.collect_view()
									.into_any()
							}
						}}
					}
						.into_any()
				}
				Mode::Point => {
					view! {
						<input
							type="text"
							id="pointName"
							placeholder="name (required)"
							prop:value=move || name.get()
							on:input=move |ev| name.set(event_target_value(&ev))
						/>
						<div class="row">
							<label for="pointKm">"radius"</label>
							<input
								type="number"
								id="pointKm"
								min="0.2"
								max="50"
								step="0.1"
								prop:value=move || radius_km.get().to_string()
								on:input=move |ev| {
									if let Ok(v) = event_target_value(&ev).parse::<f64>() {
										radius_km.set(v);
									}
								}
							/>
							<span>"km"</span>
						</div>
						<div class="row">
							<input
								type="checkbox"
								id="pointRings"
								prop:checked=move || rings.get()
								on:change=move |ev| rings.set(event_target_checked(&ev))
							/>
							<label for="pointRings">"on rings about it, not a lattice"</label>
						</div>
						<div class="note">
							{move || match state.marked.get() {
								Some(at) => {
									format!("at {:.5}, {:.5} — right-click the map to move it", at[0], at[1])
								}
								None => "right-click the map where it is".to_owned(),
							}}
						</div>
					}
						.into_any()
				}
			}}
			<button
				id="makeArea"
				prop:disabled=move || made().is_none()
				on:click=move |_| crate::map::make_area(state, made().expect("disabled without one"))
			>
				"Make it"
			</button>
		</div>
	}
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
	Core,
	Hull,
	Point,
}

/// `[a-z0-9-]`, out of a name; none out of one with no letter or digit.
fn slug(name: &str) -> Option<String> {
	let folded = fold(name);
	let s: String = folded.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
	(!s.is_empty()).then(|| s.chars().take(64).collect::<String>().trim_end_matches('-').to_owned())
}

/// Lowercase, without the accents a French place name and a search for it disagree about.
fn fold(s: &str) -> String {
	s.to_lowercase()
		.chars()
		.map(|c| match c {
			'à' | 'â' | 'ä' | 'á' => 'a',
			'é' | 'è' | 'ê' | 'ë' => 'e',
			'î' | 'ï' | 'í' => 'i',
			'ô' | 'ö' | 'ó' => 'o',
			'ù' | 'û' | 'ü' | 'ú' => 'u',
			'ÿ' => 'y',
			'ç' => 'c',
			'œ' => 'o',
			other => other,
		})
		.collect()
}

#[cfg(feature = "ssr")]
fn path() -> Result<PathBuf, ServerFnError> {
	xdg::BaseDirectories::with_prefix("gmaps_optimal_placement")
		.place_config_file("keys.json")
		.map_err(|e| ServerFnError::new(format!("placing the key file: {e}")))
}

/// A row that stays marked once picked, whatever the query does after.
#[component]
fn Pick(name: String, picked: Signal<bool>, on_select: Callback<String>) -> impl IntoView {
	view! {
		<CommandItem value=name.clone() on_select>
			<span class="truncate" title=name.clone()>
				{name.clone()}
			</span>
			{move || {
				picked
					.get()
					.then(|| {
						view! {
							<svg
								xmlns="http://www.w3.org/2000/svg"
								viewBox="0 0 24 24"
								fill="none"
								stroke="currentColor"
								stroke-width="2"
								stroke-linecap="round"
								stroke-linejoin="round"
								class="ml-auto text-primary-ink"
								role="img"
								aria-label="picked"
							>
								<path d="M20 6 9 17l-5-5"></path>
							</svg>
						}
					})
			}}
		</CommandItem>
	}
}
