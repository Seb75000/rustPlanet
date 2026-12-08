//! rustPlanet — clone Rust de Xplanet : rendu de planètes jour/nuit.

mod bump;
mod ortho;
mod render;
mod sampling;
mod stars;
mod sun;

use chrono::{DateTime, TimeZone, Utc};
use clap::Parser;
use ortho::{
    render_aimed, render_orthographic, AimedConfig, AimedView, OrthoConfig, OrthoMaps, OrthoView,
};
use render::{render_rectangular, RenderConfig};
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;
use sun::{julian_day, subsolar_point};

#[derive(clap::ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
enum Projection {
    /// Carte du monde complète (équirectangulaire).
    Rectangular,
    /// Globe vu de l'infini, réglable en latitude/longitude/rotation.
    Orthographic,
    /// Vue perspective depuis une caméra à position finie visant un point
    /// (modèle -origin/-target de xplanet).
    Aimed,
}

#[derive(clap::ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
enum BackgroundArg {
    /// Fond noir.
    Black,
    /// Fond transparent (PNG).
    Transparent,
}

/// Rend une carte de planète éclairée (projection rectangulaire) avec
/// terminateur jour/nuit.
#[derive(Parser)]
#[command(name = "rustplanet", version, about, long_about = None)]
struct Args {
    /// Carte jour équirectangulaire (p. ex. earth.jpg).
    #[arg(long = "map", value_name = "FILE")]
    day_map: PathBuf,

    /// Carte nuit équirectangulaire (p. ex. earth_night.jpg).
    #[arg(long = "night-map", value_name = "FILE")]
    night_map: Option<PathBuf>,

    /// Carte de nuages équirectangulaire : soit un PNG RGBA (canal
    /// alpha = couverture), soit une URL http/https — les JPEG météo
    /// en niveaux de gris conviennent (blanc = ciel couvert).
    #[arg(long = "cloud-map", value_name = "FILE|URL")]
    cloud_map: Option<PathBuf>,

    /// Projection de sortie.
    #[arg(long = "projection", value_enum, default_value_t = Projection::Rectangular)]
    projection: Projection,

    /// Latitude du centre de la vue (point visé en projection « aimed »).
    #[arg(long = "latitude", value_name = "DEG", default_value_t = 0.0)]
    latitude: f64,

    /// Longitude du centre de la vue (point visé en projection « aimed »).
    #[arg(long = "longitude", value_name = "DEG", default_value_t = 0.0)]
    longitude: f64,

    /// Rotation de la vue en degrés, sens antihoraire (orthographique).
    #[arg(long = "rotate", value_name = "DEG", default_value_t = 0.0)]
    rotate: f64,

    /// Rayon apparent du globe en % de la hauteur de sortie
    /// (orthographique uniquement).
    #[arg(long = "radius", value_name = "PCT", default_value_t = 45.0)]
    radius: f64,

    /// Fond derrière le globe (projections orthographique et aimed).
    #[arg(long = "background", value_enum, default_value_t = BackgroundArg::Black)]
    background: BackgroundArg,

    /// Carte de relief équirectangulaire (niveaux de gris : haut = clair),
    /// mêmes dimensions que la carte jour. L'ombrage est cuit dans la
    /// carte jour (méthode xplanet) : valable pour toutes les projections.
    #[arg(long = "bump-map", value_name = "FILE")]
    bump_map: Option<PathBuf>,

    /// Amplitude du relief (échelle xplanet : 1 = défaut xplanet,
    /// 0 = aucun relief).
    #[arg(long = "bump-scale", value_name = "F", default_value_t = 1.0)]
    bump_scale: f64,

    /// Carte de spéculaire (luminance ou alpha = reflet : eau).
    #[arg(long = "spec-map", value_name = "FILE")]
    spec_map: Option<PathBuf>,

    /// Intensité du reflet spéculaire.
    #[arg(long = "spec-strength", value_name = "F", default_value_t = 1.0)]
    spec_strength: f64,

