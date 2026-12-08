//! Position du Soleil vue depuis la Terre.
//!
//! Le point subsolaire est l'endroit de la surface terrestre à la verticale
//! duquel se trouve le Soleil. C'est le centre de la face éclairée ; le
//! terminateur jour/nuit en est le grand cercle à 90°.
//!
//! Formules de basse précision de l'*Astronomical Almanac* (~0,01° d'erreur),
//! suffisantes pour un terminateur visuellement exact. La phase éphémérides
//! multi-corps (VSOP87) remplacera ce module sans changer son interface.

use chrono::{DateTime, Utc};

/// Point subsolaire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Subsolar {
    /// Latitude en degrés, positive vers le nord.
    pub lat_deg: f64,
    /// Longitude en degrés, positive vers l'est, dans [-180, +180].
    pub lon_deg: f64,
}

/// Jour julien d'une date UTC.
/// `2000-01-01T12:00:00Z` vaut exactement `2451545.0` (époque J2000.0).
pub fn julian_day(dt: DateTime<Utc>) -> f64 {
    const UNIX_EPOCH_JD: f64 = 2440587.5; // 1970-01-01T00:00:00Z
    let secs = dt.timestamp() as f64 + dt.timestamp_subsec_micros() as f64 / 1e6;
    UNIX_EPOCH_JD + secs / 86_400.0
}

/// Point subsolaire pour un jour julien UTC donné.
pub fn subsolar_point(jd: f64) -> Subsolar {
    let t = jd - 2_451_545.0; // jours depuis J2000.0

    // Longitude moyenne et anomalie moyenne du Soleil (degrés).
    let l = (280.460 + 0.985_647_4 * t).rem_euclid(360.0);
    let g = (357.528 + 0.985_600_3 * t).rem_euclid(360.0).to_radians();

    // Longitude écliptique apparente et obliquité de l'écliptique.
    let lambda =
        (l + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).rem_euclid(360.0).to_radians();
    let eps = (23.439 - 0.000_000_4 * t).to_radians();

    // Ascension droite et déclinaison géocentriques du Soleil.
    let ra = f64::atan2(eps.cos() * lambda.sin(), lambda.cos())
        .to_degrees()
        .rem_euclid(360.0);
    let dec = f64::asin(eps.sin() * lambda.sin()).to_degrees();

    // Temps sidéral moyen de Greenwich (heures), converti en degrés.
    let gmst_hours = (18.697_374_558 + 24.065_709_824_419_08 * t).rem_euclid(24.0);
    let gmst_deg = gmst_hours * 15.0;

    Subsolar { lat_deg: dec, lon_deg: normalize_lon(ra - gmst_deg) }
}

/// Normalise une longitude dans [-180, +180).
pub fn normalize_lon(lon: f64) -> f64 {
    let mut l = lon.rem_euclid(360.0);
    if l >= 180.0 {
        l -= 360.0;
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn j2000_epoch() {
        let jd = julian_day(Utc.with_ymd_and_hms(2000, 1, 1, 12, 0, 0).unwrap());
        assert!((jd - 2_451_545.0).abs() < 1e-6, "jd = {jd}");
    }

    #[test]
    fn longitude_normalization() {
        assert_eq!(normalize_lon(0.0), 0.0);
        assert!((normalize_lon(190.0) - (-170.0)).abs() < 1e-9);
        assert!((normalize_lon(-190.0) - 170.0).abs() < 1e-9);
        assert!((normalize_lon(360.5) - 0.5).abs() < 1e-9);
        assert!((normalize_lon(-180.0) - (-180.0)).abs() < 1e-9);
    }

    #[test]
    fn equinox_sanity() {
        // Vers l'équinoxe de mars 2026, le Soleil est au zénith de l'équateur.
        let dt = Utc.with_ymd_and_hms(2026, 3, 20, 12, 0, 0).unwrap();
        let s = subsolar_point(julian_day(dt));
        assert!(s.lat_deg.abs() < 1.5, "lat subsolaire = {}", s.lat_deg);
    }

    #[test]
    fn subsolar_stays_on_earth() {
        let s = subsolar_point(julian_day(Utc::now()));
        assert!((-90.0..=90.0).contains(&s.lat_deg), "lat = {}", s.lat_deg);
        assert!((-180.0..180.0).contains(&s.lon_deg), "lon = {}", s.lon_deg);
    }

    /// Zenith solaire calculé par l'algorithme PSA (crates.io `spa`,
    /// implémentation indépendante de nos formules, ~0,5' d'arc).
    fn spa_zenith(dt: DateTime<Utc>, lat: f64, lon: f64) -> f64 {
        let pos = spa::solar_position::<spa::StdFloatOps>(dt, lat, lon)
            .expect("paramètres dans les bornes");
        pos.zenith_angle
    }

    /// Au point subsolaire, le zenith solaire doit être nul : nos formules
    /// et l'algorithme indépendant doivent être d'accord.
    #[test]
    fn subsolar_matches_spa() {
        let cases = [
            (2026, 1, 15, 0, 0, 0),
            (2026, 7, 4, 12, 30, 0),
            (2025, 11, 20, 18, 30, 0),
        ];
        for &(y, mo, d, h, mi, s) in &cases {
            let dt = Utc.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap();
            let sub = subsolar_point(julian_day(dt));
            let z = spa_zenith(dt, sub.lat_deg, sub.lon_deg);
            assert!(z < 0.3, "zenith SPA = {z}° au point subsolaire pour {dt}");
        }
    }
}
