//! Rendu : projection rectangulaire (équirectangulaire) avec terminateur.
//!
//! Les cartes fournies sont des projections équirectangulaires : bord gauche
//! = -180°, bord droit = +180°, haut = +90° (pôle Nord) — l'orientation des
//! cartes « Blue Marble » classiques.

use crate::sun::Subsolar;
use image::{Rgba, RgbaImage};

/// Paramètres du rendu.
#[derive(Debug, Clone, Copy)]
pub struct RenderConfig {
    pub width: u32,
    pub height: u32,
    /// Demi-largeur de la bande crépusculaire, en degrés d'élévation solaire
    /// (le crépuscule civil correspond à 6°).
    pub twilight_deg: f64,
}

/// Luminosité résiduelle de la face nuit quand aucune carte de nuit
/// n'est fournie (xplanet rend la face nuit quasi noire).
pub(crate) const NIGHT_FALLBACK_FACTOR: f32 = 0.06;

/// Luminosité des nuages sur la face nuit : quasi noirs — il leur reste
/// un soupçon de clair de Lune.
pub(crate) const NIGHT_CLOUD_BRIGHTNESS: f32 = 0.05;

/// Extinction des lumières de nuit (villes) par les nuages. Plus
/// agressive que la couverture seule : une couverture de 50 % éteint
/// déjà 75 % des lumières, 70 % en éteint 91 % — les villes sous les
/// nuages sont étouffées, pas simplement voilées.
pub(crate) fn cloud_night_extinction(coverage: f32) -> f32 {
    1.0 - (1.0 - coverage) * (1.0 - coverage)
}

/// Facteur jour/nuit pour un angle zénithal solaire donné.
/// `cos_zenith` vaut 1 au point subsolaire, 0 au terminateur, -1 à l'antipode.
/// Renvoie 1 en plein jour, 0 en pleine nuit, avec transition douce
/// (smoothstep) sur la bande crépusculaire.
pub fn day_night_factor(cos_zenith: f64, twilight_deg: f64) -> f32 {
    let band = twilight_deg.to_radians().sin();
    if band <= f64::EPSILON {
        // Bande nulle : transition franche au terminateur.
        return if cos_zenith > 0.0 { 1.0 } else { 0.0 };
    }
    let u = ((cos_zenith + band) / (2.0 * band)).clamp(0.0, 1.0);
    (u * u * (3.0 - 2.0 * u)) as f32
}

