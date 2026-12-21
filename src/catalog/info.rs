//! Descriptive information shown in the UI.

/// A named surface or atmospheric feature that the camera can fly to.
#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    pub name: &'static str,
    /// Short category, e.g. "Shield volcano", "Impact basin", "Landing site".
    pub kind: &'static str,
    /// Planetocentric latitude and east-positive longitude in degrees; `None` for features that drift
    /// (storms) or have no fixed location.
    pub lat_lon: Option<(f64, f64)>,
    /// Approximate size (diameter or length), km.
    pub size_km: Option<f64>,
    pub description: &'static str,
}

/// A ring or ring region (radii from the planet centre).
#[derive(Debug, Clone, PartialEq)]
pub struct RingFeature {
    pub name: &'static str,
    pub inner_km: f64,
    pub outer_km: f64,
    pub description: &'static str,
}

/// Free-form descriptive data for one body. Numeric properties are not duplicated here: the UI
/// derives them from the physical data in [`super::Body`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BodyInfo {
    /// One-paragraph overview.
    pub summary: &'static str,
    /// Classification, e.g. "Terrestrial planet", "Galilean moon", "Norse group (retrograde irregular)".
    pub group: String,
    pub discovery: String,
    pub surface_temperature: &'static str,
    pub atmosphere: &'static str,
    pub exploration: &'static str,
    pub features: Vec<Feature>,
    pub ring_features: Vec<RingFeature>,
    /// Credit for the surface map.
    pub map_credit: &'static str,
}

/// Shorthand constructor used by the curated tables.
pub const fn feat(
    name: &'static str,
    kind: &'static str,
    lat: f64,
    lon_east: f64,
    size_km: f64,
    description: &'static str,
) -> Feature {
    Feature { name, kind, lat_lon: Some((lat, lon_east)), size_km: Some(size_km), description }
}
