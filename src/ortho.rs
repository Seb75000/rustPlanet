//! Projection orthographique : le globe vu de l'infini.
//!
//! Chaque pixel du disque est reprojecté sur la sphère (z = √(1-x²-y²)),
//! puis orienté vers (latitude, longitude) par la rotation de vue. Le
//! rendu se fait par pixel sur CPU, comme xplanet — aucun moteur 3D.

use crate::render::{
    cloud_night_extinction, day_night_factor, NIGHT_CLOUD_BRIGHTNESS, NIGHT_FALLBACK_FACTOR,
};
use crate::sampling::{bilinear_rgba, bilinear_spec_mask};
use crate::stars::star_field;
use crate::sun::Subsolar;
use image::{Rgba, RgbaImage};

// ---------------------------------------------------------------------------
// Petites opérations vectorielles 3D.

type Vec3 = [f64; 3];

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn vsub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: Vec3, k: f64) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn normalize(a: Vec3) -> Vec3 {
    let n = dot(a, a).sqrt();
    if n < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        scale(a, 1.0 / n)
    }
}

/// Vecteur unitaire du point de surface (lat, lon).
/// Repère géographique : x = (0°, 0°), z = pôle Nord, y = est.
pub fn geo_vector(lat_deg: f64, lon_deg: f64) -> Vec3 {
    let (la, lo) = (lat_deg.to_radians(), lon_deg.to_radians());
    [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
}

/// Tangente locale vers l'est au méridien `lon`.
fn east_vector(lon_deg: f64) -> Vec3 {
    let lo = lon_deg.to_radians();
    [-lo.sin(), lo.cos(), 0.0]
}

// ---------------------------------------------------------------------------
// Vue.

/// Paramètres de la vue orthographique.
#[derive(Debug, Clone, Copy)]
pub struct OrthoView {
    /// Latitude du point sous-observateur (le centre du disque).
    pub lat_deg: f64,
    /// Longitude du point sous-observateur.
    pub lon_deg: f64,
    /// Rotation de la vue en degrés, sens antihoraire (`-rotate` de xplanet).
    pub rotate_deg: f64,
    /// Rayon apparent du globe, en fraction de la hauteur de sortie (0..1).
    pub radius_frac: f64,
}

/// Fond derrière le globe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    Black,
    Transparent,
}

/// Réglages du rendu orthographique.
pub struct OrthoConfig {
    pub view: OrthoView,
    pub background: Background,
    /// Demi-largeur du crépusculaire en degrés d'élévation solaire.
    /// Le relief, cuit dans la carte jour, s'y dissout avec le reste.
    pub twilight_deg: f64,
    /// Intensité du reflet spéculaire.
    pub spec_strength: f64,
    /// Rugosité du spéculaire : plus grand = tache plus serrée.
    pub spec_power: f64,
    /// Densité d'étoiles du fond (fraction de pixels ; 0 = aucune).
    pub star_freq: f64,
    /// Intensité de la teinte de l'aube/crépuscule (0 = aucune,
    /// 1 = réglage par défaut).
    pub dawn_strength: f64,
}

/// Cartes échantillonnées par le rendu orthographique.
pub struct OrthoMaps<'a> {
    pub day: &'a RgbaImage,
    pub night: Option<&'a RgbaImage>,
    pub clouds: Option<&'a RgbaImage>,
    pub spec: Option<&'a RgbaImage>,
}