/// Rend la carte jour/nuit de sortie.
///
/// `day` : carte jour équirectangulaire (obligatoire) — le relief y est
/// déjà cuit (voir `bump::bake_bump_shading`).
/// `night` : carte nuit équirectangulaire (optionnelle) ; sans elle, la face
/// nuit est la carte jour assombrie.
/// `clouds` : carte de nuages équirectangulaire avec alpha = couverture
/// (optionnelle), superposée aux deux faces.
pub fn render_rectangular(
    day: &RgbaImage,
    night: Option<&RgbaImage>,
    clouds: Option<&RgbaImage>,
    cfg: &RenderConfig,
    sub: &Subsolar,
) -> RgbaImage {
    assert!(cfg.width > 0 && cfg.height > 0, "géométrie de sortie nulle");
    assert!((0.0..=90.0).contains(&cfg.twilight_deg), "crépuscule invalide");

    let mut day = image::imageops::resize(
        day,
        cfg.width,
        cfg.height,
        image::imageops::FilterType::Lanczos3,
    );
    let mut night = night.map(|n| {
        image::imageops::resize(n, cfg.width, cfg.height, image::imageops::FilterType::Lanczos3)
    });
    let clouds = clouds.map(|c| {
        image::imageops::resize(c, cfg.width, cfg.height, image::imageops::FilterType::Lanczos3)
    });

    // Superposition des nuages : blancs sur la face jour, sombres sur la
    // face nuit (ils occultent les lumières des villes).
    if let Some(cl) = &clouds {
        for (x, y, d) in day.enumerate_pixels_mut() {
            let c = cl.get_pixel(x, y);
            let a = c[3] as f32 / 255.0;
            *d = blend(c, d, a); // c couvre d selon a
        }
        if let Some(n) = night.as_mut() {
            for (x, y, nv) in n.enumerate_pixels_mut() {
                let c = cl.get_pixel(x, y);
                // Côté nuit : extinction renforcée des lumières.
                let a = cloud_night_extinction(c[3] as f32 / 255.0);
                let dim = Rgba([
                    (c[0] as f32 * NIGHT_CLOUD_BRIGHTNESS) as u8,
                    (c[1] as f32 * NIGHT_CLOUD_BRIGHTNESS) as u8,
                    (c[2] as f32 * NIGHT_CLOUD_BRIGHTNESS) as u8,
                    255,
                ]);
                *nv = blend(&dim, nv, a);
            }
        }
    }

    // Précalculs trigonométriques hors de la boucle pixels.
    let sub_lat = sub.lat_deg.to_radians();
    let (sin_sub_lat, cos_sub_lat) = (sub_lat.sin(), sub_lat.cos());
    let sub_lon = sub.lon_deg.to_radians();

    let lons: Vec<(f64, f64)> = (0..cfg.width)
        .map(|x| {
            let lon = -180.0 + 360.0 * (x as f64 + 0.5) / cfg.width as f64;
            let lon = lon.to_radians();
            (lon.sin(), lon.cos())
        })
        .collect();
    let lats: Vec<(f64, f64)> = (0..cfg.height)
        .map(|y| {
            let lat = 90.0 - 180.0 * (y as f64 + 0.5) / cfg.height as f64;
            let lat = lat.to_radians();
            (lat.sin(), lat.cos())
        })
        .collect();

    let mut out = RgbaImage::new(cfg.width, cfg.height);
    for y in 0..cfg.height {
        let (sin_lat, cos_lat) = lats[y as usize];
        for x in 0..cfg.width {
            let (sin_lon, cos_lon) = lons[x as usize];
            // cos(zénith) = sin(lat)sin(sub.lat) + cos(lat)cos(sub.lat)cos(lon - sub.lon)
            let cos_zenith =
                sin_lat * sin_sub_lat + cos_lat * cos_sub_lat * (cos_lon * sub_lon.cos() + sin_lon * sub_lon.sin());
            let t = day_night_factor(cos_zenith, cfg.twilight_deg);

            let d = day.get_pixel(x, y);
            *out.get_pixel_mut(x, y) = match &night {
                Some(n) => blend(d, n.get_pixel(x, y), t),
                None => {
                    let k = NIGHT_FALLBACK_FACTOR + (1.0 - NIGHT_FALLBACK_FACTOR) * t;
                    Rgba([
                        (d[0] as f32 * k) as u8,
                        (d[1] as f32 * k) as u8,
                        (d[2] as f32 * k) as u8,
                        255,
                    ])
                }
            };
        }
    }
    out
}

