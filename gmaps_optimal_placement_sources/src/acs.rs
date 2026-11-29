//! The American Community Survey's 5-year estimates, published by block group, spread over 200 m
//! squares of EPSG:5070, so the rest reads a grid as it reads INSEE's.
//!
//! Every column kept is a count or an aggregate: a block group's goes to each cell in the share of
//! its outline the cell covers, which conserves it. A rate is the base's to derive after.
use std::{
	collections::{BTreeMap, BTreeSet, HashMap},
	io::{BufRead, BufReader},
	path::{Path, PathBuf},
};

use eyre::{Result, WrapErr, bail, ensure};
use gmaps_optimal_placement_core::{
	Crs, Reproject,
	grid::{Bbox, Cell, CellId, Grid},
};
use shapefile::{Polygon, ShapeReader, dbase};

use crate::{
	grid::{Shard, Sharding, shards_in},
	work::Work,
};

pub(crate) const PEOPLE: &str = "B01003_E001";
/// Aggregate household income: the one column the Bureau leaves unestimated where people live.
const INCOME: &str = "B19313_E001";
const TABLES: [&str; 5] = ["b01003", "b11001", "b19313", "b25044", "b25024"];
const RES_M: i64 = 200;
/// Degrees of latitude and of longitude on a side of a shard.
const DEG: f64 = 0.1;
/// Ahead of each block group's estimates in a shard's rows.
const LEAD: [&str; 3] = ["record", "geoid", "county"];

