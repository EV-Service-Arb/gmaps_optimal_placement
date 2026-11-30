//! The server half: the page, the two axes, and a payload per pairing — each built by the library
//! from what the host's `Work` holds, as the conductor builds its own.
//!
//! `LeptosOptions` is built here rather than read from `Cargo.toml`: this ships inside the CLI,
//! which runs from wherever it is, and its `--port` has to win over a manifest it may never see.
use std::{
	collections::HashMap,
	convert::Infallible,
	net::SocketAddr,
	path::PathBuf,
	process::Stdio,
	sync::{Arc, RwLock},
	time::Duration,
};

use axum::{
	Json, Router,
	extract::Path as UrlPath,
	http::{HeaderMap, StatusCode, header},
	response::sse::{Event, Sse},
	routing::{get, post},
};
use eyre::{Result, WrapErr};
use futures_util::{Stream, stream};
use gmaps_optimal_placement::Work;
use gmaps_optimal_placement_core::{Area, Category, Country, Definition, Target};
use leptos::prelude::*;
use strum::VariantArray;
use tokio::{
	sync::{Notify, watch},
	time::{sleep, timeout},
};
use v_utils::Timeframe;

use crate::run::{Again, Buyer, Progress};

/// A `Work` per build: the CLI's holds a read-only sqlite connection, which does not cross threads.
pub type Works = Arc<dyn Fn() -> Result<Work> + Send + Sync>;

type Slot = Arc<tokio::sync::Mutex<Option<axum::body::Bytes>>>;
/// A study's run under way, as far as it got.
type Pulling = Arc<watch::Sender<Option<Progress>>>;

/// A study as the picker names it: a category's label, none for the location on its own, and a
/// location's or a ranking's.
type At = (Option<String>, String);

