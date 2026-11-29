//! The ACS arm end to end, on two block groups of Denver written as the Census Bureau publishes them.
use std::io::Write;

use gmaps_optimal_placement_core::grid::Bbox;
use gmaps_optimal_placement_sources::{GridSource, Work, grid};
use shapefile::dbase::{FieldValue, Record, TableWriterBuilder};

const B01003: &str = "GEO_ID|B01003_E001|B01003_M001\n0500000US08031|1500|0\n1500000US080310001001|1000|100\n1500000US080310001002|500|90\n";
const B11001: &str = "GEO_ID|B11001_E001|B11001_M001|B11001_E002|B11001_M002\n1500000US080310001001|400|40|300|30\n1500000US080310001002|200|20|100|10\n";
const B19313: &str = "GEO_ID|B19313_E001|B19313_M001\n1500000US080310001001|30000000|1000\n1500000US080310001002|-666666666|-222222222\n";
const B25044: &str = "GEO_ID|B25044_E001|B25044_M001|B25044_E002|B25044_M002\n1500000US080310001001|400|40|250|25\n1500000US080310001002|200|20|50|5\n";
const B25024: &str = "GEO_ID|B25024_E001|B25024_M001|B25024_E002|B25024_M002\n1500000US080310001001|420|40|200|20\n1500000US080310001002|210|20|190|19\n";
const GEOS: &str = "FILEID|SUMLEVEL|GEO_ID|NAME\nACSSF|050|0500000US08031|Denver County, Colorado\nACSSF|150|1500000US080310001001|Block Group 1\n";

/// Each block group a square of lon/lat, west and east of -104.99.
fn work_with_fixture(name: &str) -> (tempdir::Dir, Work) {
	let dir = tempdir::Dir::new(name);
	let data = dir.path().join("data");
	std::fs::create_dir_all(data.join("shp")).unwrap();
	let shp = data.join("shp/cb_2023_us_bg_500k.shp");
	let table = TableWriterBuilder::new()
		.add_character_field("GEOID".try_into().unwrap(), 12)
		.add_character_field("STATEFP".try_into().unwrap(), 2)
		.add_character_field("COUNTYFP".try_into().unwrap(), 3);
	let mut w = shapefile::Writer::from_path(&shp, table).unwrap();
	for (geoid, west) in [("080310001001", -105.0), ("080310001002", -104.99)] {
		// clockwise, as an outer ring is written
		let ring = vec![
			shapefile::Point::new(west, 39.74),
			shapefile::Point::new(west, 39.75),
			shapefile::Point::new(west + 0.01, 39.75),
			shapefile::Point::new(west + 0.01, 39.74),
			shapefile::Point::new(west, 39.74),
		];
		let mut r = Record::default();
		r.insert("GEOID".into(), FieldValue::Character(Some(geoid.into())));
		r.insert("STATEFP".into(), FieldValue::Character(Some("08".into())));
		r.insert("COUNTYFP".into(), FieldValue::Character(Some("031".into())));
		w.write_shape_and_record(&shapefile::Polygon::new(shapefile::PolygonRing::Outer(ring)), &r).unwrap();
	}
	drop(w);
	let mut z = zip::ZipWriter::new(std::fs::File::create(data.join("cb_2023_us_bg_500k.zip")).unwrap());
	for ext in ["shp", "shx", "dbf"] {
		z.start_file(format!("cb_2023_us_bg_500k.{ext}"), zip::write::SimpleFileOptions::default()).unwrap();
		z.write_all(&std::fs::read(shp.with_extension(ext)).unwrap()).unwrap();
	}
	z.finish().unwrap();
	for (t, body) in [("b01003", B01003), ("b11001", B11001), ("b19313", B19313), ("b25044", B25044), ("b25024", B25024)] {
		std::fs::write(data.join(format!("acsdt5y2023-{t}.dat")), body).unwrap();
	}
	std::fs::write(data.join("Geos20235YR.txt"), GEOS).unwrap();
	let work = Work::at(dir.path(), Box::new(crate::Answers::default()));
	(dir, work)
}

/// What a block group counts is spread over the cells its outline covers and nowhere else, so the
/// cells over both hold what both do; one whose income the Bureau could not estimate is given its
/// county's per person, and its cells say so.
#[test]
fn two_block_groups_of_denver() {
	let (_dir, work) = work_with_fixture("acs");
	let g = grid::load(
		GridSource::Acs5yBlockGroup,
		2023,
		Bbox {
			lat: [39.73, 39.76],
			lon: [-105.01, -104.97],
		},
		&work,
	)
	.unwrap();

	let sum = |c: &str| g.columns[c].iter().sum::<f64>();
	assert!((sum("B01003_E001") - 1500.).abs() < 1e-6, "{} people over the cells", sum("B01003_E001"));
	assert!((sum("B19313_E001") / 45_000_000. - 1.).abs() < 1e-9, "{} of income over the cells", sum("B19313_E001"));
	assert!((sum("B25024_E002") - 390.).abs() < 1e-6);
	assert!(
		g.cells.iter().all(|c| c.id.starts_with("CRS5070RES200mN") && c.place == "Denver County, Colorado"),
		"{:?}",
		g.cells[0]
	);

	let east = |c: &gmaps_optimal_placement_core::Cell| c.centre()[1] > -104.99;
	let estimated = g.cells.iter().filter(|c| c.imputed).count();
	assert!(estimated > 0, "only cells over the east group are estimated");
	assert!(
		g.cells.iter().filter(|c| c.imputed).all(|c| c.ring.iter().any(|p| p[0] > -104.99)),
		"only cells over the east group are estimated"
	);
	assert!(g.cells.iter().filter(|c| east(c)).all(|c| c.imputed));
}

/// A frame reads only what its outline covers: a narrower one, fewer cells and fewer people.
#[test]
fn a_frame_over_one_block_group() {
	let (_dir, work) = work_with_fixture("acs_west");
	let g = grid::load(
		GridSource::Acs5yBlockGroup,
		2023,
		Bbox {
			lat: [39.741, 39.749],
			lon: [-104.999, -104.992],
		},
		&work,
	)
	.unwrap();
	assert!(g.cells.iter().all(|c| !c.imputed), "nothing over the west group is estimated");
	let people: f64 = g.columns["B01003_E001"].iter().sum();
	assert!(people > 0., "{people}");
	assert!(people < 1000., "{people}");
}

mod tempdir {
	use std::path::{Path, PathBuf};

	pub struct Dir(PathBuf);

	impl Dir {
		pub fn new(name: &str) -> Self {
			let p = std::env::temp_dir().join(format!("gmaps_optimal_placement_test_{name}_{}", std::process::id()));
			let _ = std::fs::remove_dir_all(&p);
			std::fs::create_dir_all(&p).unwrap();
			Self(p)
		}

		pub fn path(&self) -> &Path {
			&self.0
		}
	}

	impl Drop for Dir {
		fn drop(&mut self) {
			let _ = std::fs::remove_dir_all(&self.0); // best effort: a leftover temp dir is not a test failure
		}
	}
}