/// The cells of `bbox`, each holding the share of every block group its square covers. A cell is
/// estimated where a group it draws on had its income given its county's per person.
pub(crate) fn load(year: u16, bbox: Bbox, work: &Work) -> Result<Grid> {
	let dir = sharded(year, work)?;
	let counties = counties(&dir)?;
	let lat = (bbox.lat[0] / DEG).floor() as i64..=(bbox.lat[1] / DEG).floor() as i64;
	let lon = (bbox.lon[0] / DEG).floor() as i64..=(bbox.lon[1] / DEG).floor() as i64;
	let (header, readers) = shards_in(&dir, lat.flat_map(|a| lon.clone().map(move |o| (a, o))))?;
	ensure!(header[..LEAD.len()] == LEAD, "{} leads with {:?}", dir.display(), &header[..LEAD.len()]);
	let names = &header[LEAD.len()..];
	let at = |name: &str| names.iter().position(|n| n == name).ok_or_else(|| eyre::eyre!("no {name} among {names:?}"));
	let (i_people, i_income) = (at(PEOPLE)?, at(INCOME)?);
	let mut groups: BTreeMap<usize, csv::StringRecord> = BTreeMap::new();
	for rdr in readers {
		for row in rdr?.records() {
			let row = row?;
			groups.insert(row[0].parse().wrap_err_with(|| format!("{} keeps {:?} as a record", dir.display(), &row[0]))?, row);
		}
	}

	let proj = Reproject::try_new(Crs::Albers5070)?;
	let [x0, y0, x1, y1] = bbox.to_plane(&proj)?;
	let mut shp = ShapeReader::with_shx(BufReader::new(std::fs::File::open(dir.join("bg.shp"))?), std::fs::File::open(dir.join("bg.shx"))?)?;
	let mut cells: BTreeMap<(i64, i64), Share> = BTreeMap::new();
	for (&record, row) in &groups {
		let (geoid, county) = (&row[1], &row[2]);
		let raw: Vec<&str> = row.iter().skip(LEAD.len()).collect();
		let people: f64 = raw[i_people].parse().wrap_err_with(|| format!("block group {geoid} counts {:?} people", raw[i_people]))?;
		if people == 0. {
			continue;
		}
		let mut estimated = false;
		let values = raw
			.iter()
			.enumerate()
			.map(|(i, s)| match s.parse::<f64>() {
				Ok(v) if v >= 0. => Ok(v),
				// the Bureau's annotation codes are negative, and an absent row is empty
				_ if i == i_income => {
					let (_, income, held) = counties.get(county).ok_or_else(|| eyre::eyre!("county {county} of block group {geoid} is not listed"))?;
					ensure!(*held > 0, "no block group of county {county} has an income estimated, to give {geoid} its per person");
					estimated = true;
					Ok(people * *income as f64 / *held as f64)
				}
				_ => bail!("block group {geoid}'s {} is {s:?}", names[i]),
			})
			.collect::<Result<Vec<f64>>>()?;

		let shape: Polygon = shp
			.read_nth_shape_as(record)
			.ok_or_else(|| eyre::eyre!("{} has no record {record}", dir.join("bg.shp").display()))?
			.wrap_err_with(|| format!("block group {geoid}'s outline"))?;
		let rings = shape
			.rings()
			.iter()
			.map(|r| r.points().iter().map(|p| proj.to_plane([p.x, p.y]).map(|(x, y)| [x, y])).collect::<Result<Vec<_>>>())
			.collect::<Result<Vec<_>>>()?;
		let whole: f64 = rings.iter().map(|r| signed(r)).sum();
		ensure!(whole != 0., "block group {geoid}'s outline encloses nothing");
		let (lo, hi) = rings.iter().flatten().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
			([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
		});
		let step = |v: f64| (v / RES_M as f64).floor() as i64;
		let (i0, i1, j0, j1) = (step(lo[0].max(x0)), step(hi[0].min(x1)), step(lo[1].max(y0)), step(hi[1].min(y1)));
		for j in j0..=j1 {
			let (s, n) = ((j * RES_M) as f64, ((j + 1) * RES_M) as f64);
			let strip: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| clip(&clip(r, 1, s, true), 1, n, false)).filter(|r| !r.is_empty()).collect();
			if strip.is_empty() {
				continue;
			}
			for i in i0..=i1 {
				let (w, e) = ((i * RES_M) as f64, ((i + 1) * RES_M) as f64);
				let covered: f64 = strip.iter().map(|r| signed(&clip(&clip(r, 0, w, true), 0, e, false))).sum();
				let share = covered / whole;
				if share <= 0. {
					continue;
				}
				let cell = cells.entry((j, i)).or_insert_with(|| Share {
					values: vec![0.; names.len()],
					estimated: false,
					county: (0., String::new()),
				});
				for (c, v) in cell.values.iter_mut().zip(&values) {
					*c += v * share;
				}
				cell.estimated |= estimated;
				if covered.abs() > cell.county.0 {
					cell.county = (covered.abs(), county.to_owned());
				}
			}
		}
	}

	let mut grid = Grid::default();
	let mut row: Vec<(&str, f64)> = Vec::with_capacity(names.len());
	for ((j, i), cell) in cells.into_iter().filter(|(_, c)| c.values[i_people] > 0.) {
		let id = CellId {
			crs: Crs::Albers5070,
			res_m: RES_M as u32,
			north: j * RES_M,
			east: i * RES_M,
		};
		row.clear();
		row.extend(names.iter().map(String::as_str).zip(cell.values));
		grid.push(
			Cell {
				id: id.to_string(),
				place: counties[&cell.county.1].0.clone(),
				ring: id.ring(&proj)?,
				imputed: cell.estimated,
			},
			&row,
		)?;
	}
	ensure!(!grid.is_empty(), "no block group anyone lives in meets {bbox:?}");
	Ok(grid)
}

/// What a cell holds of the block groups it covers.
struct Share {
	values: Vec<f64>,
	estimated: bool,
	/// The county of the group it covers most of, and how much of it, in m².
	county: (f64, String),
}

/// Each county by its five-digit code: its name, and its aggregate income and head count over the
/// block groups whose income is estimated.
fn counties(dir: &Path) -> Result<HashMap<String, (String, i64, i64)>> {
	let path = dir.join("counties.csv");
	csv::Reader::from_path(&path)
		.wrap_err_with(|| format!("opening {}", path.display()))?
		.records()
		.map(|r| {
			let r = r?;
			Ok((r[0].to_owned(), (r[1].to_owned(), r[2].parse()?, r[3].parse()?)))
		})
		.collect()
}