type Shared = Arc<RwLock<Pool>>;
/// `categories` is the category axis, each by the label the picker shows; `studied` is every
/// definition a host kept, whose areas are the location axis and whose targets are the rankings.
/// `site` is where `wasm-bindgen` put the client, as `pkg/`. `open` opens the page in the default
/// browser, and the server and the pages on it then end together. `certain`: a run is not
/// confirmed, and the panel may pull. `old`: how far back is old, until the page says otherwise.
#[expect(clippy::too_many_arguments, reason = "the CLI's one call")]
pub fn serve(
	addr: SocketAddr,
	site: PathBuf,
	maps_key: String,
	categories: Vec<(String, Category)>,
	studied: Vec<Definition>,
	works: Works,
	buyer: Arc<dyn Buyer>,
	certain: bool,
	old: Timeframe,
	open: bool,
) -> Result<()> {
	let pkg = site.join("pkg");
	let built = pkg.join("gmaps_optimal_placement_web.js");
	eyre::ensure!(built.exists(), "no client build at {} — the flake's `dev` app builds it", built.display());

	let mut pool = Pool { categories, ..Pool::default() };
	let mut areas: Vec<Area> = Vec::new();
	for d in &studied {
		if !areas.contains(&d.area) {
			areas.push(d.area.clone());
		}
	}
	areas.sort_by_key(extent);
	for a in areas {
		pool.area(a);
	}
	for d in studied.into_iter().filter(|d| d.target.is_some()) {
		let category = pool.categories.iter().find(|(_, c)| Some(c) == d.category.as_ref()).map(|(k, _)| k.clone());
		// a ranking of a category not served is not one this view shows
		if let Some(k) = category {
			pool.ranking(k, d);
		}
	}
	eyre::ensure!(!pool.locations.is_empty(), "no location to serve");
	let (n_categories, n_locations) = (pool.categories.len(), pool.locations.len());
	let pool: Shared = Arc::new(RwLock::new(pool));
	let ours = [format!("http://{addr}"), format!("http://localhost:{}", addr.port())];
	let axes = {
		let pool = pool.clone();
		move || {
			let p = pool.read().expect("no writer panics");
			json(
				serde_json::json!({
					"categories": p.categories.iter().map(|(k, _)| k).collect::<Vec<_>>(),
					"locations": p.locations.iter().map(|(l, _)| l).collect::<Vec<_>>(),
					"rankings": p.rankings.iter().map(|(c, l)| serde_json::json!({"category": c, "label": l})).collect::<Vec<_>>(),
					"countries": Country::VARIANTS,
					"certain": certain,
					"old": old,
				})
				.to_string(),
			)
		}
	};
	let (quoted, ran) = ((pool.clone(), buyer.clone(), ours.clone()), (pool.clone(), works.clone(), buyer, ours.clone()));
	let (traded, bare_, ranked, stepped, made, looked, watched) = (
		(pool.clone(), works.clone()),
		(pool.clone(), works.clone()),
		(pool.clone(), ours.clone()),
		(pool.clone(), ours.clone()),
		(pool.clone(), ours),
		works.clone(),
		pool,
	);
	let pages = open.then(Pages::default);
	let mut api = Router::new()
		.route("/studies.json", get(move || std::future::ready(axes())))
		.route(
			"/payload/{category}/{location}",
			get(move |UrlPath((c, l)): UrlPath<(String, String)>| payload(traded.0.clone(), traded.1.clone(), (Some(c), l))),
		)
		.route(
			"/quote/{category}/{location}",
			post(move |UrlPath((c, l)): UrlPath<(String, String)>, headers: HeaderMap| {
				let (pool, buyer, ours) = quoted.clone();
				async move {
					ours_only(&ours, &headers)?;
					let (def, ..) = served(&pool, &(Some(c), l))?;
					let quote = blocking(format!("pricing {}", def.name()), move || Ok(serde_json::to_vec(&buyer.quote(&def)?)?)).await?;
					Ok::<_, (StatusCode, String)>(json(quote))
				}
			}),
		)
		.route(
			"/run/{category}/{location}",
			post(move |UrlPath((c, l)): UrlPath<(String, String)>, headers: HeaderMap, Json(again): Json<Again>| {
				let (pool, works, buyer, ours) = ran.clone();
				async move {
					ours_only(&ours, &headers)?;
					let (def, slot, pulling) = served(&pool, &(Some(c), l))?;
					let mut slot = slot.lock_owned().await;
					// the slot goes with it: a page that left does not stop a run
					let payload = blocking(format!("running {}", def.name()), move || {
						pulling.send_replace(Some(Progress::default()));
						let ran = buyer.run(&def, again, &mut |t| pulling.send_modify(|p| p.as_mut().expect("set before the run").hear(t)));
						pulling.send_replace(None);
						ran?;
						let payload = build(&def, &works)?;
						// any other may share a tile with it; one locked is being built or run
						for (_, other, _) in pool.read().expect("no writer panics").studies.values() {
							if let Ok(mut other) = other.try_lock() {
								*other = None;
							}
						}
						*slot = Some(payload.clone());
						Ok(payload)
					})
					.await?;
					Ok::<_, (StatusCode, String)>(json(payload))
				}
			}),
		)
		.route(
			"/rank/{category}/{location}",
			post(move |UrlPath((c, l)): UrlPath<(String, String)>, headers: HeaderMap, Json(t): Json<Target>| {
				let (pool, ours) = ranked.clone();
				async move {
					ours_only(&ours, &headers)?;
					let (def, ..) = served(&pool, &(Some(c.clone()), l))?;
					let def = Definition { target: Some(t), ..def };
					def.check().map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
					let label = pool.write().expect("no writer panics").ranking(c, def);
					Ok::<_, (StatusCode, String)>(Json(label))
				}
			}),
		)
		.route(
			"/area",
			post(move |headers: HeaderMap, Json(area): Json<Area>| {
				let (pool, ours) = made.clone();
				async move {
					ours_only(&ours, &headers)?;
					bare(&area).check().map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
					Ok::<_, (StatusCode, String)>(Json(pool.write().expect("no writer panics").area(area)))
				}
			}),
		)
		.route(
			"/step/{location}",
			post(move |UrlPath(l): UrlPath<String>, headers: HeaderMap, Json(step): Json<Option<u32>>| {
				let (pool, ours) = stepped.clone();
				async move {
					ours_only(&ours, &headers)?;
					let mut pool = pool.write().expect("no writer panics");
					let mut area = pool
						.locations
						.iter()
						.find(|(at, _)| *at == l)
						.ok_or((StatusCode::NOT_FOUND, format!("no location {l:?}")))?
						.1
						.clone();
					match &mut area {
						Area::City { step_m, .. } | Area::Point { step_m, .. } => *step_m = step,
					}
					bare(&area).check().map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
					Ok::<_, (StatusCode, String)>(Json(pool.area(area)))
				}
			}),
		)
		.route(
			"/communes/{country}",
			get(move |UrlPath(country): UrlPath<Country>| {
				let works = looked.clone();
				async move {
					let found = blocking(format!("listing the places of {country}"), move || {
						Ok(serde_json::to_vec(&gmaps_optimal_placement::communes(country, &works()?)?)?)
					})
					.await?;
					Ok::<_, (StatusCode, String)>(json(found))
				}
			}),
		)
		.route(
			"/pulling/{category}/{location}",
			get(move |UrlPath((c, l)): UrlPath<(String, String)>| {
				let pool = watched.clone();
				async move {
					let (.., pulling) = served(&pool, &(Some(c), l))?;
					let told = stream::unfold((pulling.subscribe(), true), |(mut rx, first)| async move {
						if !first {
							rx.changed().await.expect("the pool keeps every study's sender");
						}
						let said = serde_json::to_string(&*rx.borrow_and_update()).expect("a Progress serialises");
						Some((Ok::<_, Infallible>(Event::default().data(said)), (rx, false)))
					});
					Ok::<_, (StatusCode, String)>(Sse::new(told))
				}
			}),
		)
		.route("/place/{location}", get(move |UrlPath(l): UrlPath<String>| payload(bare_.0.clone(), bare_.1.clone(), (None, l))));
	if let Some(pages) = pages.clone() {
		api = api.route("/page", get(move || std::future::ready(pages.held())));
	}

	// leptos spawns the SSR stream through `any_spawner`, which has no executor until it is told
	any_spawner::Executor::init_tokio().map_err(|e| eyre::eyre!("{e}"))?;
	let options = LeptosOptions::builder()
		.output_name("gmaps_optimal_placement_web")
		.site_root(site.to_string_lossy().into_owned())
		.site_addr(addr)
		.build();
	let shell = {
		let options = options.clone();
		move || shell(options.clone(), maps_key.clone(), open)
	};
	let mut page = Router::new().nest_service("/pkg", tower_http::services::ServeDir::new(pkg));
	for (path, method) in leptos::server_fn::axum::server_fn_paths() {
		page = page.route(
			path,
			axum::routing::MethodRouter::new().on(
				axum::routing::MethodFilter::try_from(method).expect("leptos only registers routable methods"),
				leptos_axum::handle_server_fns,
			),
		);
	}
	let page = page.fallback(get(leptos_axum::render_app_to_stream(shell))).with_state(options);
	let app = api.merge(page).layer(tower_http::compression::CompressionLayer::new());

	let rt = tokio::runtime::Runtime::new().wrap_err("starting the server runtime")?;
	let ended = rt.block_on(async move {
		let listener = tokio::net::TcpListener::bind(&addr).await.wrap_err_with(|| format!("binding {addr}"))?;
		let url = format!("http://{}", listener.local_addr()?);
		eprintln!("{n_categories} categories over {n_locations} locations are at {url}");
		let served = async { axum::serve(listener, app.into_make_service()).await.wrap_err("serving") };
		match pages {
			None => served.await,
			Some(pages) => tokio::select! {
				r = served => r,
				r = pages.ended(&url) => r,
			},
		}
	});
	rt.shutdown_background(); // dropping it would wait for a build under way
	ended
}