/// Base de la caméra : (droite écran, haut écran, vers l'observateur).
/// Repère main droite : droite × haut = vers l'observateur.
fn view_basis(view: &OrthoView) -> (Vec3, Vec3, Vec3) {
    let toward = geo_vector(view.lat_deg, view.lon_deg);

    // « Haut écran » : le nord géographique projeté sur le plan ⊥ à la
    // ligne de visée ; en vue polaire, l'est du méridien observé.
    let north = [0.0, 0.0, 1.0];
    let mut up = vsub(north, scale(toward, dot(north, toward)));
    if dot(up, up) < 1e-9 {
        up = east_vector(view.lon_deg);
    }
    up = normalize(up);

    let right = cross(up, toward);

    // Roulis (degrés, antihoraire vu de l'écran).
    // Signe négatif : tourner la base dans un sens fait tourner l'image
    // dans l'autre.
    let a = -view.rotate_deg.to_radians();
    let right = add(scale(right, a.cos()), scale(up, a.sin()));
    let up = vsub(scale(up, a.cos()), scale(cross(up, toward), a.sin()));

    (right, up, toward)
}

/// Couleur d'un point de surface `p` (vecteur unitaire) : terminateur,
/// nuages, spéculaire. Le relief est déjà cuit dans la carte jour
/// (voir `bump::bake_bump_shading`) : il traverse le terminateur avec
/// le même fondu que le reste de la texture. `half` est le demi-vecteur
/// de Blinn-Phong (Soleil + direction vers l'observateur), qui dépend
/// de la projection.
#[allow(clippy::too_many_arguments)]
fn shade_surface(
    maps: &OrthoMaps,
    twilight_deg: f64,
    spec_strength: f64,
    spec_power: f64,
    dawn_strength: f64,
    sun: Vec3,
    half: Vec3,
    p: Vec3,
    limb_cos: f64,
) -> [u8; 3] {
    let lat = p[2].asin().to_degrees();
    let lon = p[1].atan2(p[0]).to_degrees();

    // Fondu jour/nuit sur la bande crépusculaire.
    let cos_sun = dot(p, sun);
    let t = day_night_factor(cos_sun, twilight_deg);

    // Couleurs jour / nuit échantillonnées.
    let d = bilinear_rgba(maps.day, lat, lon);
    let n = match maps.night {
        Some(night) => bilinear_rgba(night, lat, lon),
        None => [d[0] * NIGHT_FALLBACK_FACTOR, d[1] * NIGHT_FALLBACK_FACTOR, d[2] * NIGHT_FALLBACK_FACTOR, 255.0],
    };

    // Nuages : blancs le jour, quasi noirs la nuit — avec extinction
    // renforcée des lumières des villes.
    let mut cloud_cover = 0.0f32;
    let (d, n) = match maps.clouds {
        Some(cl) => {
            let c = bilinear_rgba(cl, lat, lon);
            let a = c[3] / 255.0;
            cloud_cover = a;
            let d = [
                d[0] * (1.0 - a) + c[0] * a,
                d[1] * (1.0 - a) + c[1] * a,
                d[2] * (1.0 - a) + c[2] * a,
                255.0,
            ];
            let nc = [
                c[0] * NIGHT_CLOUD_BRIGHTNESS,
                c[1] * NIGHT_CLOUD_BRIGHTNESS,
                c[2] * NIGHT_CLOUD_BRIGHTNESS,
            ];
            let a_n = cloud_night_extinction(a);
            let n = [
                n[0] * (1.0 - a_n) + nc[0] * a_n,
                n[1] * (1.0 - a_n) + nc[1] * a_n,
                n[2] * (1.0 - a_n) + nc[2] * a_n,
                255.0,
            ];
            (d, n)
        }
        None => (d, n),
    };

    // Teinte de l'aube : extinction selon l'épaisseur d'air traversée.
    // Atténuation par canal [R, V, B] : plus grand = canal plus absorbé.
    const DAWN_TAU: [f32; 3] = [0.012, 0.050, 0.055]; // doré
    // Hauteur du Soleil (sinus), adoucie pour rester positive sous l'horizon.
    let h = cos_sun as f32;
    let h = 0.5 * (h + (h * h + 0.0016).sqrt());
    let air_mass = (1.0 / (h + 0.04) - 1.0).max(0.0);
    let dawn = dawn_strength as f32;
    let mut d = d;
    for c in 0..3 {
        d[c] *= (-DAWN_TAU[c] * dawn * air_mass).exp();
    }

    let mut rgb = [
        n[0] * (1.0 - t) + d[0] * t,
        n[1] * (1.0 - t) + d[1] * t,
        n[2] * (1.0 - t) + d[2] * t,
    ];

    // Spéculaire (Blinn-Phong), face jour seulement.
    if let Some(spec) = maps.spec {
        if spec_strength > 0.0 {
            let mask = bilinear_spec_mask(spec, lat, lon);
            let s = (dot(p, half).max(0.0).powf(spec_power)
                * spec_strength
                * mask as f64
                * t as f64) as f32
                * (1.0 - cloud_cover); // les nuages masquent le reflet
            for c in rgb.iter_mut() {
                *c += (255.0 - *c) * s;
            }
        }
    }

    // Assombrissement au limbe (photoFunction de xplanet : racine carrée).
    let darkening = limb_cos.max(0.0).sqrt() as f32;
    for c in rgb.iter_mut() {
        *c *= darkening;
    }

    [
        rgb[0].round().clamp(0.0, 255.0) as u8,
        rgb[1].round().clamp(0.0, 255.0) as u8,
        rgb[2].round().clamp(0.0, 255.0) as u8,
    ]
}

