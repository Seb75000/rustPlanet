//! Cuisson du relief (bump map) dans la carte jour — méthode xplanet.
//!
//! Portage fidèle de `Map::AddBumpMap` (xplanet 1.3.0, src/Map.cpp) :
//! l'ombrage du relief est calculé une fois par texel de la carte, AVANT
//! toute projection, et cuit dans la texture jour :
//!
//! 1. la surface est déplacée radialement de `h = luma × 0,1 ×
//!    bump_scale / 255` (en rayons planétaires) ;
//! 2. la normale 3D de la surface déplacée est le produit vectoriel des
//!    différences finies vers les quatre voisins (± 1 texel en latitude,
//!    ± 1 en longitude avec bouclage) — géométrie exacte, courbure de la
//!    planète comprise ;
//! 3. l'ombrage est le RATIO de l'éclairement Lambert du relief sur
//!    celui de la sphère lisse : l'angle d'incidence est divisé, le
//!    contraste du relief est quasi uniforme de midi au terminateur —
//!    pas de crêtes noires à soleil rasant ;
//! 4. la carte jour est fondue vers le texel NUIT de la même position,
//!    jamais vers du noir pur.
//!
//! Le relief vit ainsi dans la texture jour : il traverse le
//! terminateur avec le même fondu jour/nuit que le reste de la carte,
//! reste lisse à tout niveau de zoom, et vaut pour toutes les
//! projections.

use crate::ortho::geo_vector;
use crate::render::NIGHT_FALLBACK_FACTOR;
use crate::sun::Subsolar;
use image::RgbaImage;

/// Déplacement radial maximal (rayons planétaires) pour un texel de
/// relief à 255 avec `bump_scale = 1` — la constante de xplanet.
const HEIGHT_UNIT: f64 = 0.1;

type Vec3 = [f64; 3];

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Cuit l'ombrage du relief dans `day`, en place.
///
/// `bump` doit avoir les mêmes dimensions que `day` (vérifié par
/// l'appelant). Comme xplanet, les lignes polaires (première et
/// dernière) ne sont pas ombrées.
pub fn bake_bump_shading(
    day: &mut RgbaImage,
    night: Option<&RgbaImage>,
    bump: &RgbaImage,
    sub: &Subsolar,
    bump_scale: f64,
) {
    let (w, h) = (day.width() as usize, day.height() as usize);
    debug_assert_eq!((w, h), (bump.width() as usize, bump.height() as usize));
    let scale = HEIGHT_UNIT * bump_scale / 255.0;
    let sun = geo_vector(sub.lat_deg, sub.lon_deg);

    // Trigonométrie des centres de texels, précalculée une seule fois.
    let lons: Vec<(f64, f64)> = (0..w)
        .map(|i| {
            let lon = (-180.0 + 360.0 * (i as f64 + 0.5) / w as f64).to_radians();
            (lon.cos(), lon.sin())
        })
        .collect();
    let lats: Vec<(f64, f64)> = (0..h)
        .map(|j| {
            let lat = (90.0 - 180.0 * (j as f64 + 0.5) / h as f64).to_radians();
            (lat.cos(), lat.sin())
        })
        .collect();

    // Lignes intérieures (1..h-1) réparties en bandes sur les cœurs
    // disponibles : chaque fil écrit des lignes disjointes — pas de
    // verrou, résultat déterministe.
    let inner = h.saturating_sub(2);
    if inner == 0 {
        return;
    }
    let nthreads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(8)
        .min(inner);
    let rows_per = (inner + nthreads - 1) / nthreads;

    let w4 = w * 4;
    let buf: &mut [u8] = &mut *day;
    // La ligne 0 (pôle Nord) n'est pas ombrée : on la saute.
    let (_, rest) = buf.split_at_mut(w4);

    let mut bands: Vec<(usize, usize, &mut [u8])> = Vec::with_capacity(nthreads);
    let mut rest = rest;
    let mut j0 = 1usize;
    while j0 < h - 1 {
        let rows = rows_per.min(h - 1 - j0);
        let (band, tail) = rest.split_at_mut(rows * w4);
        bands.push((j0, rows, band));
        rest = tail;
        j0 += rows;
    }

    std::thread::scope(|s| {
        // Emprunts partagés (Copy) plutôt que moves des vecteurs.
        let (lons, lats) = (&lons, &lats);
        for (j0, _rows, band) in bands {
            s.spawn(move || {
                bake_band(band, j0, w, bump, night, lons, lats, sun, scale);
            });
        }
    });
}