/// Every study served, by the labels the picker shows, one slot each, so two tabs asking at once
/// read the 87 MB archive once between them. Locations and rankings are added as the page makes them.
#[derive(Default)]
struct Pool {
	studies: HashMap<At, (Definition, Slot, Pulling)>,
	categories: Vec<(String, Category)>,
	locations: Vec<(String, Area)>,
	/// Each by its category's label and its own.
	rankings: Vec<At>,
}
impl Pool {
	/// `area` under every category of its country and on its own, by its label; the one it has if it
	/// is served already. A label another area already reads as is told apart by `@<id8>`.
	fn area(&mut self, area: Area) -> String {
		if let Some((l, _)) = self.locations.iter().find(|(_, a)| *a == area) {
			return l.clone();
		}
		let mut label = extent(&area);
		if self.locations.iter().any(|(l, _)| *l == label) {
			label = format!("{label} @{}", &bare(&area).id()[..8]);
		}
		let traded: Vec<(Option<String>, Option<Category>)> = self
			.categories
			.iter()
			.filter(|(_, c)| c.country == area.country())
			.map(|(k, c)| (Some(k.clone()), Some(c.clone())))
			.chain([(None, None)])
			.collect();
		for (c, category) in traded {
			let def = Definition {
				area: area.clone(),
				category,
				target: None,
			};
			assert!(
				self.studies.insert((c, label.clone()), (def, Slot::default(), Pulling::default())).is_none(),
				"{label:?} is told apart from every other"
			);
		}
		self.locations.push((label.clone(), area));
		label
	}