/// Pixel de fond : noir/transparent, ou étoile du champ si une s'y
/// trouve. Sur fond noir, l'alpha est forcé à 255 ; sur fond
/// transparent, seules les étoiles sont opaques.
fn background_pixel(bg: Background, stars: &RgbaImage, x: u32, y: u32) -> Rgba<u8> {
    let p = stars.get_pixel(x, y);
    match bg {
        Background::Black => Rgba([p[0], p[1], p[2], 255]),
        Background::Transparent => *p,
    }
}

/// Compose la surface sur le fond selon la fraction de pixel couverte
/// (anticrénelage du limbe), en alpha non prémultiplié.
fn over(rgb: [u8; 3], coverage: f64, bg: Rgba<u8>) -> Rgba<u8> {
    let bg_a = bg[3] as f64 / 255.0 * (1.0 - coverage);
    let a = coverage + bg_a;
    if a <= 0.0 {
        return bg;
    }
    let mix = |c: usize| ((rgb[c] as f64 * coverage + bg[c] as f64 * bg_a) / a).round() as u8;
    Rgba([mix(0), mix(1), mix(2), (a * 255.0).round() as u8])
}

/// Calcule chaque pixel avec `pixel(x, y)`, les lignes étant réparties
/// à tour de rôle entre les cœurs disponibles.
fn render_rows<F>(width: u32, height: u32, pixel: F) -> RgbaImage
where
    F: Fn(u32, u32) -> Rgba<u8> + Sync,
{
    let mut out = RgbaImage::new(width, height);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let buf: &mut [u8] = &mut out;
    let mut lots: Vec<Vec<(u32, &mut [u8])>> = (0..threads).map(|_| Vec::new()).collect();
    for (y, row) in buf.chunks_exact_mut(width as usize * 4).enumerate() {
        lots[y % threads].push((y as u32, row));
    }
    std::thread::scope(|s| {
        let pixel = &pixel;
        for lot in lots {
            s.spawn(move || {
                for (y, row) in lot {
                    for (x, p) in row.chunks_exact_mut(4).enumerate() {
                        p.copy_from_slice(&pixel(x as u32, y).0);
                    }
                }
            });
        }
    });
    out
}

