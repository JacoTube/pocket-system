//! What an impact leaves behind over days, years and centuries: the dust veil and its spread by the
//! winds, the impact winter, fires, dying and returning vegetation, cities going dark.
//!
//! A deliberately small model anchored on published results:
//! - Dust: the optical depth injected grows with the energy and is anchored on a Bennu-sized impact
//!   (~6e18 J), for which Dai & Timmermann (2025) find sunlight down by about a fifth and a cooling
//!   of about 4 K.
//! - Winter: for Chicxulub, soot and dust cooled the globe by about 26 K, below freezing for years
//!   (Brugger, Feulner & Petri 2017), with darkness for one to two years (Bardeen et al. 2017).
//! - Removal: settling with a time constant of over a year, and coagulation, which quickly clears the
//!   excess of very thick veils.

pub const DAY: f64 = 86_400.0;
pub const YEAR: f64 = 365.25 * DAY;

/// Spacing of the pre-integrated climate table, days.
const STEP_DAYS: f64 = 5.0;
const STEPS: usize = 40 * 73;

/// Climate response of a planet with Earth-like oceans to one impact.
#[derive(Debug, Clone)]
pub struct Aftermath {
    /// Global mean optical depth of the dust and soot at injection.
    pub tau0: f64,
    /// Fraction of the land set on fire by re-entering ejecta (0-1).
    pub fire: f64,
    /// Whether there are plants, harvests and cities to speak of.
    pub living: bool,
    /// Global temperature change every `STEP_DAYS` from the impact, K.
    cooling: Vec<f32>,
}

/// State of the planet at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Climate {
    /// Global mean optical depth of dust and soot.
    pub tau: f64,
    /// Fraction of the normal sunlight that reaches the ground (global mean).
    pub sunlight: f64,
    /// Change of the global mean temperature, K.
    pub temperature: f64,
    /// Fraction of the vegetation dead (0-1).
    pub dead: f64,
    /// Fraction of the cities still lit (0-1).
    pub lights: f64,
}

impl Default for Climate {
    fn default() -> Self {
        Self { tau: 0.0, sunlight: 1.0, temperature: 0.0, dead: 0.0, lights: 1.0 }
    }
}

