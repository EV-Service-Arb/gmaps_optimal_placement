//! Statistical grids published as one CSV of EPSG:3035 cells.
//!
//! Both catalogued sources encode the cell corner in its id, so the whole difference between them
//! is the `Archive` table below: where the file is, which columns are text, and which one carries
//! provenance.
use std::collections::{BTreeSet, HashMap};

use eyre::{Result, WrapErr, bail, ensure};
use gmaps_optimal_placement_core::{
	Reproject,
	grid::{Bbox, Cell, CellId, Grid},
};
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::work::{Kind, Work};

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum GridSource {
	/// INSEE Filosofi — France, 200 m, households / housing type / standard of living.
	#[serde(rename = "insee_filosofi_200m")]
	InseeFilosofi200m,
	/// Eurostat census grid — EU, 1 km, head counts by age, sex, employment and origin.
	#[serde(rename = "geostat_1km")]
	Geostat1km,
}
impl GridSource {
	/// The column that counts people.
	pub(crate) fn people(self, vintage: u16) -> Result<&'static str> {
		Ok(self.archive(vintage)?.people_col)
	}

	fn archive(self, vintage: u16) -> Result<Archive> {
		Ok(match (self, vintage) {
			(Self::InseeFilosofi200m, 2021) => Archive {
				url: "https://www.insee.fr/fr/statistiques/fichier/8735162/Filosofi2021_carreaux_200m_csv.zip",
				member: "carreaux_200m_met.csv",
				id_col: "idcar_200m",
				place_col: "lcog_geo",
				imputed_col: Some("i_est_200"),
				text_cols: &["idcar_200m", "idcar_1km", "idcar_nat", "lcog_geo"],
				res_m: 200,
				people_col: "ind",
				codes: true,
			},
			(Self::Geostat1km, 2021) => Archive {
				url: "https://gisco-services.ec.europa.eu/census/2021/Eurostat_Census-GRID_2021_V3.zip",
				member: "Eurostat_Census-GRID_2021_V3/ESTAT_Census_2021_V3.csv",
				id_col: "GRD_ID",
				place_col: "CNTR_ID",
				imputed_col: None,
				text_cols: &["GRD_ID", "CNTR_ID"],
				res_m: 1000,
				people_col: "T",
				codes: false,
			},
			(s, v) => bail!("no {s:?} archive for vintage {v}"),
		})
	}
}

/// The cells of one frame, out of an archive that holds a country's worth.
pub fn load(source: GridSource, vintage: u16, bbox: Bbox, work: &Work) -> Result<Grid> {
	let a = source.archive(vintage)?;
	let proj = Reproject::try_new()?;
	let [x0, y0, x1, y1] = bbox.to_laea(&proj)?;
	let key = Work::digest(&[&format!("{source:?}"), &vintage.to_string(), &serde_json::to_string(&bbox)?]);
	let (header, rows) = extract(&a, &key, work, |cell, _| {
		let (e, n) = (cell.east as f64, cell.north as f64);
		e >= x0 && e <= x1 && n >= y0 && n <= y1
	})?;
	let mut grid = collect(&a, &proj, &header, &rows)?;
	ensure!(!grid.is_empty(), "no {source:?} cell falls inside {bbox:?}");

	if source == GridSource::InseeFilosofi200m {
		let labels = commune_names(&grid.cells.iter().map(|c| c.place.clone()).collect(), work)?;
		for cell in &mut grid.cells {
			cell.place = labels[&cell.place].clone();
		}
	}
	Ok(grid)
}

/// A city's inhabited cells, by the code the source's place column names it with: each one's centre,
/// [lat, lon], and its people. A cell that straddles places counts towards each by its share
/// of the code list.
pub fn city(source: GridSource, vintage: u16, place: &str, work: &Work) -> Result<Vec<([f64; 2], f64)>> {
	let a = source.archive(vintage)?;
	ensure!(a.codes, "the {source:?} grid's {:?} names no place a city can be", a.place_col);
	let key = Work::digest(&[&format!("{source:?}"), &vintage.to_string(), "place", place]);
	let (header, rows) = extract(&a, &key, work, |_, codes| codes.split(',').any(|c| c == place))?;
	let proj = Reproject::try_new()?;
	let (i_id, i_place, i_people) = (column(&a, &header, a.id_col)?, column(&a, &header, a.place_col)?, column(&a, &header, a.people_col)?);
	let half = f64::from(a.res_m) / 2.;
	let out = rows
		.iter()
		.map(|row| {
			let cell = CellId::parse(&row[i_id])?;
			let people: f64 = row[i_people]
				.parse()
				.wrap_err_with(|| format!("{:?} of cell {} is {:?}", a.people_col, &row[i_id], &row[i_people]))?;
			let (lon, lat) = proj.to_wgs84([cell.east as f64 + half, cell.north as f64 + half])?;
			Ok(([lat, lon], people / row[i_place].split(',').count() as f64))
		})
		.collect::<Result<Vec<_>>>()?;
	ensure!(!out.is_empty(), "no {source:?} cell is in place {place:?}");
	Ok(out)
}