    /// Concentration du reflet (plus grand = tache plus petite).
    #[arg(long = "spec-power", value_name = "F", default_value_t = 64.0)]
    spec_power: f64,

    /// Intensité de la teinte de l'aube et du crépuscule (extinction
    /// atmospherique selon la masse d'air ; 0 = aucune, 1 = réglage
    /// par défaut). Projections orthographique et aimed.
    #[arg(long = "dawn", value_name = "F", default_value_t = 1.0)]
    dawn: f64,

    /// Densité d'étoiles en arrière-plan (fraction de pixels ;
    /// xplanet : 0,001 par défaut). Projections orthographique et
    /// aimed. 0 = aucune.
    #[arg(long = "starfreq", value_name = "F", default_value_t = 0.0)]
    starfreq: f64,

    /// Latitude de la caméra (projection « aimed » ; défaut : au-dessus
    /// du point visé).
    #[arg(long = "camera-latitude", value_name = "DEG")]
    camera_latitude: Option<f64>,

    /// Longitude de la caméra (projection « aimed »).
    #[arg(long = "camera-longitude", value_name = "DEG")]
    camera_longitude: Option<f64>,

    /// Altitude de la caméra en rayons planétaires au-dessus de la surface
    /// (projection « aimed »).
    #[arg(long = "camera-altitude", value_name = "R", default_value_t = 2.5)]
    camera_altitude: f64,

    /// Champ de vision horizontal en degrés (projection « aimed »).
    #[arg(long = "fov", value_name = "DEG", default_value_t = 45.0)]
    fov: f64,

    /// Fichier image de sortie ; le format est déduit de l'extension
    /// (png, jpg, gif, tiff...).
    #[arg(short = 'o', long = "output", value_name = "FILE")]
    output: PathBuf,

    /// Date UTC au format xplanet YYYYMMDD.HHMMSS (défaut : maintenant).
    #[arg(long = "date", value_name = "YYYYMMDD[.HHMMSS]")]
    date: Option<String>,

    /// Dimensions de sortie en pixels (syntaxe xplanet : LxH ;
    /// 1024x512 par défaut). `--width`/`--height` priment dessus.
    #[arg(long = "geometry", value_name = "WxH")]
    geometry: Option<String>,

    /// Largeur de sortie en pixels. Seule, elle déduit la hauteur
    /// (ratio 2:1 en rectangulaire, carré sinon).
    #[arg(long = "width", value_name = "PX")]
    width: Option<u32>,

    /// Hauteur de sortie en pixels. Seule, elle déduit la largeur
    /// (ratio 2:1 en rectangulaire, carré sinon).
    #[arg(long = "height", value_name = "PX")]
    height: Option<u32>,

    /// Demi-largeur du crépusculaire en degrés d'élévation solaire
    /// (0 = transition franche, 90 = fondu total).
    #[arg(long = "twilight", value_name = "DEG", default_value_t = 6.0)]
    twilight: f64,
}

fn background_of(bg: BackgroundArg) -> ortho::Background {
    match bg {
        BackgroundArg::Black => ortho::Background::Black,
        BackgroundArg::Transparent => ortho::Background::Transparent,
    }
}

