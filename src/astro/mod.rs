//! Pure astronomy: time scales, Kepler orbits, reference frames, planetary and lunar ephemerides
//! and IAU rotation models. No ECS code lives here.
//!
//! This module is a small self-contained library: a few helpers are exercised only by its tests.
#![allow(dead_code)]

pub mod frames;
pub mod geometry;
pub mod kepler;
pub mod moon;
pub mod planets;
pub mod rotation;
pub mod time;

/// One astronomical unit in kilometres (IAU 2012 Resolution B2).
pub const AU_KM: f64 = 149_597_870.7;
/// Speed of light in vacuum, km/s.
pub const C_KM_S: f64 = 299_792.458;