/// The boundaries' outlines beside a shard per [`DEG`] square, each row a block group meeting it —
/// its record among the outlines, its GEOID, its county, and every table's estimates verbatim, empty
/// where the table has no row for it — and `counties.csv` ([`counties`]).
fn sharded(year: u16, work: &Work) -> Result<PathBuf> {
	let stem = format!("cb_{year}_us_bg_500k");
	let boundaries = format!("https://www2.census.gov/geo/tiger/GENZ{year}/shp/{stem}.zip");
	let release = format!("https://www2.census.gov/programs-surveys/acs/summary_file/{year}/table-based-SF");
	let dir = work.derived("data/shards", &Work::digest(&[&boundaries, &release, &DEG.to_string(), &TABLES.join(",")]))?;
	if dir.exists() {
		return Ok(dir);
	}
	let mut out = Sharding::try_new(&dir)?;

	let path = work.archive(&boundaries)?;
	let file = std::fs::File::open(&path).wrap_err_with(|| format!("opening {}", path.display()))?;
	let mut zip = zip::ZipArchive::new(BufReader::new(file)).wrap_err_with(|| format!("{} is not a zip", path.display()))?;
	for ext in ["shp", "shx", "dbf"] {
		let mut member = zip.by_name(&format!("{stem}.{ext}")).wrap_err_with(|| format!("{} has no {stem}.{ext}", path.display()))?;
		let to = out.part.join(format!("bg.{ext}"));
		std::io::copy(&mut member, &mut std::fs::File::create(&to).wrap_err_with(|| format!("creating {}", to.display()))?)?;
	}

	// each table's estimates of each block group, joined by '|' as published
	let mut names: Vec<String> = LEAD.map(str::to_owned).to_vec();
	let mut tables: Vec<(usize, HashMap<String, String>)> = Vec::new();
	for t in TABLES {
		let path = work.archive(&format!("{release}/data/5YRData/acsdt5y{year}-{t}.dat"))?;
		let mut lines = BufReader::new(std::fs::File::open(&path).wrap_err_with(|| format!("opening {}", path.display()))?).lines();
		let head = lines.next().ok_or_else(|| eyre::eyre!("{} is empty", path.display()))??;
		let head: Vec<&str> = head.split('|').collect();
		ensure!(head[0] == "GEO_ID", "{} leads with {:?}", path.display(), head[0]);
		let estimates: Vec<usize> = (1..head.len()).filter(|&i| head[i].contains("_E")).collect();
		names.extend(estimates.iter().map(|&i| head[i].to_owned()));
		let mut rows = HashMap::new();
		for line in lines {
			let line = line?;
			let Some(rest) = line.strip_prefix("1500000US") else { continue };
			let p: Vec<&str> = rest.split('|').collect();
			ensure!(p.len() == head.len(), "{}: {} fields where the header has {}", path.display(), p.len(), head.len());
			rows.insert(p[0].to_owned(), estimates.iter().map(|&i| p[i]).collect::<Vec<_>>().join("|"));
		}
		tables.push((estimates.len(), rows));
	}
	out.header(&names)?;
	let at = |name: &str| names.iter().position(|n| n == name).expect("a column of a table read above") - LEAD.len();
	let (i_people, i_income) = (at(PEOPLE), at(INCOME));

	let geos = work.archive(&format!("{release}/documentation/Geos{year}5YR.txt"))?;
	let mut lines = BufReader::new(std::fs::File::open(&geos).wrap_err_with(|| format!("opening {}", geos.display()))?).lines();
	let head = lines.next().ok_or_else(|| eyre::eyre!("{} is empty", geos.display()))??;
	let head: Vec<&str> = head.split('|').collect();
	let col = |n: &str| head.iter().position(|h| *h == n).ok_or_else(|| eyre::eyre!("{} has no column {n}", geos.display()));
	let (i_geo, i_name) = (col("GEO_ID")?, col("NAME")?);
	let mut counties: BTreeMap<String, (String, i64, i64)> = BTreeMap::new();
	for line in lines {
		let line = line?;
		let p: Vec<&str> = line.split('|').collect();
		if let Some(code) = p[i_geo].strip_prefix("0500000US") {
			counties.insert(code.to_owned(), (p[i_name].to_owned(), 0, 0));
		}
	}

	let mut shapes = shapefile::Reader::from_path(out.part.join("bg.shp")).wrap_err("the block groups' outlines")?;
	let (mut groups, mut unpublished) = (0usize, 0usize);
	for (record, shape) in shapes.iter_shapes_and_records_as::<Polygon, dbase::Record>().enumerate() {
		let (shape, fields) = shape?;
		let geoid = match fields.get("GEOID") {
			Some(dbase::FieldValue::Character(Some(g))) => g.clone(),
			other => bail!("block group outline {record} has GEOID {other:?}"),
		};
		let estimates: Vec<String> = tables
			.iter()
			.map(|(n, rows)| rows.get(&geoid).cloned().unwrap_or_else(|| vec![""; *n].join("|"))) // a table with no row for it: empty, which a load reads by column
			.collect();
		let estimates: Vec<&str> = estimates.iter().flat_map(|e| e.split('|')).collect();
		ensure!(
			estimates.len() == names.len() - LEAD.len(),
			"block group {geoid}: {} estimates for {} columns",
			estimates.len(),
			names.len() - LEAD.len()
		);
		if estimates[i_people].is_empty() {
			unpublished += 1; // outlined, and in no estimate of this release
			continue;
		}
		let county = &geoid[..5];
		let c = counties
			.get_mut(county)
			.ok_or_else(|| eyre::eyre!("block group {geoid} is in county {county}, which {} does not name", geos.display()))?;
		if let Ok(income) = estimates[i_income].parse::<i64>()
			&& income >= 0
		{
			c.1 += income;
			c.2 += estimates[i_people]
				.parse::<i64>()
				.wrap_err_with(|| format!("block group {geoid} counts {:?} people", estimates[i_people]))?;
		}
		let mut on: BTreeSet<Shard> = BTreeSet::new();
		for ring in shape.rings() {
			let (lo, hi) = ring
				.points()
				.iter()
				.fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p.y), lo[1].min(p.x)], [hi[0].max(p.y), hi[1].max(p.x)]));
			let step = |v: f64| (v / DEG).floor() as i64;
			on.extend((step(lo[0])..=step(hi[0])).flat_map(|a| (step(lo[1])..=step(hi[1])).map(move |o| (a, o))));
		}
		let lead = [record.to_string(), geoid.clone(), county.to_owned()];
		for shard in on {
			out.row(shard, lead.iter().map(String::as_str).chain(estimates.iter().copied()))?;
		}
		groups += 1;
	}
	let mut w = csv::Writer::from_path(out.part.join("counties.csv"))?;
	w.write_record(["county", "name", "income", "people"])?;
	for (code, (name, income, people)) in &counties {
		w.write_record([code.as_str(), name, &income.to_string(), &people.to_string()])?;
	}
	w.flush()?;
	eprintln!("ACS {year}: {groups} block groups into {} shards; {unpublished} outlined and not estimated", out.finish()?);
	Ok(dir)
}

