//! Number and unit formatting helpers for the UI.

use crate::astro::time::{calendar_from_jd, utc_from_tdb};

/// Astronomical Unit in km (IAU 2012).
const AU_KM: f64 = 149_597_870.7;
/// Speed of light in km/s.
const C_KM_S: f64 = 299_792.458;

/// Format a distance: < 1e6 km → "384,400 km" (thousands separators); otherwise "1.524 AU".
pub fn distance(km: f64) -> String {
    if km.abs() < 1_000_000.0 {
        let abs = km.abs();
        let formatted = if abs < 100.0 { format!("{:.1}", abs) } else { format_thousands(abs.round() as i64) };
        if km < 0.0 { format!("−{}", formatted) } else { format!("{} km", formatted) }
    } else {
        let au = km / AU_KM;
        format!("{:.3} AU", au)
    }
}

/// Always show in km with thousands separators.
pub fn km(km: f64) -> String {
    let abs = km.abs();
    let formatted = if abs < 100.0 { format!("{:.1}", abs) } else { format_thousands(abs.round() as i64) };
    if km < 0.0 { format!("−{} km", formatted) } else { format!("{} km", formatted) }
}

/// Format mass in kg with scientific notation and Unicode superscript exponent.
pub fn mass(kg: f64) -> String {
    if kg == 0.0 {
        return "0 kg".to_string();
    }
    let exp = kg.abs().log10().floor() as i32;
    let mantissa = kg / 10f64.powi(exp);
    let sign = if kg < 0.0 { "−" } else { "" };
    format!("{}{:.3} × 10{} kg", sign, mantissa, superscript(exp))
}

/// Format a duration in days with appropriate units.
pub fn duration_days(days: f64) -> String {
    let abs = days.abs();
    if abs < 2.0 {
        // Hours and minutes
        let total_hours = abs * 24.0;
        let hours = total_hours.floor() as i64;
        let minutes = ((total_hours - hours as f64) * 60.0).round() as i64;
        if hours > 0 { format!("{} h {} min", hours, minutes) } else { format!("{} min", minutes) }
    } else if abs < 1000.0 {
        format!("{:.2} days", abs)
    } else {
        let years = abs / 365.25;
        format!("{:.1} years", years)
    }
}

/// Format light travel time for a distance in km.
pub fn light_time(km: f64) -> String {
    let seconds = km.abs() / C_KM_S;
    if seconds < 2.0 {
        format!("{:.1} s", seconds)
    } else if seconds < 120.0 {
        let mins = (seconds / 60.0).floor() as i64;
        let secs = (seconds - mins as f64 * 60.0).round() as i64;
        format!("{} min {} s", mins, secs)
    } else if seconds < 7200.0 {
        let hours = (seconds / 3600.0).floor() as i64;
        let mins = ((seconds - hours as f64 * 3600.0) / 60.0).round() as i64;
        format!("{} h {} min", hours, mins)
    } else {
        let days = (seconds / 86400.0).floor() as i64;
        let hours = ((seconds - days as f64 * 86400.0) / 3600.0).round() as i64;
        format!("{} d {} h", days, hours)
    }
}

/// Format a TDB Julian Date as "YYYY-MM-DD HH:MM:SS UTC".
pub fn date_time(jd_tdb: f64) -> String {
    let jd_utc = utc_from_tdb(jd_tdb);
    let cal = calendar_from_jd(jd_utc);
    if cal.year < 1 {
        format!(
            "{:05}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
            cal.year, cal.month, cal.day, cal.hour, cal.minute, cal.second as u32
        )
    } else {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
            cal.year, cal.month, cal.day, cal.hour, cal.minute, cal.second as u32
        )
    }
}

/// Format a simulation rate (simulated seconds per real second).
pub fn rate(sim_seconds_per_second: f64) -> String {
    let sign = if sim_seconds_per_second < 0.0 { "−" } else { "" };
    let abs = sim_seconds_per_second.abs();

    if abs < 1e-9 {
        return "paused".to_string();
    }

    let presets: &[(f64, &str)] = &[
        (31_557_600.0, "year/s"),
        (2_592_000.0, "month/s"),
        (604_800.0, "week/s"),
        (86_400.0, "day/s"),
        (3_600.0, "h/s"),
        (60.0, "min/s"),
        (1.0, "real time"),
    ];

    for &(val, label) in presets {
        if (abs - val).abs() < 0.01 * val.max(1.0) {
            return format!("{}{}", sign, label);
        }
    }

    // Generic multiplier
    if abs >= 86_400.0 {
        let days = abs / 86_400.0;
        format!("{}{:.1} days/s", sign, days)
    } else if abs >= 3_600.0 {
        let hours = abs / 3_600.0;
        format!("{}{:.1} h/s", sign, hours)
    } else if abs >= 60.0 {
        let mins = abs / 60.0;
        format!("{}{:.1} min/s", sign, mins)
    } else {
        format!("{}×{:.2}", sign, abs)
    }
}

/// Format an integer with thousands separators (commas).
fn format_thousands(n: i64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut result = String::with_capacity(s.len() + s.len() / 3);
    let count = bytes.len();
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (count - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(b as char);
    }
    result
}

/// Convert an integer exponent to Unicode superscript digits.
fn superscript(n: i32) -> String {
    if n == 0 {
        return "⁰".to_string();
    }
    let digits = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    let sign = if n < 0 { "⁻" } else { "" };
    let abs = n.unsigned_abs();
    let mut s = String::new();
    for c in abs.to_string().chars() {
        s.push(digits[c as usize - '0' as usize]);
    }
    format!("{}{}", sign, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_distance_km() {
        assert_eq!(distance(384_400.0), "384,400 km");
        assert_eq!(distance(50.0), "50.0 km");
        assert_eq!(distance(99.9), "99.9 km");
    }

    #[test]
    fn test_distance_au() {
        let result = distance(149_597_870.7);
        assert!(result.contains("AU"));
        assert!(result.starts_with("1."));
    }

    #[test]
    fn test_km_format() {
        assert_eq!(km(60_268.0), "60,268 km");
        assert_eq!(km(50.0), "50.0 km");
    }

    #[test]
    fn test_mass() {
        let m = mass(5.972e24);
        assert!(m.contains("kg"));
        assert!(m.contains("× 10"));
    }

    #[test]
    fn test_duration_days() {
        assert!(duration_days(0.5).contains("h"));
        assert!(duration_days(27.32).contains("days"));
        assert!(duration_days(365.25 * 10.0).contains("years"));
    }

    #[test]
    fn test_light_time() {
        let result = light_time(149_597_870.7);
        assert!(result.contains("min"));
    }

    #[test]
    fn test_date_time() {
        // J2000.0 in TDB → UTC is approximately 2000-01-01 11:58:55.7
        let result = date_time(2451545.0);
        assert!(result.contains("2000"));
        assert!(result.contains("UTC"));
    }

    #[test]
    fn test_rate() {
        assert_eq!(rate(1.0), "real time");
        assert_eq!(rate(86400.0), "day/s");
        assert_eq!(rate(-86400.0), "−day/s");
    }

    #[test]
    fn test_superscript() {
        assert_eq!(superscript(24), "²⁴");
        assert_eq!(superscript(-3), "⁻³");
        assert_eq!(superscript(0), "⁰");
    }

    #[test]
    fn test_format_thousands() {
        assert_eq!(format_thousands(1234567), "1,234,567");
        assert_eq!(format_thousands(100), "100");
        assert_eq!(format_thousands(999), "999");
    }
}
