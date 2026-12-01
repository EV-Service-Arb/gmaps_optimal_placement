//! What the CLI holds of the billed answers: a copy of prod's `panel.db`, the conductor's queries
//! cache (`sa_core::queries_cache`), opened read-only. Taken by site_conductor's `prod-restore`, and
//! given, whole and at once, what a run had the conductor buy ([`keep`]).
use std::{
	path::Path,
	time::{Duration, SystemTime},
};

use eyre::{Result, WrapErr};
use gmaps_optimal_placement::Held;
use gmaps_optimal_placement_core::{Ask, Node, SEARCH_TEXT, grid::Bbox};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use sa_core::queries_cache::{Key, Scheme, gop};

pub struct Copy(Connection);
impl Copy {
	pub fn open(path: &Path) -> Result<Self> {
		eyre::ensure!(
			path.is_file(),
			"no copy of prod's panel.db at {} (site_conductor's `nix run .#prod-restore` takes one)",
			path.display()
		);
		// immutable: a file nobody writes, so no lock and no WAL index is asked of its directory
		let uri = format!(
			"file:{}?mode=ro&immutable=1",
			path.display().to_string().replace('%', "%25").replace('?', "%3f").replace('#', "%23")
		);
		let db = Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI).wrap_err_with(|| format!("opening {}", path.display()))?;
		for table in ["queries_cache", "queries_cache_nodes"] {
			db.prepare(&format!("SELECT 1 FROM {table}")).wrap_err_with(|| {
				format!(
					"the copy at {} has no {table}: it was taken before prod had it (site_conductor's `nix run .#prod-restore` takes a new one)",
					path.display()
				)
			})?;
		}
		Ok(Self(db))
	}
}

/// An answer of the conductor's.
pub struct Answer {
	pub request: String,
	pub answer: String,
	pub fetched_us: i64,
	pub mask: String,
	pub node: Node,
}

/// `answers` into the copy at `path`, by a new file in its place: one open on the old reads it whole.
pub fn keep(path: &Path, answers: &[Answer]) -> Result<()> {
	let part = path.with_extension("part");
	std::fs::copy(path, &part).wrap_err_with(|| format!("copying {}", path.display()))?;
	let mut db = Connection::open(&part).wrap_err_with(|| format!("opening {}", part.display()))?;
	let tx = db.transaction()?;
	for a in answers {
		tx.execute(
			"INSERT OR REPLACE INTO queries_cache (scheme, key, answer, request, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5)",
			(Scheme::Gop.as_str(), &Key::of(&a.request).0[..], &a.answer, &a.request, a.fetched_us),
		)
		.wrap_err_with(|| format!("keeping an answer in {}", part.display()))?;
		// a key keeps the node it was first asked from, as prod's does
		tx.execute(
			"INSERT OR IGNORE INTO queries_cache_nodes (key, mask, lat, lng, node) VALUES (?1, ?2, ?3, ?4, ?5)",
			(&Key::of(&a.request).0[..], &a.mask, a.node.at[0], a.node.at[1], serde_json::to_string(&a.node)?),
		)
		.wrap_err_with(|| format!("keeping a node in {}", part.display()))?;
	}
	tx.commit()?;
	db.close().map_err(|(_, e)| e).wrap_err_with(|| format!("closing {}", part.display()))?;
	std::fs::rename(&part, path).wrap_err_with(|| format!("renaming {} into place", part.display()))
}

impl Held for Copy {
	fn held(&self, ask: &Ask) -> Result<Option<(serde_json::Value, SystemTime)>> {
		let key = Key::of(&gop(SEARCH_TEXT, &ask.body));
		let row: Option<(String, i64, Option<String>)> = self
			.0
			.query_row(
				"SELECT q.answer, q.fetched_at, n.mask FROM queries_cache q LEFT JOIN queries_cache_nodes n ON n.key = q.key WHERE q.scheme = ?1 AND q.key = ?2",
				(Scheme::Gop.as_str(), &key.0[..]),
				|r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
			)
			.optional()
			.wrap_err_with(|| format!("reading {key} from the copy of prod's queries cache"))?;
		if let Some((_, _, Some(mask))) = &row {
			eyre::ensure!(*mask == ask.mask, "{key} was answered for the mask {mask:?}, and is asked with {:?}", ask.mask);
		}
		row.map(|(answer, us, _)| {
			let us = u64::try_from(us).wrap_err_with(|| format!("{key} was fetched before 1970: {us} µs"))?;
			Ok((
				serde_json::from_str(&answer).wrap_err_with(|| format!("the answer kept for {key} is not JSON"))?,
				SystemTime::UNIX_EPOCH + Duration::from_micros(us),
			))
		})
		.transpose()
	}