fn ease(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Optical depth injected by an impact releasing `energy` (J) at the ground, or in the air.
pub fn injected_dust(energy: f64, airburst: bool) -> f64 {
    let tau = (energy / 6.0e18).max(0.0).powf(0.55);
    (if airburst { 0.1 * tau } else { tau }).min(200.0)
}

/// Fraction of the sunlight that gets through an optical depth (diffuse light included).
pub fn transmission(tau: f64) -> f64 {
    1.0 / (1.0 + 0.2 * tau.max(0.0))
}

impl Aftermath {
    pub fn new(energy: f64, airburst: bool, fire: f64) -> Self {
        let mut a = Self { tau0: injected_dust(energy, airburst), fire, living: true, cooling: Vec::new() };
        // Mixed-layer response: the land cools within months, the ocean delays the recovery.
        let mut t = 0.0f64;
        a.cooling = (0..STEPS)
            .map(|k| {
                let now = t as f32;
                let target = -38.0 * (1.0 - transmission(a.dust(k as f64 * STEP_DAYS * DAY))).powf(1.3);
                let lag_days = if target < t { 120.0 } else { 1100.0 };
                t += (target - t) * (STEP_DAYS / lag_days);
                now
            })
            .collect();
        a
    }

    /// Global mean optical depth `age` seconds after the impact: settling plus coagulation,
    /// the solution of dτ/dt = −τ/T − c τ².
    pub fn dust(&self, age: f64) -> f64 {
        if age < 0.0 || self.tau0 <= 0.0 {
            return 0.0;
        }
        let years = age / YEAR;
        let (settling, coagulation) = (1.4, 0.09);
        let e = (years / settling).exp();
        if !e.is_finite() {
            return 0.0;
        }
        1.0 / (e / self.tau0 + coagulation * settling * (e - 1.0))
    }

    /// Global temperature change, K.
    pub fn temperature(&self, age: f64) -> f64 {
        if age <= 0.0 {
            return 0.0;
        }
        let x = age / DAY / STEP_DAYS;
        let k = x as usize;
        if k + 1 >= self.cooling.len() {
            let last = self.cooling.last().copied().unwrap_or(0.0) as f64;
            let end = self.cooling.len() as f64 * STEP_DAYS * DAY;
            return last * (-(age - end) / (6.0 * YEAR)).exp();
        }
        let f = x - k as f64;
        self.cooling[k] as f64 * (1.0 - f) + self.cooling[k + 1] as f64 * f
    }

    /// Everything at once, `age` seconds after the impact.
    pub fn at(&self, age: f64) -> Climate {
        if age < 0.0 {
            return Climate::default();
        }
        // The winds need weeks to carry the veil around the globe; the largest impacts throw it everywhere.
        let covered = ease(0.0, (20.0 - 17.0 * violence(self.tau0)) * DAY, age);
        let tau = self.dust(age) * covered;
        let sunlight = transmission(tau);
        let temperature = self.temperature(age);
        // Plants burn at once, and die in the dark and the cold over the following months. Ferns and
        // grass return in a few years, forests over decades.
        let killed = (ease(0.45, 0.9, 1.0 - transmission(self.tau0)) * 0.95).max(self.fire * 0.9);
        let burnt = self.fire * 0.9 * ease(0.1 * DAY, 3.0 * DAY, age);
        let died = burnt.max(killed * ease(20.0 * DAY, 240.0 * DAY, age));
        let dead = died * (1.0 - ease(2.5 * YEAR, 45.0 * YEAR, age).powf(0.7));
        // Power grids and harvests fail together.
        let collapse = ease(0.30, 0.85, 1.0 - transmission(self.tau0)).max(self.fire);
        let lights =
            1.0 - collapse * ease(1.0 * DAY, 150.0 * DAY, age) * (1.0 - 0.8 * ease(30.0 * YEAR, 150.0 * YEAR, age));
        Climate { tau, sunlight, temperature, dead, lights }
    }
}

/// How much of the dust arrives everywhere ballistically instead of drifting with the winds (0-1).
fn violence(tau0: f64) -> f64 {
    ease(5.0, 80.0, tau0)
}

/// How far the winds have carried the dust: half-widths of the veil in longitude and latitude, and the
/// drift of its centre in longitude (radians), for a plume born `radius` (radians) wide.
///
/// Stratospheric winds of ~25 m/s circle the globe in two to three weeks, as after Pinatubo;
/// spreading over the latitudes takes months. Violent injections (`tau0` ≫ 1) arrive everywhere
/// ballistically within a day.
pub fn spread(age: f64, radius: f64, tau0: f64) -> (f64, f64, f64) {
    let days = (age / DAY).max(0.0);
    let ballistic = violence(tau0);
    let push = 6.0 * ballistic * days.min(3.0);
    let lon = radius + 0.10 * days.powf(1.25) + 0.05 * days.min(1.0) + push;
    let lat = radius + 0.030 * days.powf(0.95) + 0.03 * days.min(1.0) + push * 0.6;
    let drift = -0.16 * days.min(40.0) * (1.0 - ballistic);
    (lon, lat, drift)
}

/// What the planet is going through, in a sentence.
pub fn describe(c: &Climate, a: &Aftermath, age: f64) -> &'static str {
    let t = c.temperature;
    if !a.living {
        return if c.tau > 0.5 {
            "Dust hides the surface"
        } else if c.tau > 0.02 {
            "A thin veil of dust is slowly settling"
        } else {
            "The dust has settled; the scar remains"
        };
    }
    if age < 2.0 * DAY && a.fire > 0.3 {
        "Falling debris turns the sky red-hot; forests burn on every continent"
    } else if c.sunlight < 0.12 {
        "Darkness: too little light for photosynthesis, the food chains collapse"
    } else if age < 12.0 * DAY && a.tau0 > 0.02 {
        "The winds stretch the dust plume into a band around the globe"
    } else if t < -15.0 {
        "Impact winter: snow and ice down to the tropics"
    } else if c.sunlight < 0.6 {
        "Perpetual twilight: crops fail all over the world"
    } else if t < -5.0 {
        "The dust is clearing, but the planet is still in an ice age climate"
    } else if t < -1.0 || c.sunlight < 0.9 {
        "Years without a summer: colder and drier, harvests shrink"
    } else if c.dead > 0.25 {
        "The light is back; ferns and grass reclaim the burnt land"
    } else if c.tau > 0.05 {
        "A thin veil of dust circles the globe: vivid red sunsets"
    } else if c.dead > 0.02 {
        "Forests are growing back"
    } else {
        "The climate has recovered; the scar remains"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bennu_sized_impact_matches_dai_and_timmermann() {
        let a = Aftermath::new(6.0e18, false, 0.0);
        let coldest = (0..60).map(|m| a.temperature(m as f64 * YEAR / 12.0)).fold(0.0, f64::min);
        assert!((-5.5..-1.5).contains(&coldest), "{coldest}");
        assert!((0.75..0.9).contains(&transmission(a.tau0)));
    }

    #[test]
    fn chicxulub_brings_years_of_winter_and_then_recovery() {
        let a = Aftermath::new(4.9e23, false, 1.0);
        let coldest = (0..120).map(|m| a.temperature(m as f64 * YEAR / 12.0)).fold(0.0, f64::min);
        assert!((-33.0..-20.0).contains(&coldest), "{coldest}");
        assert!(a.at(60.0 * DAY).sunlight < 0.1);
        assert!(a.at(3.0 * YEAR).temperature < -10.0);
        let late = a.at(100.0 * YEAR);
        assert!(late.temperature > -0.5 && late.dead < 0.02 && late.sunlight > 0.99);
    }

    #[test]
    fn small_airbursts_leave_the_climate_alone() {
        let a = Aftermath::new(6.0e16, true, 0.0);
        let c = a.at(100.0 * DAY);
        assert!(c.temperature > -0.2 && c.lights > 0.99 && c.dead < 0.01);
    }

    #[test]
    fn nothing_happens_before_the_impact() {
        let a = Aftermath::new(4.9e23, false, 1.0);
        assert_eq!(a.at(-1.0), Climate::default());
    }

    #[test]
    fn dust_only_decreases() {
        let a = Aftermath::new(1.0e22, false, 0.0);
        let mut last = f64::MAX;
        for w in 0..500 {
            let d = a.dust(w as f64 * 7.0 * DAY);
            assert!(d <= last && d >= 0.0);
            last = d;
        }
        assert_eq!(a.dust(1.0e13), 0.0);
    }

    #[test]
    fn veil_circles_the_globe_in_weeks() {
        let (lon, lat, _) = spread(25.0 * DAY, 0.01, 1.0);
        assert!(lon > std::f64::consts::PI && lat < 1.2);
        let (lon, lat, _) = spread(1.0 * DAY, 0.05, 150.0);
        assert!(lon > std::f64::consts::PI && lat > std::f64::consts::FRAC_PI_2);
    }
}
