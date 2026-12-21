/// Julian Date of the J2000.0 epoch (2000 January 1, 12:00 TT).
pub const J2000_JD: f64 = 2451545.0;
/// Number of SI seconds in one mean solar day.
pub const SECONDS_PER_DAY: f64 = 86400.0;
/// Julian centuries per century (36525 days).
pub const DAYS_PER_CENTURY: f64 = 36525.0;

/// A calendar date with sub-day precision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalendarDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: f64,
}

/// Convert a [`CalendarDate`] to Julian Date using Meeus ch. 7.
///
/// Applies the Gregorian correction for dates on or after 1582-10-15 and
/// the Julian-calendar correction otherwise. The fractional day is derived
/// from `hour`, `minute`, and `second`.
pub fn jd_from_calendar(c: &CalendarDate) -> f64 {
    let mut y = c.year;
    let mut m = c.month as i32;

    // Meeus ch. 7: if month <= 2, treat as previous year, months 13/14.
    if m <= 2 {
        y -= 1;
        m += 12;
    }

    let a = y / 100;
    // Gregorian correction for dates on or after the Gregorian reform.
    let gregorian = (c.year, c.month, c.day) >= (1582, 10, 15);
    let b = if gregorian { 2 - a + a / 4 } else { 0 };

    let jd_int =
        (365.25 * (y + 4716) as f64).floor() + (30.6001 * (m + 1) as f64).floor() + c.day as f64 + b as f64 - 1524.5;

    jd_int + (c.hour as f64 + c.minute as f64 / 60.0 + c.second / 3600.0) / 24.0
}

/// Convert a Julian Date to a [`CalendarDate`] using Meeus ch. 7.
///
/// Handles the Gregorian/Julian calendar boundary and ensures that seconds
/// never reach 60.0 (rounding up carries into the next minute, etc.).
pub fn calendar_from_jd(jd: f64) -> CalendarDate {
    // Round to the millisecond first so that 59.9999 s never displays as 60 s.
    let jd_ms = ((jd + 0.5) * 86_400_000.0).round() / 86_400_000.0;
    let z = jd_ms.floor();
    let f = jd_ms - z;
    let a = if z < 2_299_161.0 {
        z
    } else {
        let alpha = ((z - 1_867_216.25) / 36_524.25).floor();
        z + 1.0 + alpha - (alpha / 4.0).floor()
    };
    let b = a + 1524.0;
    let c = ((b - 122.1) / 365.25).floor();
    let d = (365.25 * c).floor();
    let e = ((b - d) / 30.6001).floor();
    let day = (b - d - (30.6001 * e).floor()) as u32;
    let month = if e < 14.0 { e - 1.0 } else { e - 13.0 } as u32;
    let year = if month > 2 { c - 4716.0 } else { c - 4715.0 } as i32;

    let total_ms = (f * 86_400_000.0).round() as u64;
    let total_ms = total_ms.min(86_400_000 - 1);
    let hour = (total_ms / 3_600_000) as u32;
    let minute = ((total_ms / 60_000) % 60) as u32;
    let second = (total_ms % 60_000) as f64 / 1000.0;
    CalendarDate { year, month, day, hour, minute, second }
}

/// Approximate ΔT (TT − UTC) in seconds for a given calendar year.
///
/// Uses piecewise-linear interpolation through tabulated values for
/// 1950 ≤ *year* ≤ 2025, a constant of 69.20 s for 2025 < *year* ≤ 2100,
/// and the polynomial `−20 + 32 u²` (with `u = (year − 1820) / 100`)
/// otherwise.
pub fn delta_t_seconds(year: f64) -> f64 {
    const TABLE: &[(f64, f64)] = &[
        (1950.0, 29.07),
        (1960.0, 33.15),
        (1970.0, 40.18),
        (1980.0, 50.54),
        (1990.0, 56.86),
        (2000.0, 63.83),
        (2010.0, 66.07),
        (2020.0, 69.36),
        (2025.0, 69.20),
    ];

    if (1950.0..=2025.0).contains(&year) {
        for i in 0..TABLE.len() - 1 {
            let (y0, s0) = TABLE[i];
            let (y1, s1) = TABLE[i + 1];
            if year >= y0 && year <= y1 {
                return s0 + (s1 - s0) * (year - y0) / (y1 - y0);
            }
        }
    }

    if year > 2025.0 && year <= 2100.0 {
        return 69.20;
    }

    let u = (year - 1820.0) / 100.0;
    -20.0 + 32.0 * u * u
}

/// Convert a UTC Julian Date to TDB (≈ TT for this precision).
pub fn tdb_from_utc(jd_utc: f64) -> f64 {
    let cal = calendar_from_jd(jd_utc);
    jd_utc + delta_t_seconds(cal.year as f64) / SECONDS_PER_DAY
}

