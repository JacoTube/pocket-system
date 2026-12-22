//! Resources and messages shared between the UI, the camera and the renderer.

use bevy::math::DVec3;
use bevy::prelude::*;

use crate::catalog::BodyId;

/// Currently selected and hovered bodies.
#[derive(Resource, Debug, Default, Clone)]
pub struct Selection {
    pub selected: Option<BodyId>,
    pub hovered: Option<BodyId>,
}

/// User-facing display options.
#[derive(Resource, Debug, Clone)]
pub struct ViewSettings {
    pub show_orbits: bool,
    pub show_labels: bool,
    /// Show the ~400 small irregular moons (labels, orbits, markers).
    pub show_minor_moons: bool,
    pub show_asteroids: bool,
    pub show_kuiper_belt: bool,
    pub show_stars: bool,
    pub show_milky_way: bool,
    pub show_rings: bool,
    pub show_atmospheres: bool,
    /// Venus: show the cloud deck (true) or the radar surface map (false).
    pub venus_clouds: bool,
    /// Automatic exposure follows the focused body's distance from the Sun.
    pub auto_exposure: bool,
    /// Manual exposure compensation in EV (added to the automatic value when enabled).
    pub exposure_ev: f32,
    /// Star brightness multiplier.
    pub star_brightness: f32,
    /// Show the help overlay.
    pub show_help: bool,
    /// Show the frame-time / statistics overlay.
    pub show_stats: bool,
    /// Show the windows and panels (Tab toggles).
    pub show_ui: bool,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            show_orbits: true,
            show_labels: true,
            show_minor_moons: false,
            show_asteroids: true,
            show_kuiper_belt: true,
            show_stars: true,
            show_milky_way: true,
            show_rings: true,
            show_atmospheres: true,
            venus_clouds: true,
            auto_exposure: true,
            exposure_ev: 0.0,
            star_brightness: 1.0,
            show_help: false,
            show_stats: false,
            show_ui: true,
        }
    }
}

/// Requests sent to the camera controller.
#[derive(Message, Debug, Clone, PartialEq)]
pub enum CameraCommand {
    /// Smoothly fly to a body and frame it.
    FlyTo(BodyId),
    /// Fly to a point above a surface feature: planetocentric latitude / east longitude (degrees).
    FlyToFeature { body: BodyId, lat_deg: f64, lon_deg: f64 },
    /// Fly to a viewpoint showing a ring region at the given radius (km) of a planet.
    FlyToRing { body: BodyId, radius_km: f64 },
    /// Frame the whole planetary system of the focused body (its moons' orbits).
    FrameSystem(BodyId),
    /// Return to the default overview of the inner Solar System.
    Overview,
    /// Watch an impact: orbit `pivot_local` (body-fixed km from the centre) from the body-fixed direction
    /// `dir_local` at `distance_km`, turning with the body.
    FlyToImpact { body: BodyId, dir_local: DVec3, distance_km: f64, pivot_local: DVec3, up_local: DVec3 },
}

/// Snapshot of the camera, written by the camera controller every frame (read-only for others).
#[derive(Resource, Debug, Clone, Default)]
pub struct CameraState {
    /// Heliocentric position of the camera (km, ecliptic J2000). Render space is `to_render(p - position)`.
    pub position: DVec3,
    /// Body the camera orbits.
    pub focus: Option<BodyId>,
    /// Distance from the focus body's centre (km).
    pub distance_km: f64,
    /// Vertical field of view (radians).
    pub fov_y: f32,
    /// True while a fly-to animation is running.
    pub flying: bool,
}

/// Marker for the main 3D camera.
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct MainCamera;