/// One administrative unit of the source's own place column: every numeric column summed over its
/// cells, and where those cells are.
#[derive(Clone, Debug)]
pub struct Place {
	pub code: String,
	/// The source's label for the code, or the code itself where it publishes none.
	pub name: String,
	/// [lat, lon]. The mean of the unit's cell centres, and Filosofi publishes only inhabited cells,
	/// so this sits where the people are rather than in the middle of the commune's outline.
	pub at: [f64; 2],
	pub cells: usize,
	pub sum: IndexMap<String, f64>,
}

/// The whole country rolled up by place, without the bbox that [`load`] needs: summing is O(units)
/// where keeping the cells is O(cells), and for France that is 35 k against 2.3 M.
pub fn places(source: GridSource, vintage: u16, work: &Work) -> Result<IndexMap<String, Place>> {
	let a = source.archive(vintage)?;
	let proj = Reproject::try_new()?;

	let path = work.archive(a.url)?;
	let file = std::fs::File::open(&path).wrap_err_with(|| format!("opening {}", path.display()))?;
	let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).wrap_err_with(|| format!("{} is not a zip", path.display()))?;
	let member = zip.by_name(a.member).wrap_err_with(|| format!("{} has no member {:?}", path.display(), a.member))?;
	let mut rdr = csv::ReaderBuilder::new().from_reader(std::io::BufReader::with_capacity(1 << 20, member));

	let header: Vec<String> = rdr.headers()?.iter().map(str::to_owned).collect();
	let at = |name: &str| {
		header
			.iter()
			.position(|h| h == name)
			.ok_or_else(|| eyre::eyre!("{:?} has no column {name:?}; header is {}", a.member, header.join(", ")))
	};
	let (i_id, i_place) = (at(a.id_col)?, at(a.place_col)?);
	let numeric: Vec<usize> = (0..header.len()).filter(|i| !a.text_cols.contains(&header[*i].as_str())).collect();

	// Summed in projected metres and reprojected once per unit rather than once per cell: at commune
	// scale the two centres differ by centimetres, and this is 35 k reprojections instead of 2.3 M.
	let mut laea: IndexMap<String, (f64, f64, usize)> = IndexMap::new();
	let mut out: IndexMap<String, Place> = IndexMap::new();
	let (mut scanned, mut row) = (0usize, csv::StringRecord::new());
	while rdr.read_record(&mut row)? {
		scanned += 1;
		let id = &row[i_id];
		let cell = CellId::parse(id).wrap_err_with(|| format!("row {scanned} of {:?}", a.member))?;
		ensure!(cell.res_m == a.res_m, "{id} is a {} m cell, {:?} is meant to be {} m", cell.res_m, a.member, a.res_m);
		// A cell straddling a border lists every commune it touches; the first is the dominant one.
		let code = row[i_place].split(',').next().unwrap_or_default();
		let half = a.res_m as f64 / 2.;
		let e = laea.entry(code.to_owned()).or_insert((0., 0., 0));
		*e = (e.0 + cell.east as f64 + half, e.1 + cell.north as f64 + half, e.2 + 1);
		let place = out.entry(code.to_owned()).or_insert_with(|| Place {
			code: code.to_owned(),
			name: code.to_owned(),
			at: [0., 0.],
			cells: 0,
			sum: IndexMap::new(),
		});
		place.cells += 1;
		for &i in &numeric {
			let raw = &row[i];
			let v: f64 = raw.parse().wrap_err_with(|| format!("column {:?} of cell {id} is {raw:?}, not a number", header[i]))?;
			*place.sum.entry(header[i].clone()).or_insert(0.) += v;
		}
	}
	ensure!(!out.is_empty(), "{:?} published no cell at all", a.member);
	for (code, (x, y, n)) in &laea {
		let (lon, lat) = proj.to_wgs84([x / *n as f64, y / *n as f64])?;
		out[code].at = [lat, lon];
	}
	eprintln!("{:?}: scanned {scanned} cells, rolled up into {} places", a.member, out.len());

	if source == GridSource::InseeFilosofi200m {
		let labels = commune_names(&out.keys().cloned().collect(), work)?;
		for place in out.values_mut() {
			place.name = labels[&place.code].clone();
		}
	}
	Ok(out)
}