/// Convert a TDB Julian Date to UTC (one fixed-point iteration).
pub fn utc_from_tdb(jd_tdb: f64) -> f64 {
    let cal = calendar_from_jd(jd_tdb);
    jd_tdb - delta_t_seconds(cal.year as f64) / SECONDS_PER_DAY
}

/// Days elapsed since the J2000.0 epoch.
pub fn days_since_j2000(jd: f64) -> f64 {
    jd - J2000_JD
}

/// Julian centuries elapsed since the J2000.0 epoch.
pub fn centuries_since_j2000(jd: f64) -> f64 {
    (jd - J2000_JD) / DAYS_PER_CENTURY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn j2000_epoch() {
        let c = CalendarDate { year: 2000, month: 1, day: 1, hour: 12, minute: 0, second: 0.0 };
        assert!((jd_from_calendar(&c) - J2000_JD).abs() < 1e-9);
    }

    #[test]
    fn sputnik_1_launch() {
        let c = CalendarDate { year: 1957, month: 10, day: 4, hour: 19, minute: 26, second: 24.0 };
        assert!((jd_from_calendar(&c) - 2436116.31).abs() < 0.01);
    }

    #[test]
    fn julian_calendar_date() {
        let c = CalendarDate { year: 333, month: 1, day: 27, hour: 12, minute: 0, second: 0.0 };
        assert!((jd_from_calendar(&c) - 1842713.0).abs() < 1e-9);
    }

    #[test]
    fn round_trip_five_dates() {
        let dates = [
            CalendarDate { year: 2000, month: 1, day: 1, hour: 12, minute: 0, second: 0.0 },
            CalendarDate { year: 1957, month: 10, day: 4, hour: 19, minute: 26, second: 24.0 },
            CalendarDate { year: 333, month: 1, day: 27, hour: 12, minute: 0, second: 0.0 },
            CalendarDate { year: 2025, month: 6, day: 15, hour: 8, minute: 30, second: 45.5 },
            CalendarDate { year: 1583, month: 3, day: 1, hour: 0, minute: 0, second: 0.0 },
        ];
        for c in &dates {
            let jd = jd_from_calendar(c);
            let back = calendar_from_jd(jd);
            assert_eq!(back.year, c.year, "year mismatch for JD {}", jd);
            assert_eq!(back.month, c.month, "month mismatch for JD {}", jd);
            assert_eq!(back.day, c.day, "day mismatch for JD {}", jd);
            assert_eq!(back.hour, c.hour, "hour mismatch for JD {}", jd);
            assert_eq!(back.minute, c.minute, "minute mismatch for JD {}", jd);
            assert!((back.second - c.second).abs() < 1.0, "second mismatch: {} vs {}", back.second, c.second);
        }
    }

    #[test]
    fn delta_t_table_values() {
        assert!((delta_t_seconds(2000.0) - 63.83).abs() < 1e-9);
        assert!((delta_t_seconds(1950.0) - 29.07).abs() < 1e-9);
    }

    #[test]
    fn delta_t_extrapolation() {
        // year > 2100 uses polynomial: u = (year - 1820)/100
        let y = 2200.0;
        let u = (y - 1820.0) / 100.0;
        assert!((delta_t_seconds(y) - (-20.0 + 32.0 * u * u)).abs() < 1e-9);
    }

    #[test]
    fn delta_t_2025_to_2100_constant() {
        for y in [2026.0, 2050.0, 2099.0] {
            assert!((delta_t_seconds(y) - 69.20).abs() < 1e-9);
        }
    }

    #[test]
    fn days_and_centuries_since_j2000() {
        assert!(days_since_j2000(J2000_JD).abs() < 1e-15);
        assert!(centuries_since_j2000(J2000_JD).abs() < 1e-15);
        let jd = J2000_JD + DAYS_PER_CENTURY;
        assert!((centuries_since_j2000(jd) - 1.0).abs() < 1e-15);
    }

    #[test]
    fn tdb_utc_round_trip() {
        let jd_utc = J2000_JD;
        let jd_tdb = tdb_from_utc(jd_utc);
        let jd_utc_back = utc_from_tdb(jd_tdb);
        assert!((jd_utc - jd_utc_back).abs() < 1e-9);
    }

    #[test]
    fn seconds_never_reach_60() {
        // Test a range of JD values to ensure second field is in [0, 60)
        for i in 0..1000 {
            let jd = J2000_JD + i as f64 * 0.000_1;
            let c = calendar_from_jd(jd);
            assert!(c.second >= 0.0 && c.second < 60.0, "second={} at jd={}", c.second, jd);
        }
    }
}