/// Rend le globe en projection orthographique.
pub fn render_orthographic(
    maps: &OrthoMaps,
    cfg: &OrthoConfig,
    sub: &Subsolar,
    width: u32,
    height: u32,
) -> RgbaImage {
    assert!(width > 0 && height > 0, "géométrie de sortie nulle");
    assert!((0.0..=1.0).contains(&cfg.view.radius_frac), "rayon invalide");

    let (right, up, toward) = view_basis(&cfg.view);
    let sun = geo_vector(sub.lat_deg, sub.lon_deg);
    // En orthographique, l'observateur est à l'infini : le vecteur vers
    // l'observateur est constant, donc le demi-vecteur de Blinn-Phong aussi.
    let half = normalize(add(sun, toward));

    let radius_px = cfg.view.radius_frac * height as f64;
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    // Champ d'étoiles du fond (vide si star_freq = 0).
    let stars = star_field(width, height, cfg.star_freq);

    render_rows(width, height, |px, py| {
        let mut u = (px as f64 + 0.5 - cx) / radius_px;
        let mut v = (cy - (py as f64 + 0.5)) / radius_px;
        let r = (u * u + v * v).sqrt();
        // Fraction du pixel couverte par le disque.
        let coverage = ((1.0 - r) * radius_px + 0.5).clamp(0.0, 1.0);
        let bg = background_pixel(cfg.background, &stars, px, py);
        if coverage <= 0.0 {
            return bg;
        }
        // Pixel de bord dont le centre est hors disque : ramené au limbe.
        if r > 1.0 {
            u /= r;
            v /= r;
        }
        let z = (1.0 - u * u - v * v).max(0.0).sqrt();
        // Point de surface en coordonnées géographiques.
        let p = add(add(scale(right, u), scale(up, v)), scale(toward, z));
        let rgb = shade_surface(
            maps,
            cfg.twilight_deg,
            cfg.spec_strength,
            cfg.spec_power,
            cfg.dawn_strength,
            sun,
            half,
            p,
            z,
        );
        over(rgb, coverage, bg)
    })
}


/// Paramètres de la vue « visée » : caméra à position finie, axe de visée
/// sur un point cible — le modèle `-origin`/`-target` de xplanet.
#[derive(Debug, Clone, Copy)]
pub struct AimedView {
    /// Latitude du point au-dessus duquel la caméra se trouve.
    pub cam_lat_deg: f64,
    /// Longitude de la caméra.
    pub cam_lon_deg: f64,
    /// Altitude de la caméra, en rayons planétaires au-dessus de la surface.
    pub cam_altitude: f64,
    /// Latitude du point visé (centre de l'image).
    pub target_lat_deg: f64,
    /// Longitude du point visé.
    pub target_lon_deg: f64,
}

/// Réglages du rendu en visée perspective.
pub struct AimedConfig {
    pub view: AimedView,
    /// Champ de vision horizontal, en degrés.
    pub fov_deg: f64,
    pub background: Background,
    pub twilight_deg: f64,
    pub spec_strength: f64,
    pub spec_power: f64,
    /// Densité d'étoiles du fond (fraction de pixels ; 0 = aucune).
    pub star_freq: f64,
    /// Intensité de la teinte de l'aube/crépuscule (0 = aucune,
    /// 1 = réglage par défaut).
    pub dawn_strength: f64,
}

