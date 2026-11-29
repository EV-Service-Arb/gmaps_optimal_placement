//! A grid's equal-area plane <-> WGS84. proj4rs speaks radians on the geographic side.
use eyre::{Result, bail, eyre};
use proj4rs::Proj;

const WGS84: &str = "+proj=longlat +ellps=WGS84 +towgs84=0,0,0,0,0,0,0 +no_defs";

/// The plane a grid's cells are squares of, by its EPSG code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Crs {
	/// EPSG:3035, ETRS89-LAEA: Europe's.
	Laea3035,
	/// EPSG:5070, NAD83 / Conus Albers: equal-area over every state, if bent far from the lower 48.
	Albers5070,
}
impl Crs {
	pub fn epsg(self) -> u32 {
		match self {
			Self::Laea3035 => 3035,
			Self::Albers5070 => 5070,
		}
	}

	pub fn of(epsg: u32) -> Result<Self> {
		Ok(match epsg {
			3035 => Self::Laea3035,
			5070 => Self::Albers5070,
			_ => bail!("no grid is on EPSG:{epsg}"),
		})
	}

	fn proj(self) -> &'static str {
		match self {
			Self::Laea3035 => "+proj=laea +lat_0=52 +lon_0=10 +x_0=4321000 +y_0=3210000 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs",
			Self::Albers5070 => "+proj=aea +lat_0=23 +lon_0=-96 +lat_1=29.5 +lat_2=45.5 +x_0=0 +y_0=0 +ellps=GRS80 +towgs84=0,0,0,0,0,0,0 +units=m +no_defs",
		}
	}
}

pub struct Reproject {
	pub crs: Crs,
	plane: Proj,
	wgs84: Proj,
}

impl Reproject {
	pub fn try_new(crs: Crs) -> Result<Self> {
		Ok(Self {
			crs,
			plane: Proj::from_proj_string(crs.proj()).map_err(|e| eyre!("EPSG:{} proj string: {e}", crs.epsg()))?,
			wgs84: Proj::from_proj_string(WGS84).map_err(|e| eyre!("EPSG:4326 proj string: {e}"))?,
		})
	}

	/// -> (lon, lat) in degrees
	pub fn to_wgs84(&self, [x, y]: [f64; 2]) -> Result<(f64, f64)> {
		let mut p = (x, y, 0.0);
		proj4rs::transform::transform(&self.plane, &self.wgs84, &mut p).map_err(|e| eyre!("{} -> 4326 at ({x}, {y}): {e}", self.crs.epsg()))?;
		Ok((p.0.to_degrees(), p.1.to_degrees()))
	}

	/// (lon, lat) in degrees -> metres on the plane
	pub fn to_plane(&self, [lon, lat]: [f64; 2]) -> Result<(f64, f64)> {
		let mut p = (lon.to_radians(), lat.to_radians(), 0.0);
		proj4rs::transform::transform(&self.wgs84, &self.plane, &mut p).map_err(|e| eyre!("4326 -> {} at ({lon}, {lat}): {e}", self.crs.epsg()))?;
		Ok((p.0, p.1))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A degree of latitude is ~111 km, so this is a millimetre — five orders below the 200 m cell
	/// this positions, and the floor of proj4rs' iterative LAEA inverse.
	const EPS_DEG: f64 = 1e-8;

	/// Against PROJ's own answer for EPSG:3035 -> EPSG:4326.
	#[test]
	fn reference_point() {
		let r = Reproject::try_new(Crs::Laea3035).unwrap();
		let (lon, lat) = r.to_wgs84([3945600., 2513800.]).unwrap();
		assert!((lon - 5.189070396012167).abs() < EPS_DEG, "lon {lon}");
		assert!((lat - 45.62762410095679).abs() < EPS_DEG, "lat {lat}");
	}

	#[test]
	fn round_trip() {
		let r = Reproject::try_new(Crs::Laea3035).unwrap();
		for (lon, lat) in [(3.0863, 45.7797), (10.0, 52.0), (-9.1, 38.7), (24.9, 60.2)] {
			let (x, y) = r.to_plane([lon, lat]).unwrap();
			let (lon2, lat2) = r.to_wgs84([x, y]).unwrap();
			assert!((lon - lon2).abs() < EPS_DEG, "({lon}, {lat}) -> ({x}, {y}) -> ({lon2}, {lat2})");
			assert!((lat - lat2).abs() < EPS_DEG, "({lon}, {lat}) -> ({x}, {y}) -> ({lon2}, {lat2})");
		}
	}

	/// The origin is the one point whose expected value needs no reference table.
	#[test]
	fn false_origin() {
		let r = Reproject::try_new(Crs::Laea3035).unwrap();
		let (x, y) = r.to_plane([10.0, 52.0]).unwrap();
		assert!((x - 4321000.).abs() < 1e-6, "({x}, {y})");
		assert!((y - 3210000.).abs() < 1e-6, "({x}, {y})");
		let (x, y) = Reproject::try_new(Crs::Albers5070).unwrap().to_plane([-96.0, 23.0]).unwrap();
		assert!(x.abs() < 1e-6, "({x}, {y})");
		assert!(y.abs() < 1e-6, "({x}, {y})");
	}
}