/// Twice the signed area of `ring`, counter-clockwise positive, halved.
fn signed(ring: &[[f64; 2]]) -> f64 {
	let n = ring.len();
	(0..n).map(|k| ring[k][0] * ring[(k + 1) % n][1] - ring[(k + 1) % n][0] * ring[k][1]).sum::<f64>() / 2.
}

/// `ring`'s part on one side of the line where coordinate `axis` is `at`: above it, or below.
fn clip(ring: &[[f64; 2]], axis: usize, at: f64, above: bool) -> Vec<[f64; 2]> {
	let inside = |p: &[f64; 2]| if above { p[axis] >= at } else { p[axis] <= at };
	let cross = |a: &[f64; 2], b: &[f64; 2]| {
		let t = (at - a[axis]) / (b[axis] - a[axis]);
		let mut p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
		p[axis] = at;
		p
	};
	let mut out = Vec::with_capacity(ring.len());
	for (k, b) in ring.iter().enumerate() {
		let a = &ring[(k + ring.len() - 1) % ring.len()];
		match (inside(a), inside(b)) {
			(true, true) => out.push(*b),
			(true, false) => out.push(cross(a, b)),
			(false, true) => {
				out.push(cross(a, b));
				out.push(*b);
			}
			(false, false) => {}
		}
	}
	out
}