	/// A ranking study, under its category's label, by its own; the one it has if it is served already.
	fn ranking(&mut self, category: String, def: Definition) -> String {
		let t = def.target.as_ref().expect("a ranking has a target");
		let location = self
			.locations
			.iter()
			.find(|(_, a)| *a == def.area)
			.map(|(l, _)| l.clone())
			.expect("a ranking is over a location served");
		let mut label = format!("{} · {} km · {location}", t.name, t.radius_km);
		match self.studies.get(&(Some(category.clone()), label.clone())) {
			Some((d, ..)) if *d == def => return label,
			Some(_) => label = format!("{label} @{}", &def.id()[..8]),
			None => {}
		}
		self.studies.insert((Some(category.clone()), label.clone()), (def, Slot::default(), Pulling::default()));
		self.rankings.push((Some(category), label.clone()));
		label
	}
}

/// The pages open on a server that opened the first of them, each one a receiver.
#[derive(Clone, Default)]
struct Pages {
	close: watch::Sender<()>,
	opened: Arc<Notify>,
}

impl Pages {
	/// How long a reload may leave the server with no page.
	const RELOAD: Duration = Duration::from_secs(3);

	/// Held by a page for as long as it is open; an event on it is the word to close.
	fn held(&self) -> Sse<impl Stream<Item = Result<Event, Infallible>> + use<>> {
		let page = self.close.subscribe();
		self.opened.notify_one();
		Sse::new(stream::unfold(page, |mut page| async {
			page.changed().await.expect("the route holds a sender");
			Some((Ok(Event::default().data("close")), page))
		}))
	}

	/// Opens `url`, and returns once every page is closed, by the user or on SIGINT.
	async fn ended(&self, url: &str) -> Result<()> {
		let mut opener = tokio::process::Command::new("xdg-open")
			.arg(url)
			.stdin(Stdio::null())
			.process_group(0) // it may become the browser itself, which the terminal's SIGINT would end whole
			.spawn()
			.wrap_err("running xdg-open")?;
		let unopened = async {
			let status = opener.wait().await.wrap_err("waiting for xdg-open")?;
			eyre::ensure!(status.success(), "xdg-open {url}: {status}");
			std::future::pending().await
		};
		let left = async {
			self.opened.notified().await;
			loop {
				self.close.closed().await;
				sleep(Self::RELOAD).await;
				if self.close.receiver_count() == 0 {
					break;
				}
			}
		};
		tokio::select! {
			r = unopened => r,
			() = left => {
				eprintln!("closed in the browser");
				Ok(())
			}
			r = tokio::signal::ctrl_c() => {
				r.wrap_err("listening for SIGINT")?;
				self.close.send_replace(());
				// a browser lets a script close only a page with nothing behind it in its history
				if timeout(Duration::from_secs(2), self.close.closed()).await.is_err() {
					eprintln!("the browser keeps a page open");
				}
				Ok(())
			}
		}
	}
}