/// Une source de carte peut être un fichier local ou une URL http/https
/// (schéma insensible à la casse).
fn is_http_url(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Délai (secondes) et taille max (octets) d'un téléchargement de carte.
const URL_TIMEOUT_SECS: u64 = 60;
const URL_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// Charge une image depuis un fichier local ou une URL http/https.
/// Le téléchargement est borné en temps et en taille, décodé en mémoire.
fn load_image_source(path_or_url: &PathBuf, quoi: &str) -> Result<image::DynamicImage, String> {
    let as_str = path_or_url.to_string_lossy();
    if !is_http_url(&as_str) {
        return image::open(path_or_url)
            .map_err(|e| format!("carte {quoi} « {} » illisible : {e}", path_or_url.display()));
    }
    let reponse = ureq::get(&as_str)
        .timeout(Duration::from_secs(URL_TIMEOUT_SECS))
        .call()
        .map_err(|e| format!("téléchargement de « {as_str} » impossible : {e}"))?;
    let mut octets = Vec::new();
    reponse
        .into_reader()
        .take(URL_MAX_BYTES)
        .read_to_end(&mut octets)
        .map_err(|e| format!("lecture de « {as_str} » interrompue : {e}"))?;
    image::load_from_memory(&octets)
        .map_err(|e| format!("carte {quoi} « {as_str} » téléchargée mais illisible : {e}"))
}

/// Normalise la carte de nuages en RGBA prête à composer :
/// - si le canal alpha varie, c'est lui qui porte la couverture
///   (PNG RGBA, p. ex. notre clouds.png) ;
/// - sinon (JPEG météo en niveaux de gris, ou image opaque), la
///   **luminance** joue ce rôle : blanc = ciel couvert, noir = dégagé,
///   et les nuages sont peints en blanc.
fn normalize_clouds(img: image::DynamicImage) -> image::RgbaImage {
    let rgba = img.to_rgba8();
    let alpha_varie = rgba.pixels().any(|p| p[3] != 255);
    if alpha_varie {
        return rgba;
    }
    let mut out = image::RgbaImage::new(rgba.width(), rgba.height());
    for (x, y, p) in out.enumerate_pixels_mut() {
        let c = rgba.get_pixel(x, y);
        // Luminance BT.601, mêmes poids que l'échantillonneur (sampling.rs).
        let luma = 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
        *p = image::Rgba([255, 255, 255, luma.round().clamp(0.0, 255.0) as u8]);
    }
    out
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rustplanet : {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), String> {
    let dt = match &args.date {
        Some(s) => parse_xplanet_date(s)?,
        None => Utc::now(),
    };

    let (width, height) = output_size(
        args.geometry.as_deref(),
        args.width,
        args.height,
        matches!(args.projection, Projection::Rectangular),
    )?;

    // Chargement des cartes : conversion unique en RGBA8, puis libération
    // des images décodées d'origine (RAM).
    let open = |p: &PathBuf, quoi: &str| -> Result<image::RgbaImage, String> {
        image::open(p)
            .map(|img| img.to_rgba8())
            .map_err(|e| format!("carte {quoi} « {} » illisible : {e}", p.display()))
    };
    let mut day = open(&args.day_map, "jour")?;
    let mut night = match &args.night_map {
        Some(p) => Some(open(p, "nuit")?),
        None => None,
    };
    let clouds = match &args.cloud_map {
        Some(p) => Some(normalize_clouds(load_image_source(p, "nuages")?)),
        None => None,
    };
    let bump = match &args.bump_map {
        Some(p) => Some(open(p, "relief")?),
        None => None,
    };
    let spec = match &args.spec_map {
        Some(p) => Some(open(p, "spéculaire")?),
        None => None,
    };

    if args.latitude.abs() > 90.0 {
        return Err(format!("latitude {} hors bornes [-90, 90]", args.latitude));
    }
    if args.radius <= 0.0 || args.radius > 100.0 {
        return Err(format!("rayon {} hors bornes (0, 100]", args.radius));
    }
    if let Some(lat) = args.camera_latitude {
        if lat.abs() > 90.0 {
            return Err(format!("latitude caméra {lat} hors bornes [-90, 90]"));
        }
    }
    if args.camera_altitude <= 0.0 {
        return Err(format!("altitude caméra {} invalide", args.camera_altitude));
    }
    if args.fov <= 1.0 || args.fov >= 175.0 {
        return Err(format!("fov {} hors bornes (1, 175)", args.fov));
    }
    if args.bump_scale < 0.0 {
        return Err(format!("bump-scale {} invalide (négatif)", args.bump_scale));
    }
    if args.dawn < 0.0 {
        return Err(format!("dawn {} invalide (négatif)", args.dawn));
    }

    let sub = subsolar_point(julian_day(dt));

    // Cuisson du relief dans la carte jour (méthode xplanet) : une passe
    // par texel, avant toute projection — le relief vaut alors pour les
    // trois projections et traverse le terminateur avec le fondu jour/nuit.
    if args.bump_scale > 0.0 {
        if let Some(bump) = &bump {
            if bump.dimensions() != day.dimensions() {
                return Err(format!(
                    "la carte relief ({}) doit avoir les mêmes dimensions que la carte jour ({})",
                    format!("{}x{}", bump.width(), bump.height()),
                    format!("{}x{}", day.width(), day.height()),
                ));
            }
            // La cuisson lit la carte nuit texel à texel : l'amener aux
            // dimensions de la carte jour (comme xplanet).
            if let Some(n) = night.as_mut() {
                if n.dimensions() != day.dimensions() {
                    *n = image::imageops::resize(
                        n,
                        day.width(),
                        day.height(),
                        image::imageops::FilterType::Triangle,
                    );
                }
            }
            bump::bake_bump_shading(&mut day, night.as_ref(), bump, &sub, args.bump_scale);
        }
    }

    let img = match args.projection {
        Projection::Rectangular => {
            let cfg = RenderConfig { width, height, twilight_deg: args.twilight };
            render_rectangular(&day, night.as_ref(), clouds.as_ref(), &cfg, &sub)
        }
        Projection::Orthographic | Projection::Aimed => {
            let maps = OrthoMaps {
                day: &day,
                night: night.as_ref(),
                clouds: clouds.as_ref(),
                spec: spec.as_ref(),
            };
            match args.projection {
                Projection::Orthographic => {
                    let cfg = OrthoConfig {
                        view: OrthoView {
                            lat_deg: args.latitude,
                            lon_deg: args.longitude,
                            rotate_deg: args.rotate,
                            radius_frac: args.radius / 100.0,
                        },
                        background: background_of(args.background),
                        twilight_deg: args.twilight,
                        spec_strength: args.spec_strength,
                        spec_power: args.spec_power,
                        star_freq: args.starfreq,
                        dawn_strength: args.dawn,
                    };
                    render_orthographic(&maps, &cfg, &sub, width, height)
                }
                Projection::Aimed => {
                    let cfg = AimedConfig {
                        view: AimedView {
                            cam_lat_deg: args.camera_latitude.unwrap_or(args.latitude),
                            cam_lon_deg: args.camera_longitude.unwrap_or(args.longitude),
                            cam_altitude: args.camera_altitude,
                            target_lat_deg: args.latitude,
                            target_lon_deg: args.longitude,
                        },
                        fov_deg: args.fov,
                        background: background_of(args.background),
                        twilight_deg: args.twilight,
                        spec_strength: args.spec_strength,
                        spec_power: args.spec_power,
                        star_freq: args.starfreq,
                        dawn_strength: args.dawn,
                    };
                    render_aimed(&maps, &cfg, &sub, width, height)
                }
                _ => unreachable!(),
            }
        }
    };

    save_output(&img, &args.output)?;

    println!(
        "Date UTC : {} — point subsolaire : lat {:.2}°, lon {:.2}°",
        dt.format("%Y-%m-%d %H:%M:%S"),
        sub.lat_deg,
        sub.lon_deg
    );
    println!(
        "Sortie : {} ({}x{})",
        args.output.display(),
        width,
        height
    );
    Ok(())
}

/// Analyse une date au format xplanet : `YYYYMMDD.HHMMSS` ou `YYYYMMDD`.
fn parse_xplanet_date(s: &str) -> Result<DateTime<Utc>, String> {
    let bad = || format!("date « {s} » invalide ; attendu : YYYYMMDD[.HHMMSS]");
    let (d, t) = match s.split_once('.') {
        Some((d, t)) => (d, t),
        None => (s, "000000"),
    };
    if d.len() != 8 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let (y, mo, d) = (
        d[0..4].parse::<i32>().unwrap(),
        d[4..6].parse::<u32>().unwrap(),
        d[6..8].parse::<u32>().unwrap(),
    );
    let (h, mi, s) = (
        t[0..2].parse::<u32>().unwrap(),
        t[2..4].parse::<u32>().unwrap(),
        t[4..6].parse::<u32>().unwrap(),
    );
    Utc.with_ymd_and_hms(y, mo, d, h, mi, s).single().ok_or_else(bad)
}

/// Analyse une géométrie au format xplanet : `LxH` (p. ex. `1024x512`).
fn parse_geometry(s: &str) -> Result<(u32, u32), String> {
    let lower = s.to_ascii_lowercase();
    let (w, h) = lower
        .split_once('x')
        .ok_or_else(|| format!("géométrie « {s} » invalide ; attendu : LxH, p. ex. 1024x512"))?;
    let w: u32 = w.trim().parse().map_err(|_| format!("largeur invalide dans « {s} »"))?;
    let h: u32 = h.trim().parse().map_err(|_| format!("hauteur invalide dans « {s} »"))?;
    if w == 0 || h == 0 {
        return Err(format!("géométrie « {s} » : dimensions nulles"));
    }
    Ok((w, h))
}

/// Calcule les dimensions de sortie. `--width`/`--height` priment sur
/// `--geometry` ; une seule dimension donnée déduit l'autre en gardant
/// le ratio de `--geometry` s'il est fourni, sinon le ratio naturel de
/// la projection (2:1 en rectangulaire, carré pour les projections en
/// globe).
fn output_size(
    geometry: Option<&str>,
    width: Option<u32>,
    height: Option<u32>,
    rectangular: bool,
) -> Result<(u32, u32), String> {
    if width == Some(0) {
        return Err("--width 0 : la largeur doit être strictement positive".into());
    }
    if height == Some(0) {
        return Err("--height 0 : la hauteur doit être strictement positive".into());
    }
    let geom = match geometry {
        Some(s) => Some(parse_geometry(s)?),
        None => None,
    };
    let (ratio_w, ratio_h) = match geom {
        Some((w, h)) => (w as f64, h as f64),
        None if rectangular => (2.0, 1.0),
        None => (1.0, 1.0),
    };
    match (width, height) {
        (Some(w), Some(h)) => Ok((w, h)),
        (Some(w), None) => Ok((w, (w as f64 * ratio_h / ratio_w).round().max(1.0) as u32)),
        (None, Some(h)) => Ok(((h as f64 * ratio_w / ratio_h).round().max(1.0) as u32, h)),
        (None, None) => Ok(geom.unwrap_or((1024, 512))),
    }
}

/// Écrit le rendu sur disque. Le JPEG ne porte pas d'alpha : l'image est
/// aplatie en RGB avant l'encodage, sinon l'encodeur de la crate `image`
/// rejette le RGBA.
fn save_output(img: &image::RgbaImage, path: &std::path::Path) -> Result<(), String> {
    let jpeg = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
        .unwrap_or(false);
    let res = if jpeg {
        image::DynamicImage::ImageRgba8(img.clone())
            .to_rgb8()
            .save(path)
    } else {
        img.save(path)
    };
    res.map_err(|e| format!("écriture de « {} » impossible : {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dates() {
        let dt = parse_xplanet_date("20260115.120000").unwrap();
        assert_eq!(dt.to_rfc3339(), "2026-01-15T12:00:00+00:00");
        let dt = parse_xplanet_date("20260115").unwrap();
        assert_eq!(dt.to_rfc3339(), "2026-01-15T00:00:00+00:00");
        assert!(parse_xplanet_date("2026-01-15").is_err());
        assert!(parse_xplanet_date("20260115.12").is_err());
        assert!(parse_xplanet_date("20261315.120000").is_err());
    }

    #[test]
    fn parses_geometry() {
        assert_eq!(parse_geometry("1024x512").unwrap(), (1024, 512));
        assert_eq!(parse_geometry("800X600").unwrap(), (800, 600));
        assert_eq!(parse_geometry(" 64 x 32 ").unwrap(), (64, 32));
        assert!(parse_geometry("1024").is_err());
        assert!(parse_geometry("0x10").is_err());
        assert!(parse_geometry("10x").is_err());
    }

    #[test]
    fn computes_output_size() {
        // Aucune option : géométrie par défaut.
        assert_eq!(output_size(None, None, None, true).unwrap(), (1024, 512));
        // Largeur seule : ratio naturel (2:1 en rectangulaire, carré en globe).
        assert_eq!(output_size(None, Some(2048), None, true).unwrap(), (2048, 1024));
        assert_eq!(output_size(None, Some(1600), None, false).unwrap(), (1600, 1600));
        // Hauteur seule.
        assert_eq!(output_size(None, None, Some(512), true).unwrap(), (1024, 512));
        assert_eq!(output_size(None, None, Some(800), false).unwrap(), (800, 800));
        // --geometry fournit le ratio ; une seule dimension le respecte.
        assert_eq!(
            output_size(Some("1600x1200"), Some(1920), None, true).unwrap(),
            (1920, 1440)
        );
        assert_eq!(
            output_size(Some("1600x1200"), None, Some(600), false).unwrap(),
            (800, 600)
        );
        // --geometry seul, et priorité des dimensions explicites.
        assert_eq!(output_size(Some("800x600"), None, None, true).unwrap(), (800, 600));
        assert_eq!(
            output_size(Some("800x600"), Some(100), Some(80), true).unwrap(),
            (100, 80)
        );
        // Bornes et erreurs.
        assert!(output_size(None, Some(0), None, true).is_err());
        assert!(output_size(None, None, Some(0), true).is_err());
        assert!(output_size(Some("bad"), None, None, true).is_err());
    }

    #[test]
    fn detects_http_urls() {
        assert!(is_http_url("https://exemple.fr/clouds.jpg"));
        assert!(is_http_url("http://127.0.0.1:8123/clouds.jpg"));
        assert!(is_http_url("HTTPS://Exemple.FR/clouds.jpg"));
        assert!(!is_http_url("maps/clouds.png"));
        assert!(!is_http_url("C:\\maps\\clouds.png"));
        assert!(!is_http_url("ftp://exemple.fr/clouds.jpg"));
        assert!(!is_http_url("httpclouds.png"));
    }

    #[test]
    fn cloud_coverage_from_alpha_or_luma() {
        // RGBA à alpha variable : renvoyée telle quelle (alpha = couverture).
        let mut a = image::RgbaImage::new(2, 1);
        a.put_pixel(0, 0, image::Rgba([10, 20, 30, 200]));
        a.put_pixel(1, 0, image::Rgba([10, 20, 30, 0]));
        let n = normalize_clouds(image::DynamicImage::ImageRgba8(a));
        assert_eq!(n.get_pixel(0, 0), &image::Rgba([10, 20, 30, 200]));
        assert_eq!(n.get_pixel(1, 0), &image::Rgba([10, 20, 30, 0]));

        // Gris opaque (JPEG météo) : la luminance devient la couverture,
        // les nuages sont peints en blanc.
        let mut g = image::RgbaImage::new(2, 1);
        g.put_pixel(0, 0, image::Rgba([255, 255, 255, 255])); // ciel couvert
        g.put_pixel(1, 0, image::Rgba([0, 0, 0, 255])); // ciel dégagé
        let n = normalize_clouds(image::DynamicImage::ImageRgba8(g));
        assert_eq!(n.get_pixel(0, 0), &image::Rgba([255, 255, 255, 255]));
        assert_eq!(n.get_pixel(1, 0), &image::Rgba([255, 255, 255, 0]));

        // Gris intermédiaire : couverture proportionnelle (arrondie).
        let mut m = image::RgbaImage::new(1, 1);
        m.put_pixel(0, 0, image::Rgba([128, 128, 128, 255]));
        let n = normalize_clouds(image::DynamicImage::ImageRgba8(m));
        assert_eq!(n.get_pixel(0, 0).0[3], 128);
    }
}