/// Every place a city can be — its code, its name and its head count to the person — off a kept list
/// of the archive's codes, so a search of them is no rescan. A cell that straddles places counts
/// towards each by its share of the code list.
pub fn communes(source: GridSource, vintage: u16, work: &Work) -> Result<Vec<(String, String, u64)>> {
	let a = source.archive(vintage)?;
	ensure!(a.codes, "the {source:?} grid's {:?} names no place a city can be", a.place_col);
	let kept = work.derived("data/extract", &format!("{}.csv", Work::digest(&[&format!("{source:?}"), &vintage.to_string(), "communes"])))?;
	let counts: Vec<(String, u64)> = match std::fs::File::open(&kept) {
		Ok(f) => csv::Reader::from_reader(std::io::BufReader::new(f))
			.records()
			.map(|r| {
				let r = r?;
				Ok((r[0].to_owned(), r[1].parse().wrap_err_with(|| format!("{} keeps {:?} as a head count", kept.display(), &r[1]))?))
			})
			.collect::<Result<_>>()?,
		Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
			let path = work.archive(a.url)?;
			let file = std::fs::File::open(&path).wrap_err_with(|| format!("opening {}", path.display()))?;
			let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).wrap_err_with(|| format!("{} is not a zip", path.display()))?;
			let member = zip.by_name(a.member).wrap_err_with(|| format!("{} has no member {:?}", path.display(), a.member))?;
			let mut rdr = csv::ReaderBuilder::new().from_reader(std::io::BufReader::with_capacity(1 << 20, member));
			let header: Vec<String> = rdr.headers()?.iter().map(str::to_owned).collect();
			let (i_place, i_people) = (column(&a, &header, a.place_col)?, column(&a, &header, a.people_col)?);
			let mut people: IndexMap<String, f64> = IndexMap::new();
			let mut row = csv::StringRecord::new();
			while rdr.read_record(&mut row)? {
				let p: f64 = row[i_people].parse().wrap_err_with(|| format!("{:?} is {:?}", a.people_col, &row[i_people]))?;
				let codes: Vec<&str> = row[i_place].split(',').collect();
				for c in &codes {
					*people.entry((*c).to_owned()).or_insert(0.) += p / codes.len() as f64;
				}
			}
			let part = kept.with_extension(format!("{}.{}.part", std::process::id(), PARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
			let mut out = csv::Writer::from_path(&part).wrap_err_with(|| format!("creating {}", part.display()))?;
			out.write_record(["code", "people"])?;
			let counts: Vec<(String, u64)> = people.into_iter().map(|(c, p)| (c, p.round() as u64)).collect();
			for (c, p) in &counts {
				out.write_record([c.as_str(), &p.to_string()])?;
			}
			out.flush()?;
			drop(out);
			std::fs::rename(&part, &kept)?;
			counts
		}
		Err(e) => return Err(e).wrap_err_with(|| format!("opening {}", kept.display())),
	};
	let names = match source {
		GridSource::InseeFilosofi200m => commune_names(&counts.iter().map(|(c, _)| c.clone()).collect(), work)?,
		GridSource::Geostat1km => unreachable!("checked above: GEOSTAT names no place a city can be"),
	};
	Ok(counts
		.into_iter()
		.map(|(c, p)| {
			let n = names[&c].clone();
			(c, n, p)
		})
		.collect())
}

/// The place a point is in, to the grid: the code of the inhabited cell nearest it, within a
/// kilometre, the first of a straddling cell's codes. The grid publishes inhabited cells only, and a
/// locality's point can stand on a square nobody lives on.
pub fn place_at(source: GridSource, vintage: u16, at: [f64; 2], work: &Work) -> Result<String> {
	const WITHIN: f64 = 1000.;
	let a = source.archive(vintage)?;
	ensure!(a.codes, "the {source:?} grid's {:?} names no place a point can be in", a.place_col);
	let proj = Reproject::try_new()?;
	let (x, y) = proj.to_laea([at[1], at[0]])?;
	let res = f64::from(a.res_m);
	let (cx, cy) = ((x / res).floor() * res, (y / res).floor() * res);
	let key = Work::digest(&[&format!("{source:?}"), &vintage.to_string(), "at", &format!("{cx},{cy}")]);
	let near = |cell: &CellId| (cell.east as f64 + res / 2. - x).hypot(cell.north as f64 + res / 2. - y);
	let (header, rows) = extract(&a, &key, work, |cell, _| {
		(cell.east as f64 - cx).abs() <= WITHIN + res && (cell.north as f64 - cy).abs() <= WITHIN + res
	})?;
	let (i_id, i_place) = (column(&a, &header, a.id_col)?, column(&a, &header, a.place_col)?);
	let mut best: Option<(f64, &str)> = None;
	for row in &rows {
		let d = near(&CellId::parse(&row[i_id])?);
		if d <= WITHIN && best.is_none_or(|(b, _)| d < b) {
			best = Some((d, row[i_place].split(',').next().expect("split yields at least once")));
		}
	}
	let (_, code) = best.ok_or_else(|| eyre::eyre!("no {source:?} cell anyone lives in is within {WITHIN} m of {at:?}"))?;
	Ok(code.to_owned())
}

