//! Statistical grids published as one CSV of EPSG:3035 cells.
//!
//! Both catalogued sources encode the cell corner in its id, so the whole difference between them
//! is the `Archive` table below: where the file is, which columns are text, and which one carries
//! provenance.
use std::{
	collections::{BTreeSet, HashMap},
	path::{Path, PathBuf},
};

use eyre::{Result, WrapErr, bail, ensure};
use gmaps_optimal_placement_core::{
	Crs, Reproject,
	grid::{Bbox, Cell, CellId, Grid},
};
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::work::{Kind, Work};

/// Cells of the archive's resolution on a side of a shard: any frame meets a few of them.
const SHARD: i64 = 50;

/// A shard, by steps of its source's own along two axes.
pub(crate) type Shard = (i64, i64);

type ShardReader = csv::Reader<std::io::BufReader<std::fs::File>>;

#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum GridSource {
	/// INSEE Filosofi — France, 200 m, households / housing type / standard of living.
	#[serde(rename = "insee_filosofi_200m")]
	InseeFilosofi200m,
	/// Eurostat census grid — EU, 1 km, head counts by age, sex, employment and origin.
	#[serde(rename = "geostat_1km")]
	Geostat1km,
	/// The Census Bureau's ACS 5-year estimates by block group, spread over 200 m cells ([`crate::acs`]).
	#[serde(rename = "acs_5y_block_group")]
	Acs5yBlockGroup,
}
impl GridSource {
	/// The column that counts people.
	pub(crate) fn people(self, vintage: u16) -> Result<&'static str> {
		match self {
			Self::Acs5yBlockGroup => Ok(crate::acs::PEOPLE),
			_ => Ok(self.archive(vintage)?.people_col),
		}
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
				crs: Crs::Laea3035,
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
				crs: Crs::Laea3035,
			},
			(Self::Acs5yBlockGroup, _) => bail!("{self:?} is block groups spread over cells, not an archive of cells: it names no place a city can be"),
			(s, v) => bail!("no {s:?} archive for vintage {v}"),
		})
	}
}

