//! Where on Earth: land or sea, and named places to aim at.

use std::sync::{Arc, OnceLock};

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;

const WIDTH: usize = 1440;
const HEIGHT: usize = 720;

/// Coarse map of the seas (quarter-degree cells), decoded in the background from the specular map.
#[derive(Resource, Clone, Default)]
pub struct LandMask {
    sea: Arc<OnceLock<Vec<bool>>>,
}

impl LandMask {
    pub fn load() -> Self {
        let mask = Self::default();
        let sea = mask.sea.clone();
        std::thread::spawn(move || {
            let path = crate::asset_path("textures/earth_specular.jpg");
            let Ok(bytes) = std::fs::read(&path) else {
                warn!("{} not found: every impact point counts as land", path.display());
                return;
            };
            match Image::from_buffer(
                &bytes,
                ImageType::Extension("jpg"),
                CompressedImageFormats::NONE,
                false,
                ImageSampler::Default,
                RenderAssetUsages::MAIN_WORLD,
            ) {
                Ok(image) => {
                    let _ = sea.set(downsample(&image));
                }
                Err(e) => warn!("cannot decode {}: {e}", path.display()),
            }
        });
        mask
    }

    /// Whether the point is at sea (false until the map is ready).
    pub fn is_sea(&self, lat_deg: f64, lon_deg: f64) -> bool {
        let Some(sea) = self.sea.get() else { return false };
        let x = ((lon_deg + 180.0) / 360.0).rem_euclid(1.0) * WIDTH as f64;
        let y = ((90.0 - lat_deg) / 180.0).clamp(0.0, 0.9999) * HEIGHT as f64;
        sea[y as usize * WIDTH + (x as usize).min(WIDTH - 1)]
    }

    /// Plausible depth of the sea, m (0 on land): shallow shelves near the coast, 4 km in the open ocean.
    pub fn sea_depth_m(&self, lat_deg: f64, lon_deg: f64) -> f64 {
        if !self.is_sea(lat_deg, lon_deg) {
            return 0.0;
        }
        let stretch = 1.0 / lat_deg.to_radians().cos().max(0.1);
        for (radius_deg, depth) in [(0.5, 60.0), (1.0, 150.0), (2.0, 1000.0), (4.0, 3000.0)] {
            for k in 0..16 {
                let a = k as f64 * std::f64::consts::TAU / 16.0;
                if !self.is_sea(lat_deg + radius_deg * a.sin(), lon_deg + radius_deg * a.cos() * stretch) {
                    return depth;
                }
            }
        }
        4000.0
    }
}

fn downsample(image: &Image) -> Vec<bool> {
    let (w, h) = (image.width(), image.height());
    (0..HEIGHT * WIDTH)
        .map(|i| {
            let x = ((i % WIDTH) as f32 + 0.5) / WIDTH as f32 * w as f32;
            let y = ((i / WIDTH) as f32 + 0.5) / HEIGHT as f32 * h as f32;
            image.get_color_at(x as u32, y as u32).is_ok_and(|c| c.to_srgba().red > 0.5)
        })
        .collect()
}

/// Places to aim at: name, latitude, longitude.
pub const PLACES: [(&str, f64, f64); 40] = [
    ("Rome", 41.9, 12.5),
    ("Milan", 45.46, 9.19),
    ("Paris", 48.86, 2.35),
    ("London", 51.51, -0.13),
    ("Berlin", 52.52, 13.4),
    ("Madrid", 40.42, -3.7),
    ("Athens", 37.98, 23.73),
    ("Istanbul", 41.01, 28.98),
    ("Moscow", 55.76, 37.62),
    ("Cairo", 30.04, 31.24),
    ("Lagos", 6.52, 3.38),
    ("Nairobi", -1.29, 36.82),
    ("Cape Town", -33.92, 18.42),
    ("Dubai", 25.2, 55.27),
    ("Mumbai", 19.08, 72.88),
    ("Delhi", 28.61, 77.21),
    ("Beijing", 39.9, 116.4),
    ("Shanghai", 31.23, 121.47),
    ("Tokyo", 35.68, 139.69),
    ("Seoul", 37.57, 126.98),
    ("Bangkok", 13.76, 100.5),
    ("Singapore", 1.35, 103.82),
    ("Jakarta", -6.21, 106.85),
    ("Sydney", -33.87, 151.21),
    ("New York", 40.71, -74.01),
    ("Los Angeles", 34.05, -118.24),
    ("Chicago", 41.88, -87.63),
    ("Mexico City", 19.43, -99.13),
    ("Rio de Janeiro", -22.91, -43.17),
    ("Buenos Aires", -34.6, -58.38),
    ("Lima", -12.05, -77.04),
    ("Reykjavik", 64.15, -21.94),
    ("Sahara", 23.0, 10.0),
    ("Amazon", -5.0, -62.0),
    ("Siberia", 62.0, 100.0),
    ("Antarctica", -80.0, 90.0),
    ("North Atlantic", 35.0, -45.0),
    ("Mediterranean", 34.5, 18.0),
    ("Central Pacific", 5.0, -155.0),
    ("Indian Ocean", -20.0, 78.0),
];

/// Human description of a point on Earth.
pub fn describe(lat_deg: f64, lon_deg: f64, land: &LandMask) -> String {
    let here = super::dir_from_lat_lon(lat_deg, lon_deg);
    let (name, km) = PLACES
        .iter()
        .map(|&(name, lat, lon)| (name, here.angle_between(super::dir_from_lat_lon(lat, lon)) * 6371.0))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .expect("places");
    let depth = land.sea_depth_m(lat_deg, lon_deg);
    let ground = if depth > 0.0 { format!("sea, about {} deep", super::ui::fmt_len(depth)) } else { "land".into() };
    if km < 30.0 {
        format!("{name} ({ground})")
    } else if km < 900.0 {
        format!("{} from {name} ({ground})", super::ui::fmt_len(km * 1000.0))
    } else {
        ground
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_tells_land_from_sea() {
        let mask = LandMask::load();
        for _ in 0..600 {
            if mask.sea.get().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(mask.sea.get().is_some(), "map not decoded");
        for (name, lat, lon) in PLACES {
            let expected = matches!(name, "North Atlantic" | "Mediterranean" | "Central Pacific" | "Indian Ocean");
            // Cities on a coast may fall on either side of it.
            let coastal =
                !matches!(name, "Sahara" | "Amazon" | "Siberia" | "Moscow" | "Madrid" | "Beijing" | "Antarctica");
            assert!(expected == mask.is_sea(lat, lon) || (coastal && !expected), "{name}");
        }
        assert_eq!(mask.sea_depth_m(23.0, 10.0), 0.0);
        assert_eq!(mask.sea_depth_m(5.0, -155.0), 4000.0);
    }
}
