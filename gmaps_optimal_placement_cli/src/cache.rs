//! The billed answers, each kept beside the node and the field mask it was asked with: placement's
//! own queries cache, one sqlite file (settings' `queries_cache`), keyed by the search's body.
use std::{
	path::Path,
	time::{Duration, SystemTime},
};

use eyre::{Result, WrapErr};
use gmaps_optimal_placement::Held;
use gmaps_optimal_placement_core::{Ask, Node, grid::Bbox};
use rusqlite::{Connection, OptionalExtension};

pub struct Cache(Connection);
impl Cache {
	pub fn open(path: &Path) -> Result<Self> {
		if let Some(dir) = path.parent() {
			std::fs::create_dir_all(dir).wrap_err_with(|| format!("creating {}", dir.display()))?;
		}
		let db = Connection::open(path).wrap_err_with(|| format!("opening {}", path.display()))?;
		db.execute_batch(
			"PRAGMA journal_mode = WAL;
			 PRAGMA busy_timeout = 10000;
			 CREATE TABLE IF NOT EXISTS answers (
				body TEXT PRIMARY KEY,
				mask TEXT NOT NULL,
				answer TEXT NOT NULL CHECK (json_valid(answer)),
				fetched_us INTEGER NOT NULL,
				lat REAL NOT NULL,
				lng REAL NOT NULL,
				node TEXT NOT NULL CHECK (json_valid(node))
			 ) STRICT;
			 CREATE INDEX IF NOT EXISTS answers_at ON answers (lat, lng);",
		)
		.wrap_err_with(|| format!("opening the queries cache at {}", path.display()))?;
		Ok(Self(db))
	}

	/// `answer` to `ask`, fetched at `at`. One asked again keeps the node it was first asked from.
	pub fn keep(&self, ask: &Ask, answer: &str, at: SystemTime) -> Result<()> {
		let us = i64::try_from(at.duration_since(SystemTime::UNIX_EPOCH).wrap_err("fetched before 1970")?.as_micros())?;
		self.0
			.execute(
				"INSERT INTO answers (body, mask, answer, fetched_us, lat, lng, node) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
				 ON CONFLICT (body) DO UPDATE SET answer = excluded.answer, fetched_us = excluded.fetched_us",
				(&ask.body, &ask.mask, answer, us, ask.node.at[0], ask.node.at[1], serde_json::to_string(&ask.node)?),
			)
			.wrap_err_with(|| format!("keeping the answer to {}", ask.body))?;
		Ok(())
	}
}

impl Held for Cache {
	fn held(&self, ask: &Ask) -> Result<Option<(serde_json::Value, SystemTime)>> {
		let row: Option<(String, i64, String)> = self
			.0
			.query_row("SELECT answer, fetched_us, mask FROM answers WHERE body = ?1", [&ask.body], |r| {
				Ok((r.get(0)?, r.get(1)?, r.get(2)?))
			})
			.optional()
			.wrap_err_with(|| format!("reading the answer to {}", ask.body))?;
		row.map(|(answer, us, mask)| {
			eyre::ensure!(mask == ask.mask, "{} was answered for the mask {mask:?}, and is asked with {:?}", ask.body, ask.mask);
			let us = u64::try_from(us).wrap_err_with(|| format!("{} was fetched before 1970: {us} µs", ask.body))?;
			Ok((
				serde_json::from_str(&answer).wrap_err_with(|| format!("the answer kept for {} is not JSON", ask.body))?,
				SystemTime::UNIX_EPOCH + Duration::from_micros(us),
			))
		})
		.transpose()
	}

	fn nodes(&self, within: Bbox) -> Result<Vec<Node>> {
		let mut q = self.0.prepare_cached("SELECT DISTINCT node FROM answers WHERE lat BETWEEN ?1 AND ?2 AND lng BETWEEN ?3 AND ?4")?;
		let rows = q.query_map((within.lat[0], within.lat[1], within.lon[0], within.lon[1]), |r| r.get::<_, String>(0))?;
		rows.map(|n| {
			let n = n.wrap_err("reading the nodes of the queries cache")?;
			serde_json::from_str(&n).wrap_err_with(|| format!("a node kept is not one: {n}"))
		})
		.collect()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A search is read off the body it was asked with, as of its fetch; one never bought is none.
	#[test]
	fn the_cache_serves_what_it_holds_as_of_its_fetch() {
		let path = std::env::temp_dir().join(format!("gmaps_queries_cache_{}.db", std::process::id()));
		let node = Node {
			at: [45.78, 3.07],
			tile: Bbox {
				lat: [45.777, 45.783],
				lon: [3.066, 3.074],
			},
			step_m: 600.,
			raw_m: 612.5,
		};
		let ask = |q: &str| Ask {
			mask: String::new(),
			body: serde_json::json!({"textQuery": q}).to_string(),
			node,
		};
		let fetched = SystemTime::UNIX_EPOCH + Duration::from_micros(1_790_000_000_123_456);
		let cache = Cache::open(&path).unwrap();
		cache.keep(&ask("kept"), r#"{"places":[]}"#, fetched).unwrap();
		assert_eq!(cache.held(&ask("kept")).unwrap(), Some((serde_json::json!({"places": []}), fetched)));
		assert_eq!(cache.held(&ask("missing")).unwrap(), None);
		assert_eq!(cache.nodes(node.tile).unwrap(), vec![node]);
		let narrower = Ask {
			mask: "places.id".into(),
			..ask("kept")
		};
		assert!(cache.held(&narrower).is_err(), "an answer for one mask is not one for another");
		drop(cache);
		for suffix in ["", "-wal", "-shm"] {
			match std::fs::remove_file(format!("{}{suffix}", path.display())) {
				Err(e) if e.kind() != std::io::ErrorKind::NotFound => panic!("removing the test's cache: {e}"),
				_ => {} // -wal and -shm go with the last writer
			}
		}
	}
}
