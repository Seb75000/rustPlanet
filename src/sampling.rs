//! Échantillonnage bilinéaire des cartes équirectangulaires à (lat, lon).
//!
//! Conventions des cartes : bord gauche = -180°, bord droit = +180°,
//! haut = +90° (pôle Nord), comme les cartes « Blue Marble ».

use image::RgbaImage;

/// Coordonnées texel fractionnaires (x, y) pour un point géographique.
/// La longitude boucle horizontalement, la latitude est bornée.
pub fn texel_coords(img: &RgbaImage, lat_deg: f64, lon_deg: f64) -> (f64, f64) {
    // Carte équirectangulaire : bord gauche = -180°, bord droit = +180°.
    let x = (lon_deg + 180.0).rem_euclid(360.0) / 360.0 * img.width() as f64;
    let lat = lat_deg.clamp(-90.0, 90.0);
    let y = (90.0 - lat) / 180.0 * img.height() as f64;
    (x, y)
}

/// Échantillon bilinéaire : `[r, g, b, a]` en 0..=255.
pub fn bilinear_rgba(img: &RgbaImage, lat_deg: f64, lon_deg: f64) -> [f32; 4] {
    let (x, y) = texel_coords(img, lat_deg, lon_deg);
    let (w, h) = (img.width() as usize, img.height() as usize);

    let x0f = x.floor();
    let y0f = y.floor();
    let fx = (x - x0f) as f32;
    let fy = (y - y0f) as f32;

    let x0 = (x0f as usize) % w;
    let x1 = (x0 + 1) % w;
    let y0 = (y0f as usize).min(h - 1);
    let y1 = (y0 + 1).min(h - 1);

    let p00 = img.get_pixel(x0 as u32, y0 as u32).0;
    let p10 = img.get_pixel(x1 as u32, y0 as u32).0;
    let p01 = img.get_pixel(x0 as u32, y1 as u32).0;
    let p11 = img.get_pixel(x1 as u32, y1 as u32).0;

    let mut out = [0f32; 4];
    for c in 0..4 {
        let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
        let bottom = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
        out[c] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

/// Masque de spéculaire (0..1) : luminance × alpha — fonctionne que le
/// masque soit encodé en niveaux de gris (alpha plein) ou en alpha.
pub fn bilinear_spec_mask(img: &RgbaImage, lat_deg: f64, lon_deg: f64) -> f32 {
    let [r, g, b, a] = bilinear_rgba(img, lat_deg, lon_deg);
    let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
    luma * (a / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Carte où la couleur encode la position : r = longitude, g = latitude.
    fn position_map(w: u32, h: u32) -> RgbaImage {
        let mut img = RgbaImage::new(w, h);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([
                ((x as f64 + 0.5) / w as f64 * 255.0) as u8,
                ((y as f64 + 0.5) / h as f64 * 255.0) as u8,
                0,
                255,
            ]);
        }
        img
    }

    #[test]
    fn samples_known_points() {
        // Carte 360x180 : (lat 0, lon 0) tombe pile sur le texel (180, 90).
        let img = position_map(360, 180);
        let s = bilinear_rgba(&img, 0.0, 0.0);
        // r = (180.5/360)*255 tronqué en u8 = 127 ; g = (90.5/180)*255 = 128.
        assert!((s[0] - 127.0).abs() < 0.5, "r = {}", s[0]);
        assert!((s[1] - 128.0).abs() < 0.5, "g = {}", s[1]);
        assert_eq!(s[3], 255.0);
    }

    #[test]
    fn wraps_longitude() {
        let img = position_map(360, 180);
        let a = bilinear_rgba(&img, 10.0, -180.0);
        let b = bilinear_rgba(&img, 10.0, 180.0);
        assert_eq!(a, b);
        // -1° ≡ 359°
        let a = bilinear_rgba(&img, 0.0, -1.0);
        let b = bilinear_rgba(&img, 0.0, 359.0);
        assert_eq!(a, b);
    }

    #[test]
    fn clamps_poles() {
        let img = position_map(360, 180);
        let a = bilinear_rgba(&img, 90.0, 0.0);
        let b = bilinear_rgba(&img, 96.0, 0.0); // clampé à 90
        assert_eq!(a, b);
    }

    #[test]
    fn spec_mask_uses_luma_and_alpha() {
        let mut img = RgbaImage::new(4, 4);
        for p in img.pixels_mut() {
            *p = Rgba([255, 255, 255, 128]); // blanc, alpha 0.5
        }
        let m = bilinear_spec_mask(&img, 0.0, 0.0);
        assert!((m - 128.0 / 255.0).abs() < 0.01, "m = {m}");
    }
}