/// Mélange linéaire : `night` à t=0, `day` à t=1.
fn blend(day: &Rgba<u8>, night: &Rgba<u8>, t: f32) -> Rgba<u8> {
    let mix = |a: u8, b: u8| (b as f32 * t + a as f32 * (1.0 - t)).round() as u8;
    Rgba([
        mix(night[0], day[0]),
        mix(night[1], day[1]),
        mix(night[2], day[2]),
        255,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([rgb[0], rgb[1], rgb[2], 255]))
    }

    fn solid_alpha(w: u32, h: u32, rgb: [u8; 3], a: u8) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([rgb[0], rgb[1], rgb[2], a]))
    }

    #[test]
    fn factor_extremes() {
        assert_eq!(day_night_factor(1.0, 6.0), 1.0); // zénith
        assert_eq!(day_night_factor(-1.0, 6.0), 0.0); // antipode
        assert!((day_night_factor(0.0, 6.0) - 0.5).abs() < 1e-6); // terminateur
        assert_eq!(day_night_factor(1.0, 0.0), 1.0); // bande nulle
        assert_eq!(day_night_factor(-1.0, 0.0), 0.0);
    }

    #[test]
    fn night_cloud_extinction_is_superlinear() {
        // Bornes.
        assert_eq!(cloud_night_extinction(0.0), 0.0);
        assert_eq!(cloud_night_extinction(1.0), 1.0);
        // 50 % de couverture éteint 75 % des lumières.
        assert!((cloud_night_extinction(0.5) - 0.75).abs() < 1e-6);
        // Renforcée partout entre les deux bornes.
        for i in 1..10 {
            let cov = i as f32 / 10.0;
            assert!(
                cloud_night_extinction(cov) > cov,
                "couverture {cov} : extinction {} pas superlinéaire",
                cloud_night_extinction(cov)
            );
        }
    }

    // Grille 7x3 : le pixel (3, 1) est exactement à (lat 0°, lon 0°).
    const W: u32 = 7;
    const H: u32 = 3;
    const SUB: Subsolar = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };

    #[test]
    fn renders_day_at_subsolar_night_at_antipode() {
        let day = solid(W, H, [255, 0, 0]);
        let night = solid(W, H, [0, 0, 255]);
        let cfg = RenderConfig { width: W, height: H, twilight_deg: 6.0 };
        let img = render_rectangular(&day, Some(&night), None, &cfg, &SUB);

        // Pixel subsolaire (3,1) : plein jour.
        assert_eq!(img.get_pixel(3, 1), &Rgba([255, 0, 0, 255]));
        // Coin (0,0) : lat 60°N, lon -157,5° → profonde nuit.
        assert_eq!(img.get_pixel(0, 0), &Rgba([0, 0, 255, 255]));
        // L'antipode (0°, 180°) tombe entre les colonnes 3 et 6...
        // le pixel (6,1) (lon +154°) est aussi en pleine nuit.
        assert_eq!(img.get_pixel(6, 1), &Rgba([0, 0, 255, 255]));
    }

    #[test]
    fn darkens_day_map_without_night_map() {
        let day = solid(W, H, [255, 0, 0]);
        let cfg = RenderConfig { width: W, height: H, twilight_deg: 6.0 };
        let img = render_rectangular(&day, None, None, &cfg, &SUB);

        let expected = (255.0 * NIGHT_FALLBACK_FACTOR) as u8;
        assert_eq!(img.get_pixel(0, 0), &Rgba([expected, 0, 0, 255]));
        assert_eq!(img.get_pixel(3, 1), &Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn composites_clouds_on_day_and_night() {
        let day = solid(W, H, [255, 0, 0]);
        let night = solid(W, H, [0, 0, 255]);
        let clouds = solid_alpha(W, H, [255, 255, 255], 128); // a ≈ 0,5
        let cfg = RenderConfig { width: W, height: H, twilight_deg: 6.0 };
        let img = render_rectangular(&day, Some(&night), Some(&clouds), &cfg, &SUB);

        // Face jour : 0,5 rouge + 0,5 blanc.
        assert_eq!(img.get_pixel(3, 1), &Rgba([255, 128, 128, 255]));
        // Face nuit : extinction renforcée (0,5 de couverture éteint
        // 0,75 des lumières) vers un nuage quasi noir.
        let dim = (255.0 * NIGHT_CLOUD_BRIGHTNESS) as u8;
        let a = cloud_night_extinction(128.0 / 255.0);
        let e = |n: u8| ((1.0 - a) * n as f32 + a * dim as f32).round() as u8;
        assert_eq!(img.get_pixel(0, 0), &Rgba([e(0), e(0), e(255), 255]));
    }
}
