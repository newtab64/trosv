//! PHP value formatting the JSON contract depends on.

use laravel::time::Timestamp;

/// PHP `round()`: half away from zero, with its pre-rounding for values like 1.005.
pub(crate) fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    let scaled = value * scale;
    let rounded = scaled.round();
    let off = (scaled - rounded) * scaled.signum();
    let tie = off < 0.5 && (off.abs() - 0.5).abs() < 1e-9 * scaled.abs().max(1.0);
    let nudged = if tie && off > 0.0 {
        rounded + scaled.signum()
    } else {
        rounded
    };
    nudged / scale
}

/// PHP's `(int)` cast: drops the fraction, and clamps what an integer cannot hold.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "std has no other float to integer conversion; this one clamps"
)]
pub(crate) const fn whole(value: f64) -> i64 {
    value as i64
}

/// An integer as a float, as PHP and Python do in mixed arithmetic.
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "std has no lossless i64 to f64 conversion; money and counts stay far below 2^53"
)]
pub(crate) const fn real(value: i64) -> f64 {
    value as f64
}

/// PHP's `json_encode` writes a whole float without a decimal point (`5.0` => `5`).
pub(crate) fn float(value: f64) -> serde_json::Value {
    if value.trunc().total_cmp(&value).is_eq() && value.abs() < 1e15 {
        serde_json::json!(whole(value))
    } else {
        serde_json::json!(value)
    }
}

/// Carbon's `toISOString()`: UTC with six fractional digits.
pub(crate) fn iso(time: Timestamp) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%S.%6fZ").to_string()
}

pub(crate) fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64, places: i32) -> f64 {
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let across = lat1.to_radians().cos() * lat2.to_radians().cos();
    let a = across.mul_add((d_lon / 2.0).sin().powi(2), (d_lat / 2.0).sin().powi(2));
    round(6371.0 * 2.0 * a.sqrt().min(1.0).asin(), places)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_like_php() {
        assert_eq!(round(4.25, 1), 4.3);
        assert_eq!(round(1.005, 2), 1.01);
        assert_eq!(round(-2.5, 0), -3.0);
        assert_eq!(round(4.34, 1), 4.3);
    }

    #[test]
    fn distance() {
        assert_eq!(haversine_km(10.0, 106.0, 10.0, 106.0, 2), 0.0);
        assert!((haversine_km(21.0285, 105.8542, 10.8231, 106.6297, 0) - 1138.0).abs() < 10.0);
    }
}