	fn nodes(&self, within: Bbox) -> Result<Vec<Node>> {
		let mut q = self
			.0
			.prepare_cached("SELECT DISTINCT node FROM queries_cache_nodes WHERE lat BETWEEN ?1 AND ?2 AND lng BETWEEN ?3 AND ?4")?;
		let rows = q.query_map((within.lat[0], within.lat[1], within.lon[0], within.lon[1]), |r| r.get::<_, String>(0))?;
		rows.map(|n| {
			let n = n.wrap_err("reading the nodes of prod's queries cache")?;
			serde_json::from_str(&n).wrap_err_with(|| format!("a node kept in the copy is not one: {n}"))
		})
		.collect()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A study's search is read off a file in the conductor's shape, with when it was fetched; one it
	/// never bought is none.
	#[test]
	fn a_copy_serves_what_it_holds_as_of_its_fetch() {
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
		let request = gop(SEARCH_TEXT, &ask("kept").body);
		let key = Key::of(&request);
		let fetched = SystemTime::UNIX_EPOCH + Duration::from_micros(1_790_000_000_123_456);
		{
			let db = Connection::open(&path).unwrap();
			db.execute_batch(
				"PRAGMA journal_mode = WAL;
				 CREATE TABLE queries_cache (scheme TEXT NOT NULL, key BLOB NOT NULL, answer TEXT NOT NULL, request TEXT, fetched_at INTEGER NOT NULL, PRIMARY KEY (scheme, key)) STRICT;
				 CREATE TABLE queries_cache_nodes (key BLOB PRIMARY KEY, mask TEXT NOT NULL, lat REAL NOT NULL, lng REAL NOT NULL, node TEXT NOT NULL) STRICT;",
			)
			.unwrap();
			db.execute("INSERT INTO queries_cache VALUES ('gop', ?1, '{\"places\":[]}', ?2, 1790000000123456)", (&key.0[..], &request))
				.unwrap();
		}
		let held = Copy::open(&path).unwrap();
		assert_eq!(held.held(&ask("kept")).unwrap(), Some((serde_json::json!({"places": []}), fetched)));
		assert_eq!(held.held(&ask("missing")).unwrap(), None);
		keep(
			&path,
			&[Answer {
				request: gop(SEARCH_TEXT, &ask("missing").body),
				answer: "{}".into(),
				fetched_us: 1,
				mask: String::new(),
				node,
			}],
		)
		.unwrap();
		let kept = Copy::open(&path).unwrap();
		assert_eq!(
			kept.held(&ask("missing")).unwrap(),
			Some((serde_json::json!({}), SystemTime::UNIX_EPOCH + Duration::from_micros(1)))
		);
		assert_eq!(kept.held(&ask("kept")).unwrap(), Some((serde_json::json!({"places": []}), fetched)));
		assert_eq!(held.held(&ask("missing")).unwrap(), None, "open on the file it was");
		assert_eq!(kept.nodes(node.tile).unwrap(), vec![node]);
		assert!(held.nodes(node.tile).unwrap().is_empty(), "the node came with the answer it was kept with");
		let narrower = Ask {
			mask: "places.id".into(),
			..ask("missing")
		};
		assert!(kept.held(&narrower).is_err(), "an answer for one mask is not one for another");
		drop((held, kept));
		for suffix in ["", "-wal", "-shm"] {
			match std::fs::remove_file(format!("{}{suffix}", path.display())) {
				Err(e) if e.kind() != std::io::ErrorKind::NotFound => panic!("removing the test's copy: {e}"),
				_ => {} // -wal and -shm go with the last writer
			}
		}
	}
}