/// Built on the first tab that asks for it, and kept. A failure is the eyre chain, which the page
/// banners.
async fn payload(pool: Shared, works: Works, at: At) -> Result<([(axum::http::HeaderName, &'static str); 1], axum::body::Bytes), (StatusCode, String)> {
	let (def, slot, _) = served(&pool, &at)?;
	let mut slot = slot.lock().await;
	if let Some(built) = &*slot {
		return Ok(json(built.clone()));
	}
	let built = blocking(format!("building {}", def.name()), move || build(&def, &works)).await?;
	*slot = Some(built.clone());
	Ok(json(built))
}

fn served(pool: &Shared, at: &At) -> Result<(Definition, Slot, Pulling), (StatusCode, String)> {
	pool.read()
		.expect("no writer panics")
		.studies
		.get(at)
		.cloned()
		.ok_or_else(|| (StatusCode::NOT_FOUND, format!("{:?} is not a category over {:?}", at.0, at.1)))
}

/// A request that spends or adds a study: any page the browser holds can send one here, under any
/// name that resolves to this machine, so it is taken from this page alone, by its address or as
/// `localhost`, which a browser resolves nowhere else.
fn ours_only(ours: &[String; 2], headers: &HeaderMap) -> Result<(), (StatusCode, String)> {
	match headers.get(header::ORIGIN).is_some_and(|o| ours.iter().any(|ours| o == ours)) {
		true => Ok(()),
		false => Err((StatusCode::FORBIDDEN, format!("a study is run and made from {} or {}", ours[0], ours[1]))),
	}
}

/// An area on its own: what it is addressed and checked by.
fn bare(area: &Area) -> Definition {
	Definition {
		area: area.clone(),
		category: None,
		target: None,
	}
}

/// What the picker calls an area: its slug, its cover or its radius, and a step of its own.
fn extent(a: &Area) -> String {
	let len = |m: f64| if m < 1000. { format!("{m:.0} m") } else { format!("{} km", (m / 100.).round() / 10.) };
	let named = match a {
		Area::City { slug, cover, .. } => format!("{slug} · {cover}"),
		Area::Point { slug, radius_m, .. } => format!("{slug} · {} radius", len(*radius_m)),
	};
	match a.step_m() {
		Some(s) => format!("{named} · {} step", len(f64::from(s))),
		None => named,
	}
}

fn build(def: &Definition, works: &Works) -> Result<axum::body::Bytes> {
	let payload = gmaps_optimal_placement::load(def)?.build(&works()?)?;
	Ok(serde_json::to_vec(&payload)?.into())
}

/// `f` on a blocking thread; a failure is the eyre chain.
async fn blocking<T: Send + 'static>(what: String, f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T, (StatusCode, String)> {
	tokio::task::spawn_blocking(f)
		.await
		.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("{what}: {e}")))?
		// the chain and not `{e:?}`: the backtrace belongs in this terminal, not on the map
		.map_err(|e| {
			eprintln!("{what}: {e:?}");
			(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))
		})
}

fn json<T>(body: T) -> ([(axum::http::HeaderName, &'static str); 1], T) {
	([(axum::http::header::CONTENT_TYPE, "application/json")], body)
}

/// `map_core.js` awaits `__mapsReady` before it touches `google.maps`, so the callback the Maps
/// bootstrap fires is a promise resolver rather than an entry point — nothing races the wasm.
fn shell(options: LeptosOptions, key: String, open: bool) -> impl IntoView {
	let maps = format!("https://maps.googleapis.com/maps/api/js?key={key}&callback=__gmapsCb&loading=async");
	view! {
		<!DOCTYPE html>
		<html lang="en">
			<head>
				<meta charset="utf-8" />
				<meta name="viewport" content="width=device-width, initial-scale=1" />
				<title>"studies"</title>
				{leptos::html::style().inner_html(include_str!(concat!(env!("OUT_DIR"), "/style.css")))}
				{leptos::html::script()
					.inner_html("window.__mapsReady = new Promise(r => { window.__gmapsCb = r; });")}
				{open
					.then(|| {
						leptos::html::script()
							.inner_html("new EventSource('/page').onmessage = () => window.close();")
					})}
				{leptos::html::script().attr("async", "").attr("src", maps)}
				<HydrationScripts options islands=true />
			</head>
			<body>
				<crate::map::MapView />
			</body>
		</html>
	}
}

#[cfg(test)]
mod tests {
	use gmaps_optimal_placement_core::{LatLng, Sampling};

	use super::*;

	fn point(radius_m: f64) -> Area {
		Area::Point {
			slug: "clermont".into(),
			country: Country::FR,
			center: LatLng { lat: 45.78, lng: 3.08 },
			radius_m,
			sampling: Sampling::Lattice,
			step_m: None,
		}
	}

	/// The conductor redefines an area under its own slug.
	#[test]
	fn a_redefined_area_is_two_locations_told_apart() {
		let mut p = Pool::default();
		let (a, again, b) = (p.area(point(1000.)), p.area(point(1000.)), p.area(point(2000.)));
		assert_eq!(
			[a.as_str(), again.as_str(), b.as_str()],
			["clermont · 1 km radius", "clermont · 1 km radius", "clermont · 2 km radius"]
		);
		let c = p.area(point(1000.04));
		assert!(c.starts_with("clermont · 1 km radius @"), "{c}");
	}
}
