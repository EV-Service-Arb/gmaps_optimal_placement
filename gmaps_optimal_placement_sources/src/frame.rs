//! What is drawn of an area: one circle. Cells and competitors are taken inside it.
use gmaps_optimal_placement_core::grid::Bbox;

pub(crate) const M_PER_DEG: f64 = 111_320.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
	/// [lat, lon].
	pub center: [f64; 2],
	pub radius_m: f64,
}
impl Frame {
	pub fn contains(&self, at: [f64; 2]) -> bool {
		self.distance_m(at) <= self.radius_m
	}

	/// From the centre, flat over the frame.
	pub(crate) fn distance_m(&self, [lat, lng]: [f64; 2]) -> f64 {
		let c = self.center;
		((lng - c[1]) * M_PER_DEG * c[0].to_radians().cos()).hypot((lat - c[0]) * M_PER_DEG)
	}

	/// Whether any of `b` is inside.
	pub fn meets(&self, b: Bbox) -> bool {
		let lat = self.center[0].clamp(b.lat[0], b.lat[1]);
		let lng = self.center[1].clamp(b.lon[0], b.lon[1]);
		self.contains([lat, lng])
	}

	pub fn bbox(&self) -> Bbox {
		let [lat, lng] = self.center;
		let (dlat, dlon) = (self.radius_m / M_PER_DEG, self.radius_m / (M_PER_DEG * lat.to_radians().cos()));
		Bbox {
			lat: [lat - dlat, lat + dlat],
			lon: [lng - dlon, lng + dlon],
		}
	}

	pub fn area_m2(&self) -> f64 {
		std::f64::consts::PI * self.radius_m * self.radius_m
	}

	/// The Web-Mercator zoom at which the frame fills a ~1000 px map.
	pub fn zoom(&self) -> u8 {
		let b = self.bbox();
		let span = (b.lon[1] - b.lon[0]).max((b.lat[1] - b.lat[0]) / self.center[0].to_radians().cos());
		(1000. / 256. * 360. / span).log2().floor().clamp(0., 18.) as u8
	}
}