/// The rows `keep` takes of an archive, by each one's cell and its place column.
///
/// A scan reads every row the archive has — 2.3 million for France — to keep the few thousand asked
/// for, and the answer never moves: the archive is a fixed vintage. So the rows it kept are written
/// out under `key`, verbatim, and a rerun reads those.
///
/// Rows and not cells: the numbers on a cell are parsed and reprojected from this text, and a cache
/// of the results would have to round-trip a float exactly to be the same grid. Keeping the input
/// and running the same code over it needs no such promise.
fn extract(a: &Archive, key: &str, work: &Work, keep: impl Fn(&CellId, &str) -> bool) -> Result<(Vec<String>, Vec<csv::StringRecord>)> {
	let kept = work.derived("data/extract", &format!("{key}.csv"))?;
	if let Ok(f) = std::fs::File::open(&kept) {
		let mut rdr = csv::ReaderBuilder::new().from_reader(std::io::BufReader::new(f));
		let out = scan(a, &mut rdr, &keep, None)?;
		eprintln!("{:?}: {} cells, off the rows an earlier scan kept", a.member, out.1.len());
		return Ok(out);
	}
	let path = work.archive(a.url)?;
	let file = std::fs::File::open(&path).wrap_err_with(|| format!("opening {}", path.display()))?;
	let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).wrap_err_with(|| format!("{} is not a zip", path.display()))?;
	let member = zip.by_name(a.member).wrap_err_with(|| format!("{} has no member {:?}", path.display(), a.member))?;
	let mut rdr = csv::ReaderBuilder::new().from_reader(std::io::BufReader::with_capacity(1 << 20, member));
	// written aside under a name no other scan can be using, and renamed into place: two runs
	// over one key are one file, and a scan that dies leaves no half an extract to be read as whole
	let part = kept.with_extension(format!("{}.{}.part", std::process::id(), PARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
	let mut out = csv::Writer::from_path(&part).wrap_err_with(|| format!("creating {}", part.display()))?;
	let rows = scan(a, &mut rdr, &keep, Some(&mut out))?;
	out.flush()?;
	drop(out);
	std::fs::rename(&part, &kept)?;
	Ok(rows)
}

/// Distinguishes one in-flight scan from another inside a process, as the pid does across them.
static PARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Every row `keep` takes, written to `out` when one is given.
fn scan<R: std::io::Read>(
	a: &Archive,
	rdr: &mut csv::Reader<R>,
	keep: impl Fn(&CellId, &str) -> bool,
	mut out: Option<&mut csv::Writer<std::fs::File>>,
) -> Result<(Vec<String>, Vec<csv::StringRecord>)> {
	let header: Vec<String> = rdr.headers()?.iter().map(str::to_owned).collect();
	let (i_id, i_place) = (column(a, &header, a.id_col)?, column(a, &header, a.place_col)?);
	for t in a.text_cols {
		column(a, &header, t)?;
	}
	if let Some(w) = out.as_deref_mut() {
		w.write_record(&header)?;
	}
	let (mut scanned, mut row, mut rows) = (0usize, csv::StringRecord::new(), Vec::new());
	while rdr.read_record(&mut row)? {
		scanned += 1;
		let id = &row[i_id];
		let cell = CellId::parse(id).wrap_err_with(|| format!("row {scanned} of {:?}", a.member))?;
		ensure!(cell.res_m == a.res_m, "{id} is a {} m cell, {:?} is meant to be {} m", cell.res_m, a.member, a.res_m);
		if !keep(&cell, &row[i_place]) {
			continue;
		}
		if let Some(w) = out.as_deref_mut() {
			w.write_record(row.iter())?;
		}
		rows.push(row.clone());
	}
	if out.is_some() {
		eprintln!("{:?}: scanned {scanned} cells, kept {}", a.member, rows.len());
	}
	Ok((header, rows))
}

/// The rows, as cells.
fn collect(a: &Archive, proj: &Reproject, header: &[String], rows: &[csv::StringRecord]) -> Result<Grid> {
	let (i_id, i_place) = (column(a, header, a.id_col)?, column(a, header, a.place_col)?);
	let i_imputed = a.imputed_col.map(|c| column(a, header, c)).transpose()?;
	let numeric: Vec<usize> = (0..header.len()).filter(|i| !a.text_cols.contains(&header[*i].as_str())).collect();
	let mut grid = Grid::default();
	let mut values: Vec<(&str, f64)> = Vec::with_capacity(numeric.len());
	for row in rows {
		let id = &row[i_id];
		values.clear();
		for &i in &numeric {
			let raw = &row[i];
			let v: f64 = raw.parse().wrap_err_with(|| format!("column {:?} of cell {id} is {raw:?}, not a number", header[i]))?;
			values.push((&header[i], v));
		}
		let imputed = match i_imputed {
			Some(i) => match &row[i] {
				"1" => true,
				"0" => false,
				other => bail!("provenance flag {:?} of cell {id} is {other:?}, expected 0 or 1", a.imputed_col),
			},
			None => false,
		};
		let cell = Cell {
			id: id.to_owned(),
			place: row[i_place].split(',').next().unwrap_or_default().to_owned(),
			ring: CellId::parse(id)?.ring(proj)?,
			imputed,
		};
		grid.push(cell, &values)?;
	}
	Ok(grid)
}

fn column(a: &Archive, header: &[String], name: &str) -> Result<usize> {
	header
		.iter()
		.position(|h| h == name)
		.ok_or_else(|| eyre::eyre!("{:?} has no column {name:?}; header is {}", a.member, header.join(", ")))
}

struct Archive {
	url: &'static str,
	member: &'static str,
	id_col: &'static str,
	place_col: &'static str,
	/// 1 where the row is modelled rather than observed.
	imputed_col: Option<&'static str>,
	/// Everything else in the header must parse as a number, for every cell.
	text_cols: &'static [&'static str],
	res_m: u32,
	/// Head count, what a lattice's step is read off.
	people_col: &'static str,
	/// `place_col` holds codes of the places a city can be.
	codes: bool,
}