/// Ombrage d'une bande de lignes de `day`, en place.
#[allow(clippy::too_many_arguments)]
fn bake_band(
    band: &mut [u8],
    j0: usize,
    w: usize,
    bump: &RgbaImage,
    night: Option<&RgbaImage>,
    lons: &[(f64, f64)],
    lats: &[(f64, f64)],
    sun: Vec3,
    scale: f64,
) {
    let night_texel = |i: usize, j: usize, c: usize, d: f64| -> f64 {
        match night {
            Some(night) => night.get_pixel(i as u32, j as u32)[c] as f64,
            None => d * f64::from(NIGHT_FALLBACK_FACTOR),
        }
    };

    for (jj, row) in band.chunks_exact_mut(w * 4).enumerate() {
        let j = j0 + jj;
        let (cos_lat, sin_lat) = lats[j];
        let (cos_lat_n, sin_lat_n) = lats[j - 1];
        let (cos_lat_s, sin_lat_s) = lats[j + 1];
        for i in 0..w {
            let (cos_lon, sin_lon) = lons[i];
            let i_e = (i + 1) % w;
            let i_w = (i + w - 1) % w;

            // Hauteurs des quatre voisins sur la sphère déplacée.
            let hplat = 1.0 + height_at(bump, i, j - 1, scale);
            let hmlat = 1.0 + height_at(bump, i, j + 1, scale);
            let hplon = 1.0 + height_at(bump, i_e, j, scale);
            let hmlon = 1.0 + height_at(bump, i_w, j, scale);

            // Différences finies 3D (dh/dlat, dh/dlon) sur la surface
            // déplacée.
            let dhdlat = [
                hplat * cos_lat_n * cos_lon - hmlat * cos_lat_s * cos_lon,
                hplat * cos_lat_n * sin_lon - hmlat * cos_lat_s * sin_lon,
                hplat * sin_lat_n - hmlat * sin_lat_s,
            ];
            let (cos_lon_e, sin_lon_e) = lons[i_e];
            let (cos_lon_w, sin_lon_w) = lons[i_w];
            let dhdlon = [
                hplon * cos_lat * cos_lon_e - hmlon * cos_lat * cos_lon_w,
                hplon * cos_lat * sin_lon_e - hmlon * cos_lat * sin_lon_w,
                hplon * sin_lat - hmlon * sin_lat,
            ];

            // Normale de la surface déplacée : est × nord = extérieur.
            let normt = [
                dhdlon[1] * dhdlat[2] - dhdlon[2] * dhdlat[1],
                dhdlon[2] * dhdlat[0] - dhdlon[0] * dhdlat[2],
                dhdlon[0] * dhdlat[1] - dhdlon[1] * dhdlat[0],
            ];
            let len = dot(normt, normt).sqrt();
            let normt = if len > 0.0 {
                [normt[0] / len, normt[1] / len, normt[2] / len]
            } else {
                [cos_lat * cos_lon, cos_lat * sin_lon, sin_lat]
            };

            // Éclairements Lambert : surface déplacée (relief) et
            // sphère lisse — leur ratio isole le relief.
            let shadt = 0.5 * (1.0 + dot(sun, normt));
            let shadn = 0.5 * (1.0 + dot(sun, [cos_lat * cos_lon, cos_lat * sin_lon, sin_lat]));
            // Nuit profonde (shadn → 0) : la texture jour n'y est pas
            // visible, laisser le texel intact évite tout artefact.
            let shading = if shadn > 1e-9 {
                (shadt / shadn).clamp(0.0, 1.0)
            } else {
                1.0
            };

            // Fusion jour → nuit selon l'ombrage.
            let o = i * 4;
            for c in 0..3 {
                let d = row[o + c] as f64;
                let n = night_texel(i, j, c, d);
                row[o + c] = (n + (d - n) * shading).round() as u8;
            }
        }
    }
}