/// Rend le globe vu depuis une caméra à position finie visant un point
/// de la surface (projection perspective, lancer de rayons par pixel).
pub fn render_aimed(
    maps: &OrthoMaps,
    cfg: &AimedConfig,
    sub: &Subsolar,
    width: u32,
    height: u32,
) -> RgbaImage {
    assert!(width > 0 && height > 0, "géométrie de sortie nulle");
    assert!(cfg.view.cam_altitude > 0.0, "altitude invalide");
    assert!((1.0..=175.0).contains(&cfg.fov_deg), "fov invalide");

    // Position de la caméra (rayons planétaires).
    let cam = scale(
        geo_vector(cfg.view.cam_lat_deg, cfg.view.cam_lon_deg),
        1.0 + cfg.view.cam_altitude,
    );
    let target = geo_vector(cfg.view.target_lat_deg, cfg.view.target_lon_deg);
    let forward = normalize(vsub(target, cam));

    // Base écran : nord autant que possible vers le haut.
    let north = [0.0, 0.0, 1.0];
    let mut up_hint = vsub(north, scale(forward, dot(north, forward)));
    if dot(up_hint, up_hint) < 1e-9 {
        up_hint = east_vector(cfg.view.cam_lon_deg);
    }
    let right = normalize(cross(forward, up_hint));
    let up = cross(right, forward);

    let sun = geo_vector(sub.lat_deg, sub.lon_deg);
    let tan_half_x = (cfg.fov_deg / 2.0).to_radians().tan();
    let tan_half_y = tan_half_x * height as f64 / width as f64;

    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    // Champ d'étoiles du fond (vide si star_freq = 0).
    let stars = star_field(width, height, cfg.star_freq);

    // Disque apparent : direction du centre et rayon angulaire.
    let to_center = normalize(scale(cam, -1.0));
    let limb_angle = (1.0 / (1.0 + cfg.view.cam_altitude)).asin();
    let pixel_tan = 2.0 * tan_half_x / width as f64;

    render_rows(width, height, |px, py| {
        let nx = (px as f64 + 0.5 - cx) / (width as f64 / 2.0);
        let ny = (cy - (py as f64 + 0.5)) / (height as f64 / 2.0);
        let (sx, sy) = (nx * tan_half_x, ny * tan_half_y);
        let dir = normalize(add(add(forward, scale(right, sx)), scale(up, sy)));
        let bg = background_pixel(cfg.background, &stars, px, py);

        // Couverture du pixel, d'après son écart angulaire au limbe.
        let angle = dot(dir, to_center).clamp(-1.0, 1.0).acos();
        let pixel_angle = pixel_tan / (1.0 + sx * sx + sy * sy);
        let coverage = ((limb_angle - angle) / pixel_angle + 0.5).clamp(0.0, 1.0);

        // Intersection rayon/sphère : |cam + t·dir|² = 1.
        let b = dot(cam, dir);
        // b >= 0 : le rayon s'éloigne de la planète (elle est derrière).
        if coverage <= 0.0 || b >= 0.0 {
            return bg;
        }
        let disc = b * b - (dot(cam, cam) - 1.0);
        // disc < 0 sur un pixel de bord : point le plus proche du limbe.
        let t = -b - disc.max(0.0).sqrt();
        let p = normalize(add(cam, scale(dir, t)));

        // Le vecteur vers l'observateur varie d'un pixel à l'autre :
        // le demi-vecteur de Blinn-Phong doit être recalculé.
        let half = normalize(add(sun, scale(dir, -1.0)));
        let rgb = shade_surface(
            maps,
            cfg.twilight_deg,
            cfg.spec_strength,
            cfg.spec_power,
            cfg.dawn_strength,
            sun,
            half,
            p,
            -dot(p, to_center),
        );
        over(rgb, coverage, bg)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([rgb[0], rgb[1], rgb[2], 255]))
    }

    /// Carte où (r, g) encodent (longitude, latitude) normalisées.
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

    /// Décode la latitude/longitude réellement rendues à un pixel.
    fn decode(img: &RgbaImage, x: u32, y: u32) -> (f64, f64) {
        let p = img.get_pixel(x, y);
        let lon = p.0[0] as f64 / 255.0 * 360.0 - 180.0;
        let lat = 90.0 - p.0[1] as f64 / 255.0 * 180.0;
        (lat, lon)
    }

    const W: u32 = 101;
    const H: u32 = 101;

    fn cfg(view: OrthoView) -> OrthoConfig {
        OrthoConfig {
            view,
            background: Background::Black,
            twilight_deg: 6.0,
            spec_strength: 0.0,
            spec_power: 64.0,
            star_freq: 0.0,
            dawn_strength: 1.0,
        }
    }

    fn maps<'a>(day: &'a RgbaImage) -> OrthoMaps<'a> {
        OrthoMaps { day, night: None, clouds: None, spec: None }
    }

    #[test]
    fn rotate_is_counterclockwise() {
        let day = position_map(720, 360);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 90.0, radius_frac: 1.0 };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let img = render_orthographic(&maps(&day), &cfg(view), &sub, W, H);
        let (lat_left, _) = decode(&img, 40, 50);
        assert!(lat_left > 1.0, "le nord doit passer à gauche, lat = {lat_left}");
    }

    #[test]
    fn opaque_clouds_hide_the_glint() {
        let day = solid(64, 32, [20, 40, 80]);
        let clouds = solid(64, 32, [180, 180, 180]);
        let spec = solid(64, 32, [255, 255, 255]);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 0.0, radius_frac: 0.45 };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let m = OrthoMaps { day: &day, night: None, clouds: Some(&clouds), spec: Some(&spec) };
        let c = OrthoConfig { spec_strength: 1.0, ..cfg(view) };
        let img = render_orthographic(&m, &c, &sub, W, H);
        assert_eq!(img.get_pixel(50, 50), &Rgba([180, 180, 180, 255]));
    }

    #[test]
    fn nothing_is_drawn_behind_the_camera() {
        let day = solid(64, 32, [200, 200, 200]);
        let view = AimedView {
            cam_lat_deg: 0.0,
            cam_lon_deg: 0.0,
            cam_altitude: 0.01,
            target_lat_deg: 0.0,
            target_lon_deg: 60.0,
        };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let mut c = aimed_cfg(view, 170.0);
        c.background = Background::Transparent;
        let img = render_aimed(&maps(&day), &c, &sub, W, H);
        // Bord opposé à la planète : rayon qui s'en éloigne.
        assert_eq!(img.get_pixel(100, 50).0[3], 0);
    }

    #[test]
    fn center_is_subobserver_point() {
        let day = position_map(720, 360);
        let view = OrthoView { lat_deg: 20.0, lon_deg: -30.0, rotate_deg: 0.0, radius_frac: 1.0 };
        let sub = Subsolar { lat_deg: 20.0, lon_deg: -30.0 }; // plein jour
        let img = render_orthographic(&maps(&day), &cfg(view), &sub, W, H);
        let (lat, lon) = decode(&img, 50, 50);
        assert!((lat - 20.0).abs() < 1.5, "lat centrale = {lat}");
        assert!((lon - (-30.0)).abs() < 1.5, "lon centrale = {lon}");
    }

    #[test]
    fn north_is_up_east_is_right() {
        let day = position_map(720, 360);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 0.0, radius_frac: 1.0 };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let img = render_orthographic(&maps(&day), &cfg(view), &sub, W, H);

        let (lat_up, _) = decode(&img, 50, 40);
        assert!(lat_up > 1.0, "au-dessus du centre, lat = {lat_up}");
        let (_, lon_right) = decode(&img, 60, 50);
        assert!(lon_right > 1.0, "à droite du centre, lon = {lon_right}");
    }

    #[test]
    fn roll_180_flips_the_view() {
        let day = position_map(720, 360);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 180.0, radius_frac: 1.0 };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let img = render_orthographic(&maps(&day), &cfg(view), &sub, W, H);

        let (lat_down, _) = decode(&img, 50, 40);
        assert!(lat_down < -1.0, "en haut de l'image, lat = {lat_down}");
    }

    #[test]
    fn background_outside_disk() {
        let day = solid(64, 32, [10, 20, 30]);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 0.0, radius_frac: 0.5 };

        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let mut c = cfg(view);
        c.background = Background::Black;
        let img = render_orthographic(&maps(&day), &c, &sub, W, H);
        assert_eq!(img.get_pixel(0, 0), &Rgba([0, 0, 0, 255]));

        c.background = Background::Transparent;
        let img = render_orthographic(&maps(&day), &c, &sub, W, H);
        assert_eq!(img.get_pixel(0, 0), &Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn terminator_separates_day_and_night() {
        let day = solid(64, 32, [200, 200, 100]);
        let night = solid(64, 32, [0, 0, 40]);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 0.0, radius_frac: 1.0 };
        let m = OrthoMaps { day: &day, night: Some(&night), clouds: None, spec: None };

        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let img = render_orthographic(&m, &cfg(view), &sub, W, H);
        assert_eq!(img.get_pixel(50, 50), &Rgba([200, 200, 100, 255]));

        let sub = Subsolar { lat_deg: 0.0, lon_deg: 180.0 };
        let img = render_orthographic(&m, &cfg(view), &sub, W, H);
        assert_eq!(img.get_pixel(50, 50), &Rgba([0, 0, 40, 255]));
    }

    #[test]
    fn stars_fill_the_background_not_the_globe() {
        // Fond transparent, rayon 45 % : les étoiles n'apparaissent que
        // hors du disque ; le disque garde la couleur de la carte.
        let day = solid(64, 32, [80, 120, 200]);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 0.0, radius_frac: 0.45 };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };

        let mut c = cfg(view);
        c.background = Background::Transparent;
        c.star_freq = 0.5; // 50 % des pixels : le coin est presque sûr d'être étoilé.
        let img = render_orthographic(&maps(&day), &c, &sub, W, H);

        // Le centre du disque : couleur de la carte, pas une étoile.
        assert_eq!(img.get_pixel(50, 50), &Rgba([80, 120, 200, 255]));
        // Hors du disque (coin) : étoiles opaques grises et fond transparent.
        let mut stars = 0;
        let mut transparent = 0;
        for (x, y, p) in img.enumerate_pixels() {
            let u = (x as f64 + 0.5 - 50.5) / (0.45 * W as f64);
            let v = (50.5 - (y as f64 + 0.5)) / (0.45 * H as f64);
            // Le liseré anticrénelé (un demi-pixel) est exclu.
            if (u * u + v * v).sqrt() >= 1.0 + 0.5 / (0.45 * W as f64) {
                if p[3] == 255 {
                    stars += 1;
                    assert_eq!((p[0], p[1]), (p[2], p[2]), "étoile non grise en ({x},{y})");
                } else if *p == Rgba([0, 0, 0, 0]) {
                    transparent += 1;
                } else {
                    panic!("pixel de fond inattendu en ({x},{y}) : {p:?}");
                }
            }
        }
        assert!(stars > 100, "seulement {stars} étoiles hors du disque");
        assert!(transparent > 0);
    }

    #[test]
    fn dawn_tint_goldens_low_sun_and_zero_disables_it() {
        // Soleil rasant : le centre de la vue voit le terminateur.
        // Avec --dawn, la lumière y traverse ~15 masses d'air : le bleu
        // et le vert sont absorbés, la couleur vire au doré ; sans
        // teinte (dawn = 0), la carte jour ressort brute.
        let day = solid(64, 32, [200, 200, 200]);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 0.0, radius_frac: 1.0 };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 90.0 };

        let mut c = cfg(view);
        c.dawn_strength = 0.0;
        let plain = render_orthographic(&maps(&day), &c, &sub, W, H);
        let tinted = render_orthographic(&maps(&day), &cfg(view), &sub, W, H);

        let (p, t) = (plain.get_pixel(50, 50).0, tinted.get_pixel(50, 50).0);
        assert!(t[2] < p[2] - 20, "bleu attendu fortement absorbe : {t:?} vs {p:?}");
        assert!(t[1] < p[1] - 10, "vert attendu absorbe : {t:?} vs {p:?}");
        // La teinte rechauffe : rapport R/B plus eleve qu'a la carte nue.
        assert!(
            t[0] as f32 / t[2] as f32 > p[0] as f32 / p[2] as f32,
            "attendu plus dore, {t:?} vs {p:?}"
        );
        // Sans teinte, la carte jour sort exactement melangee par le
        // terminateur : t = 0.5 entre jour 200 et nuit (fallback 6 %).
        let attendu = 200.0 * 0.5 + 200.0 * 0.06 * 0.5;
        assert!((p[0] as f32 - attendu as f32).abs() < 1.5, "sans teinte : {p:?}");
    }

    #[test]
    fn specular_glare_at_center() {
        let day = solid(64, 32, [50, 50, 50]);
        let spec = solid(64, 32, [255, 255, 255]);
        let view = OrthoView { lat_deg: 0.0, lon_deg: 0.0, rotate_deg: 0.0, radius_frac: 1.0 };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };

        let m = OrthoMaps { day: &day, night: None, clouds: None, spec: Some(&spec) };
        let c = OrthoConfig { spec_strength: 1.0, spec_power: 64.0, ..cfg(view) };

        let img = render_orthographic(&m, &c, &sub, W, H);
        let center = img.get_pixel(50, 50).0[0] as i32;
        let edge = img.get_pixel(80, 50).0[0] as i32;
        assert!(center > 200, "centre = {center}");
        assert!(edge < center - 40, "bord = {edge}");
    }

    fn aimed_cfg(view: AimedView, fov_deg: f64) -> AimedConfig {
        AimedConfig {
            view,
            fov_deg,
            background: Background::Black,
            twilight_deg: 6.0,
            spec_strength: 0.0,
            spec_power: 64.0,
            star_freq: 0.0,
            dawn_strength: 1.0,
        }
    }

    #[test]
    fn aim_puts_target_at_frame_center() {
        // Caméra au-dessus de l'équateur (lon 30°), visant (20°, 30°).
        let day = position_map(720, 360);
        let view = AimedView {
            cam_lat_deg: 0.0,
            cam_lon_deg: 30.0,
            cam_altitude: 2.5,
            target_lat_deg: 20.0,
            target_lon_deg: 30.0,
        };
        let sub = Subsolar { lat_deg: 20.0, lon_deg: 30.0 }; // plein jour sur la cible
        let img = render_aimed(
            &maps(&day),
            &aimed_cfg(view, 45.0),
            &sub,
            W,
            H,
        );
        // La cible est à 20° du point sous-caméra : annuler
        // l'assombrissement au limbe avant de décoder les couleurs.
        let k = 20f64.to_radians().cos().sqrt();
        let mut clair = img.clone();
        for c in clair.iter_mut() {
            *c = (*c as f64 / k).round().min(255.0) as u8;
        }
        let (lat, lon) = decode(&clair, 50, 50);
        assert!((lat - 20.0).abs() < 1.5, "lat visée = {lat}");
        assert!((lon - 30.0).abs() < 1.5, "lon visée = {lon}");
    }

    #[test]
    fn aim_horizon_and_background() {
        // Caméra à la verticale de (0,0), altitude 1 rayon, fov 90° :
        // rayon apparent du globe = asin(1/2) = 30°, demi-fov 45°.
        // Le limbe est à ndc = tan(30°)/tan(45°) ≈ 0,577.
        let day = solid(64, 32, [80, 120, 200]);
        let view = AimedView {
            cam_lat_deg: 0.0,
            cam_lon_deg: 0.0,
            cam_altitude: 1.0,
            target_lat_deg: 0.0,
            target_lon_deg: 0.0,
        };
        let sub = Subsolar { lat_deg: 0.0, lon_deg: 0.0 };
        let mut c = aimed_cfg(view, 90.0);
        c.background = Background::Transparent;
        let img = render_aimed(&maps(&day), &c, &sub, W, H);

        // Le pixel central est de la surface (et plein jour).
        assert_eq!(img.get_pixel(50, 50), &Rgba([80, 120, 200, 255]));
        // Un pixel près du bord horizontal (ndc ≈ 0,79 > 0,577) : fond.
        assert_eq!(img.get_pixel(90, 50), &Rgba([0, 0, 0, 0]));
    }
}