/// INSEE's `lcog_geo` is a commune code. The map wants the name. Every code asked for comes back,
/// naming itself where the current commune list no longer has it.
fn commune_names(codes: &BTreeSet<String>, work: &Work) -> Result<HashMap<String, String>> {
	let mut names: HashMap<String, String> = HashMap::new();
	let depts: BTreeSet<&str> = codes.iter().map(|c| &c[..2]).collect();
	let urls = depts
		.iter()
		.map(|d| (format!("https://geo.api.gouv.fr/departements/{d}/communes?fields=nom"), format!("communes_{d}.json")));
	// Paris, Lyon and Marseille are one commune each to the department list and a dozen to Filosofi,
	// which counts their arrondissements. Asked for only when something went unnamed without it, so a
	// study outside the three pays nothing.
	let arm = std::iter::once((
		"https://geo.api.gouv.fr/communes?type=arrondissement-municipal&fields=nom".to_owned(),
		"communes_arrondissements.json".to_owned(),
	));
	for (url, cache) in urls.chain(arm) {
		if codes.iter().all(|c| names.contains_key(c)) {
			break;
		}
		let (list, at) = work.cached_get(&url, &cache)?;
		work.record(Kind::Communes, at);
		for c in list.as_array().ok_or_else(|| eyre::eyre!("{url} did not return an array"))? {
			let (code, nom) = (c["code"].as_str(), c["nom"].as_str());
			let (Some(code), Some(nom)) = (code, nom) else {
				bail!("{url} returned a commune without code and nom: {c}")
			};
			names.insert(code.to_owned(), nom.to_owned());
		}
	}
	// A grid vintage is fixed; the commune list is current. Codes retired by a merger since keep
	// their code as the label — this names a cell, it does not feed the model.
	let mut retired = BTreeSet::new();
	let out = codes
		.iter()
		.map(|code| {
			let name = names.get(code).cloned().unwrap_or_else(|| {
				retired.insert(code.clone());
				code.clone()
			});
			(code.clone(), name)
		})
		.collect();
	if !retired.is_empty() {
		eprintln!("communes: {} code(s) no longer current, shown as codes: {retired:?}", retired.len());
	}
	if work.age(Kind::Communes).is_some_and(|a| a.stale) {
		eprintln!("communes: the cached list is past `age.communes`, so a merger since then shows as a code");
	}
	Ok(out)
}