/// Hauteur du terrain (rayons planétaires) au texel (x, y) de la carte
/// de relief — comme xplanet, le canal rouge.
fn height_at(bump: &RgbaImage, x: usize, y: usize, scale: f64) -> f64 {
    bump.get_pixel(x as u32, y as u32)[0] as f64 * scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([rgb[0], rgb[1], rgb[2], 255]))
    }

    /// Longitude du centre du texel x.
    fn lon_of(w: u32, x: u32) -> f64 {
        -180.0 + 360.0 * (x as f64 + 0.5) / w as f64
    }

    /// Carte de relief en rampe : monte vers l'est (`rise` positif) ou
    /// descend (négatif), avec un pas de `step` niveaux par texel.
    fn ramp(w: u32, h: u32, step: f64) -> RgbaImage {
        let mut bump = RgbaImage::new(w, h);
        for (x, _y, p) in bump.enumerate_pixels_mut() {
            let v = (128.0 + step * x as f64).clamp(0.0, 255.0) as u8;
            *p = Rgba([v, v, v, 255]);
        }
        bump
    }

    #[test]
    fn flat_relief_leaves_day_unchanged() {
        // Relief uniforme = sphère déplacée = mêmes normales : ratio 1.
        let mut day = solid(720, 360, [200, 150, 100]);
        let before = day.clone();
        let bump = solid(720, 360, [128, 128, 128]);
        let sub = Subsolar { lat_deg: 10.0, lon_deg: -40.0 };
        bake_bump_shading(&mut day, None, &bump, &sub, 1.0);
        for (x, y, p) in day.enumerate_pixels() {
            let q = before.get_pixel(x, y);
            for c in 0..3 {
                let diff = (p.0[c] as i32 - q.0[c] as i32).abs();
                assert!(diff <= 1, "({x},{y}) canal {c} : {} vs {}", p.0[c], q.0[c]);
            }
        }
    }

    #[test]
    fn slope_tilting_away_from_sun_darkens_toward_sun_stays() {
        // Soleil à l'est (lon +45) ; texel échantillon à l'équateur,
        // lon ≈ -27,5° (x = 30 sur 72) : soleil bas mais plein jour.
        const W: u32 = 72;
        const H: u32 = 36;
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 45.0 };
        let night = solid(W, H, [40, 40, 40]);

        // Rampe montant vers l'est : la normale bascule vers l'ouest,
        // à l'opposé du soleil → assombrie.
        let mut day = solid(W, H, [200, 200, 200]);
        bake_bump_shading(&mut day, Some(&night), &ramp(W, H, 4.0), &sub, 10.0);
        let rising = day.get_pixel(30, 18).0[0];
        assert!(rising <= 195, "pente montant à l'est : {rising}");

        // Rampe descendant vers l'est : la normale bascule vers le
        // soleil → le ratio dépasse 1, borné à 1 : jour inchangé.
        let mut day = solid(W, H, [200, 200, 200]);
        bake_bump_shading(&mut day, Some(&night), &ramp(W, H, -4.0), &sub, 10.0);
        let falling = day.get_pixel(30, 18).0[0];
        assert!((falling as i32 - 200).abs() <= 1, "pente vers le soleil : {falling}");
    }

    #[test]
    fn never_below_night_endpoint_even_on_cliffs() {
        // Falaise : la pente la plus violente possible. L'ombrage étant
        // un facteur dans [0, 1] fondu vers le texel nuit, aucun texel ne
        // peut passer sous la carte nuit (40) ni au-dessus du jour (200).
        const W: u32 = 72;
        const H: u32 = 36;
        let mut bump = RgbaImage::new(W, H);
        for (x, _y, p) in bump.enumerate_pixels_mut() {
            let v = if x >= W / 2 { 255 } else { 0 };
            *p = Rgba([v, v, v, 255]);
        }
        let mut day = solid(W, H, [200, 200, 200]);
        let night = solid(W, H, [40, 40, 40]);
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 30.0 };
        bake_bump_shading(&mut day, Some(&night), &bump, &sub, 100.0);

        for (x, y, p) in day.enumerate_pixels() {
            for c in 0..3 {
                assert!(
                    (40..=200).contains(&p.0[c]),
                    "({x},{y}) canal {c} = {} hors [40, 200]",
                    p.0[c]
                );
            }
        }

        // Et les lignes polaires restent intactes (comme xplanet).
        assert_eq!(day.get_pixel(0, 0).0[0], 200);
        assert_eq!(day.get_pixel(0, H - 1).0[0], 200);
    }

    #[test]
    fn wraps_longitude_at_the_dateline() {
        // Crête fine sur la colonne 0 (date line) : les texels x=1 (voisin
        // ouest = colonne 0) et x=W-1 (voisin est = colonne 0, via le
        // bouclage) doivent être ombrés ; x=2, sans voisin élevé, non.
        const W: u32 = 72;
        const H: u32 = 36;
        let mut bump = RgbaImage::new(W, H);
        for (x, _y, p) in bump.enumerate_pixels_mut() {
            let v = if x == 0 { 255 } else { 0 };
            *p = Rgba([v, v, v, 255]);
        }
        let mut day = solid(W, H, [200, 200, 200]);
        let night = solid(W, H, [40, 40, 40]);
        // Soleil au-dessus de la crête (lon ≈ -175) : zone éclairée.
        let sub = Subsolar { lat_deg: 0.0, lon_deg: -175.0 };
        bake_bump_shading(&mut day, Some(&night), &bump, &sub, 30.0);

        let ridge = |x: u32| day.get_pixel(x, 18).0[0];
        assert!(ridge(1) < 200, "x=1 (voisin ouest = crête) : {}", ridge(1));
        assert!(ridge(W - 1) < 200, "x=W-1 (voisin est bouclé) : {}", ridge(W - 1));
        assert!((ridge(2) as i32 - 200).abs() <= 1, "x=2 inchangé : {}", ridge(2));
        assert!((ridge(3) as i32 - 200).abs() <= 1, "x=3 inchangé : {}", ridge(3));
    }

    #[test]
    fn contrast_survives_from_noon_to_the_terminator() {
        // Même pente échantillonnée près du midi solaire et près du
        // terminateur, à l'échelle xplanet par défaut. La pente est à
        // contre-jour aux deux points : le fondu vers la nuit doit
        // exister mais rester borné (le « +1 » du ratio amortit le
        // soleil rasant : pas d'effondrement au noir au terminateur).
        const W: u32 = 720;
        const H: u32 = 360;
        // Sinusoïde de période 120 texels : les texels x=219 et x=339
        // (espacés de 120) sont à phase identique, pente maximale.
        let mut bump = RgbaImage::new(W, H);
        for (x, _y, p) in bump.enumerate_pixels_mut() {
            let v = (128.0 + 120.0 * (2.0 * std::f64::consts::PI * x as f64 / 120.0).sin())
                .round() as u8;
            *p = Rgba([v, v, v, 255]);
        }
        let night = solid(W, H, [40, 40, 40]);
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let mut day = solid(W, H, [200, 200, 200]);
        bake_bump_shading(&mut day, Some(&night), &bump, &sub, 1.0);

        // Fraction fondu vers la nuit : 0 = jour intact, 1 = nuit.
        let fade = |x: u32| (200.0 - day.get_pixel(x, 180).0[0] as f64) / 160.0;
        let noon = fade(339); // lon ≈ -10°, soleil de midi
        let grazing = fade(219); // lon ≈ -70°, soleil rasant
        assert!(noon > 0.005, "assombrissement à midi trop faible : {noon}");
        assert!(noon < 0.10, "assombrissement à midi trop fort : {noon}");
        assert!(grazing > noon, "soleil rasant ({grazing}) < midi ({noon})");
        // Propriété clé : au terminateur, la pente ne plonge pas vers
        // la nuit — le fondu reste largement au-dessus de l'arrêt nuit.
        assert!(grazing < 0.35, "fondu au terminateur = {grazing}");
    }

    #[test]
    fn poles_are_the_map_extremes() {
        // Les coordonnées des texels couvrent bien -180..180 et -90..90.
        let w = 720;
        assert!((lon_of(w, 0) + 179.75).abs() < 0.01);
        assert!((lon_of(w, 719) - 179.75).abs() < 0.01);
    }
}