/// The cells of one frame, out of an archive that holds a country's worth.
pub fn load(source: GridSource, vintage: u16, bbox: Bbox, work: &Work) -> Result<Grid> {
	if source == GridSource::Acs5yBlockGroup {
		return crate::acs::load(vintage, bbox, work);
	}
	let a = source.archive(vintage)?;
	let proj = Reproject::try_new(a.crs)?;
	let [x0, y0, x1, y1] = bbox.to_plane(&proj)?;
	let (header, rows) = read(&a, work, span(&a, [x0, y0], [x1, y1]), |cell, _| {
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
	let index = places_of(&a, work)?;
	let (_, of) = index.get(place).ok_or_else(|| eyre::eyre!("no {source:?} cell is in place {place:?}"))?;
	let (header, rows) = read(&a, work, of.iter().copied(), |_, codes| codes.split(',').any(|c| c == place))?;
	let proj = Reproject::try_new(a.crs)?;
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
	let proj = Reproject::try_new(a.crs)?;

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
		ensure!(
			cell.res_m == a.res_m && cell.crs == a.crs,
			"{id} is not a {} m cell of EPSG:{}, which {:?} is meant to be",
			a.res_m,
			a.crs.epsg(),
			a.member
		);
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

/// Every place a city can be — its code, its name and its head count to the person.
pub fn communes(source: GridSource, vintage: u16, work: &Work) -> Result<Vec<(String, String, u64)>> {
	let a = source.archive(vintage)?;
	ensure!(a.codes, "the {source:?} grid's {:?} names no place a city can be", a.place_col);
	let counts: Vec<(String, u64)> = places_of(&a, work)?.into_iter().map(|(c, (p, _))| (c, p)).collect();
	let names = match source {
		GridSource::InseeFilosofi200m => commune_names(&counts.iter().map(|(c, _)| c.clone()).collect(), work)?,
		GridSource::Geostat1km | GridSource::Acs5yBlockGroup => unreachable!("checked above: neither names a place a city can be"),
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
	let proj = Reproject::try_new(a.crs)?;
	let (x, y) = proj.to_plane([at[1], at[0]])?;
	let res = f64::from(a.res_m);
	let (cx, cy) = ((x / res).floor() * res, (y / res).floor() * res);
	let near = |cell: &CellId| (cell.east as f64 + res / 2. - x).hypot(cell.north as f64 + res / 2. - y);
	let reach = WITHIN + res;
	let (header, rows) = read(&a, work, span(&a, [cx - reach, cy - reach], [cx + reach, cy + reach]), |cell, _| {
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

/// The shards meeting the LAEA square `lo`..`hi`, in metres.
fn span(a: &Archive, lo: [f64; 2], hi: [f64; 2]) -> impl Iterator<Item = Shard> + use<> {
	let side = (i64::from(a.res_m) * SHARD) as f64;
	let at = |v: f64| (v / side).floor() as i64;
	let (e, n) = (at(lo[0])..=at(hi[0]), at(lo[1])..=at(hi[1]));
	e.flat_map(move |e| n.clone().map(move |n| (e, n)))
}

/// The rows `keep` takes of `shards`, by each one's cell and its place column.
fn read(a: &Archive, work: &Work, shards: impl Iterator<Item = Shard>, keep: impl Fn(&CellId, &str) -> bool) -> Result<(Vec<String>, Vec<csv::StringRecord>)> {
	let (header, readers) = shards_in(&sharded(a, work)?, shards)?;
	let (i_id, i_place) = (column(a, &header, a.id_col)?, column(a, &header, a.place_col)?);
	for t in a.text_cols {
		column(a, &header, t)?;
	}
	let (mut row, mut rows) = (csv::StringRecord::new(), Vec::new());
	for rdr in readers {
		let mut rdr = rdr?;
		while rdr.read_record(&mut row)? {
			if keep(&CellId::parse(&row[i_id])?, &row[i_place]) {
				rows.push(row.clone());
			}
		}
	}
	Ok((header, rows))
}

/// Of an archive whose place column holds codes, each code's head count to the person, and the
/// shards it has cells in. A cell that straddles places counts towards each by its share of the code
/// list.
fn places_of(a: &Archive, work: &Work) -> Result<IndexMap<String, (u64, Vec<Shard>)>> {
	let path = sharded(a, work)?.join("places.csv");
	let mut rdr = csv::Reader::from_path(&path).wrap_err_with(|| format!("opening {}", path.display()))?;
	rdr.records()
		.map(|r| {
			let r = r?;
			let people = r[1].parse().wrap_err_with(|| format!("{} keeps {:?} as a head count", path.display(), &r[1]))?;
			let shards = r[2]
				.split(' ')
				.map(|s| {
					let (e, n) = s.split_once('_').ok_or_else(|| eyre::eyre!("{} keeps {s:?} as a shard", path.display()))?;
					Ok((e.parse()?, n.parse()?))
				})
				.collect::<Result<_>>()?;
			Ok((r[0].to_owned(), (people, shards)))
		})
		.collect()
}

/// The archive's rows, verbatim, a file per shard, beside its header and, where its place column holds
/// codes, `places.csv` ([`places_of`]). Written by the one scan of the archive any frame needs.
///
/// Rows and not cells: the numbers on a cell are parsed and reprojected from this text, and a cache
/// of the results would have to round-trip a float exactly to be the same grid. Keeping the input
/// and running the same code over it needs no such promise.
fn sharded(a: &Archive, work: &Work) -> Result<PathBuf> {
	let dir = work.derived("data/shards", &Work::digest(&[a.url, a.member, &SHARD.to_string()]))?;
	if dir.exists() {
		return Ok(dir);
	}
	let path = work.archive(a.url)?;
	let file = std::fs::File::open(&path).wrap_err_with(|| format!("opening {}", path.display()))?;
	let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).wrap_err_with(|| format!("{} is not a zip", path.display()))?;
	let member = zip.by_name(a.member).wrap_err_with(|| format!("{} has no member {:?}", path.display(), a.member))?;
	let mut rdr = csv::ReaderBuilder::new().from_reader(std::io::BufReader::with_capacity(1 << 20, member));
	let mut out = Sharding::try_new(&dir)?;
	let header: Vec<String> = rdr.headers()?.iter().map(str::to_owned).collect();
	let (i_id, i_place, i_people) = (column(a, &header, a.id_col)?, column(a, &header, a.place_col)?, column(a, &header, a.people_col)?);
	out.header(&header)?;
	let side = i64::from(a.res_m) * SHARD;
	let mut places: IndexMap<String, (f64, BTreeSet<Shard>)> = IndexMap::new();
	let (mut scanned, mut row) = (0usize, csv::StringRecord::new());
	while rdr.read_record(&mut row)? {
		scanned += 1;
		let id = &row[i_id];
		let cell = CellId::parse(id).wrap_err_with(|| format!("row {scanned} of {:?}", a.member))?;
		ensure!(
			cell.res_m == a.res_m && cell.crs == a.crs,
			"{id} is not a {} m cell of EPSG:{}, which {:?} is meant to be",
			a.res_m,
			a.crs.epsg(),
			a.member
		);
		let shard = (cell.east.div_euclid(side), cell.north.div_euclid(side));
		if a.codes {
			let p: f64 = row[i_people].parse().wrap_err_with(|| format!("{:?} of cell {id} is {:?}", a.people_col, &row[i_people]))?;
			let codes: Vec<&str> = row[i_place].split(',').collect();
			for c in &codes {
				let e = places.entry((*c).to_owned()).or_default();
				e.0 += p / codes.len() as f64;
				e.1.insert(shard);
			}
		}
		out.row(shard, &row)?;
	}
	if a.codes {
		let mut w = csv::Writer::from_path(out.part.join("places.csv"))?;
		w.write_record(["code", "people", "shards"])?;
		for (code, (p, shards)) in &places {
			let shards = shards.iter().map(|(e, n)| format!("{e}_{n}")).collect::<Vec<_>>().join(" ");
			w.write_record([code.as_str(), &(p.round() as u64).to_string(), &shards])?;
		}
		w.flush()?;
	}
	eprintln!("{:?}: scanned {scanned} cells into {} shards", a.member, out.finish()?);
	Ok(dir)
}

/// A shard directory being written: rows into a file per shard, renamed into place whole.
pub(crate) struct Sharding {
	dir: PathBuf,
	/// Written aside under a name no other scan can be using: a scan that dies leaves no half a shard
	/// to be read as whole.
	pub part: PathBuf,
	/// Each shard's rows, held to [`Self::FLUSH`] before they are appended to its file.
	held: HashMap<Shard, csv::Writer<Vec<u8>>>,
}
impl Sharding {
	/// A country's shards at once in memory, and each file opened a few times.
	const FLUSH: usize = 8 << 10;

	pub(crate) fn try_new(dir: &Path) -> Result<Self> {
		let part = dir.with_extension(format!("{}.{}.part", std::process::id(), PARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
		std::fs::create_dir_all(&part).wrap_err_with(|| format!("creating {}", part.display()))?;
		Ok(Self {
			dir: dir.to_owned(),
			part,
			held: HashMap::new(),
		})
	}

	/// What every shard's rows are, in order.
	pub(crate) fn header(&self, header: &[String]) -> Result<()> {
		let mut w = csv::Writer::from_path(self.part.join("header.csv"))?;
		w.write_record(header)?;
		Ok(w.flush()?)
	}

	pub(crate) fn row<I: AsRef<[u8]>>(&mut self, shard: Shard, row: impl IntoIterator<Item = I>) -> Result<()> {
		let w = self.held.entry(shard).or_insert_with(|| csv::Writer::from_writer(Vec::new()));
		w.write_record(row)?;
		w.flush()?;
		if w.get_ref().len() >= Self::FLUSH {
			let bytes = std::mem::replace(w, csv::Writer::from_writer(Vec::new())).into_inner()?;
			append(&self.part, shard, &bytes)?;
		}
		Ok(())
	}

	/// Into place, and how many shards it wrote.
	pub(crate) fn finish(self) -> Result<usize> {
		for (shard, w) in &self.held {
			append(&self.part, *shard, w.get_ref())?;
		}
		if let Err(e) = std::fs::rename(&self.part, &self.dir) {
			// another scan of the same source got there first, and its shards are these
			ensure!(self.dir.exists(), "renaming {} into place: {e}", self.part.display());
			std::fs::remove_dir_all(&self.part).wrap_err_with(|| format!("removing {}", self.part.display()))?;
		}
		Ok(self.held.len())
	}
}

fn append(part: &Path, shard: Shard, bytes: &[u8]) -> Result<()> {
	let p = part.join(format!("{}_{}.csv", shard.0, shard.1));
	let mut f = std::fs::OpenOptions::new()
		.create(true)
		.append(true)
		.open(&p)
		.wrap_err_with(|| format!("opening {}", p.display()))?;
	std::io::Write::write_all(&mut f, bytes).wrap_err_with(|| format!("writing {}", p.display()))
}

/// The header of the shards under `dir`, and a reader of each of `shards` there is.
pub(crate) fn shards_in<I: Iterator<Item = Shard>>(dir: &Path, shards: I) -> Result<(Vec<String>, impl Iterator<Item = Result<ShardReader>> + use<I>)> {
	let header: Vec<String> = csv::Reader::from_path(dir.join("header.csv"))?.headers()?.iter().map(str::to_owned).collect();
	let dir = dir.to_owned();
	let readers = shards.filter_map(move |(a, b)| {
		let path = dir.join(format!("{a}_{b}.csv"));
		match std::fs::File::open(&path) {
			Ok(f) => Some(Ok(csv::ReaderBuilder::new().has_headers(false).from_reader(std::io::BufReader::new(f)))),
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => None, // the source has nothing there
			Err(e) => Some(Err(e).wrap_err_with(|| format!("opening {}", path.display()))),
		}
	});
	Ok((header, readers))
}

/// Distinguishes one in-flight scan from another inside a process, as the pid does across them.
static PARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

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
	crs: Crs,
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
