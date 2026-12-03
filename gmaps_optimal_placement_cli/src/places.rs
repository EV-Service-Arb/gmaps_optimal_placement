//! Google Places, which buys what a study run in the GUI lacks, at settings' `places_key`, into the
//! queries cache.
//!
//! ```text
//! run ─┬─ asks ─ the first unanswered page of each search ─▶ POST places:searchText ─▶ the cache
//!      └─ again, until none is lacking: whether another page is behind one is known once it is answered
//! ```
use std::{
	path::PathBuf,
	sync::Mutex,
	time::{Duration, SystemTime},
};

use eyre::{Result, WrapErr, bail, ensure, eyre};
use gmaps_optimal_placement_core::{Ask, Definition, SEARCH_TEXT};
use gmaps_optimal_placement_sources::work::Kind;
use gmaps_optimal_placement_web::{Again, Buyer, Quote, Told, Works};

use crate::cache::Cache;

/// Of the probe's pages and the sweep's: no search is paged further.
const ROUNDS: usize = 4;

pub struct Places {
	/// `None`: the settings name none.
	pub key: Option<String>,
	/// The queries cache.
	pub cache: PathBuf,
	/// Where a pull that asks everything again notes when it began, until one ends whole.
	pub resume: PathBuf,
	pub works: Works,
	/// One at a time: two would each buy what the other is buying.
	pub turn: Mutex<()>,
}

impl Places {
	/// An answer that is a refusal is an error, and never kept: it would answer for its request.
	fn search(&self, ask: &Ask) -> Result<String> {
		let key = self
			.key
			.as_deref()
			.ok_or_else(|| eyre!("a study is bought of Google Places, and settings carry no `places_key`"))?;
		#[cfg(debug_assertions)]
		let url = match std::env::var("GOP_PLACES_STUB") {
			Ok(origin) => SEARCH_TEXT.replace("https://places.googleapis.com", &origin),
			Err(_) => SEARCH_TEXT.to_owned(), // unset: Google itself
		};
		#[cfg(not(debug_assertions))]
		let url = SEARCH_TEXT.to_owned();
		let agent: ureq::Agent = ureq::Agent::config_builder()
			.http_status_as_error(false)
			.timeout_global(Some(Duration::from_secs(30)))
			.build()
			.into();
		let mut res = agent
			.post(&url)
			.header("content-type", "application/json")
			.header("x-goog-api-key", key)
			.header("x-goog-fieldmask", &ask.mask)
			.send(&ask.body)
			.wrap_err_with(|| format!("POST {url} {}", ask.body))?;
		let text = res.body_mut().read_to_string().wrap_err_with(|| format!("reading Places' answer to {}", ask.body))?;
		ensure!(res.status().is_success(), "Places refused {}: {} {text}", ask.body, res.status());
		let json: serde_json::Value = serde_json::from_str(&text).wrap_err_with(|| format!("Places answered {} with non-JSON: {text}", ask.body))?;
		if let Some(e) = json.get("error") {
			bail!("Places refused {}: {e}", ask.body);
		}
		Ok(text)
	}

	/// When the pull that asks everything again began: this one, or the last that did not end whole.
	fn began(&self, def: &Definition) -> Result<SystemTime> {
		let at = self.resume.join(def.id());
		match std::fs::read_to_string(&at) {
			Ok(s) => Ok(SystemTime::UNIX_EPOCH + Duration::from_secs(s.trim().parse().wrap_err_with(|| format!("{} is not seconds: {s:?}", at.display()))?)),
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
				let now = SystemTime::now();
				std::fs::create_dir_all(&self.resume).wrap_err_with(|| format!("creating {}", self.resume.display()))?;
				std::fs::write(&at, now.duration_since(SystemTime::UNIX_EPOCH)?.as_secs().to_string()).wrap_err_with(|| format!("writing {}", at.display()))?;
				Ok(now)
			}
			Err(e) => Err(e).wrap_err_with(|| format!("reading {}", at.display())),
		}
	}
}

impl Buyer for Places {
	fn quote(&self, def: &Definition) -> Result<Quote> {
		let study = gmaps_optimal_placement::load(def)?;
		let held = (self.works)()?;
		study.asks(&held)?;
		let searches = study.asks(&(self.works)()?.since(Some(SystemTime::now())))?.len();
		Ok(Quote {
			searches,
			oldest_days: held.age(Kind::Inventory).map(|a| a.oldest.as_secs_f64() / 86_400.),
		})
	}

	fn run(&self, def: &Definition, again: Again, told: &mut dyn FnMut(Told)) -> Result<()> {
		let _turn = self.turn.lock().map_err(|_| eyre!("an earlier run panicked: what it left half-bought is not known"))?;
		let since = match again {
			Again::Every => Some(self.began(def)?),
			Again::Older(d) => Some(SystemTime::now().checked_sub(d).ok_or_else(|| eyre!("{d:?} is before 1970"))?),
			Again::Nothing => None,
		};
		let study = gmaps_optimal_placement::load(def)?;
		let cache = Cache::open(&self.cache)?;
		for _ in 0..ROUNDS {
			let asks = study.asks(&(self.works)()?.since(since))?;
			if asks.is_empty() {
				if again == Again::Every {
					let at = self.resume.join(def.id());
					std::fs::remove_file(&at).wrap_err_with(|| format!("removing {}", at.display()))?;
				}
				return Ok(());
			}
			told(Told::Round {
				nodes: asks.iter().map(|a| a.node.at).collect(),
			});
			for ask in &asks {
				let answer = self
					.search(ask)
					.wrap_err_with(|| format!("buying {}: what it bought is kept, and a run again buys the rest", def.name()))?;
				cache.keep(ask, &answer, SystemTime::now())?;
				told(Told::Answered { node: ask.node.at });
			}
		}
		bail!("{} still lacks searches after {ROUNDS} rounds, and no search is paged further", def.name())
	}
}
