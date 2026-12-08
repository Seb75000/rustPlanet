//! Test de bout en bout : le binaire rend bien une image jour/nuit.

use std::process::Command;

use image::{Rgba, RgbaImage};

fn write_solid(path: &std::path::Path, rgb: [u8; 3]) {
    let img = RgbaImage::from_pixel(64, 32, Rgba([rgb[0], rgb[1], rgb[2], 255]));
    img.save(path).unwrap();
}

/// Lance le binaire avec les arguments donnés (chemins absolus).
fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rustplanet"))
        .args(args)
        .output()
        .unwrap()
}

fn check_success(status: &std::process::Output) {
    assert!(
        status.status.success(),
        "stderr : {}",
        String::from_utf8_lossy(&status.stderr)
    );
}

#[test]
fn end_to_end_png_output() {
    let dir = std::env::temp_dir().join("rustplanet-e2e");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let night = dir.join("night.png");
    let out = dir.join("earth.png");
    write_solid(&day, [80, 120, 200]);
    write_solid(&night, [10, 10, 30]);

    let status = Command::new(env!("CARGO_BIN_EXE_rustplanet"))
        .args([
            "--map",
            day.to_str().unwrap(),
            "--night-map",
            night.to_str().unwrap(),
            "--date",
            "20260115.120000",
            "--geometry",
            "128x64",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "stderr : {}",
        String::from_utf8_lossy(&status.stderr)
    );

    let img = image::open(&out).unwrap().to_rgba8();
    assert_eq!((img.width(), img.height()), (128, 64));

    // Toutes les cartes sont unies : chaque pixel est un mélange jour/nuit.
    // Il doit exister au moins un pixel plein jour et un plein nuit.
    let mut has_day = false;
    let mut has_night = false;
    for p in img.pixels() {
        if *p == Rgba([80, 120, 200, 255]) {
            has_day = true;
        }
        if *p == Rgba([10, 10, 30, 255]) {
            has_night = true;
        }
    }
    assert!(has_day, "aucun pixel en plein jour");
    assert!(has_night, "aucun pixel en pleine nuit");
}

#[test]
fn end_to_end_orthographic() {
    let dir = std::env::temp_dir().join("rustplanet-e2e-ortho");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let out = dir.join("globe.png");
    write_solid(&day, [80, 120, 200]);

    let status = Command::new(env!("CARGO_BIN_EXE_rustplanet"))
        .args([
            "--projection",
            "orthographic",
            "--map",
            day.to_str().unwrap(),
            "--date",
            "20260115.120000",
            "--geometry",
            "64x64",
            "--radius",
            "45",
            "--background",
            "transparent",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "stderr : {}",
        String::from_utf8_lossy(&status.stderr)
    );

    let img = image::open(&out).unwrap().to_rgba8();
    assert_eq!((img.width(), img.height()), (64, 64));
    // Rayon 90 % : le coin (hors disque) doit être transparent.
    assert_eq!(img.get_pixel(0, 0), &Rgba([0, 0, 0, 0]));
    // Le centre du disque doit être de la couleur de la carte.
    assert_eq!(img.get_pixel(32, 32), &Rgba([80, 120, 200, 255]));
}

#[test]
fn width_only_infers_height() {
    let dir = std::env::temp_dir().join("rustplanet-e2e-width");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let out = dir.join("w.png");
    write_solid(&day, [80, 120, 200]);

    let status = run(&[
        "--map",
        day.to_str().unwrap(),
        "--date",
        "20260115.120000",
        "--width",
        "128",
        "-o",
        out.to_str().unwrap(),
    ]);
    check_success(&status);

    // Rectangulaire : ratio naturel 2:1.
    let img = image::open(&out).unwrap();
    assert_eq!((img.width(), img.height()), (128, 64));
}

#[test]
fn height_only_infers_width() {
    let dir = std::env::temp_dir().join("rustplanet-e2e-height");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let out = dir.join("h.png");
    write_solid(&day, [80, 120, 200]);

    let status = run(&[
        "--map",
        day.to_str().unwrap(),
        "--date",
        "20260115.120000",
        "--height",
        "64",
        "-o",
        out.to_str().unwrap(),
    ]);
    check_success(&status);

    let img = image::open(&out).unwrap();
    assert_eq!((img.width(), img.height()), (128, 64));
}

#[test]
fn width_height_are_exact() {
    let dir = std::env::temp_dir().join("rustplanet-e2e-exact");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let out = dir.join("exact.png");
    write_solid(&day, [80, 120, 200]);

    let status = run(&[
        "--map",
        day.to_str().unwrap(),
        "--date",
        "20260115.120000",
        "--width",
        "100",
        "--height",
        "80",
        "-o",
        out.to_str().unwrap(),
    ]);
    check_success(&status);

    // Les deux dimensions explicites priment sur le ratio naturel.
    let img = image::open(&out).unwrap();
    assert_eq!((img.width(), img.height()), (100, 80));
}

#[test]
fn ortho_width_only_is_square() {
    let dir = std::env::temp_dir().join("rustplanet-e2e-square");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let out = dir.join("square.png");
    write_solid(&day, [80, 120, 200]);

    let status = run(&[
        "--projection",
        "orthographic",
        "--map",
        day.to_str().unwrap(),
        "--date",
        "20260115.120000",
        "--width",
        "96",
        "--radius",
        "45",
        "--background",
        "transparent",
        "-o",
        out.to_str().unwrap(),
    ]);
    check_success(&status);

    // Orthographique : ratio naturel carré.
    let img = image::open(&out).unwrap().to_rgba8();
    assert_eq!((img.width(), img.height()), (96, 96));
    assert_eq!(img.get_pixel(0, 0), &Rgba([0, 0, 0, 0]));
    assert_eq!(img.get_pixel(48, 48), &Rgba([80, 120, 200, 255]));
}

#[test]
fn rectangular_bakes_bump_map() {
    // Le relief est cuit dans la carte jour avant la projection : la
    // sortie rectangulaire doit différer d'un rendu sans relief.
    let dir = std::env::temp_dir().join("rustplanet-e2e-bump");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let night = dir.join("night.png");
    let bump = dir.join("bump.png");
    let plain = dir.join("plain.png");
    let shaded = dir.join("shaded.png");
    write_solid(&day, [200, 200, 200]);
    write_solid(&night, [40, 40, 40]);
    // Rampe montant vers l'est (mêmes dimensions que la carte jour).
    let mut relief = RgbaImage::new(64, 32);
    for (x, _y, p) in relief.enumerate_pixels_mut() {
        let v = (x * 4) as u8;
        *p = Rgba([v, v, v, 255]);
    }
    relief.save(&bump).unwrap();

    let base = [
        "--map",
        day.to_str().unwrap(),
        "--night-map",
        night.to_str().unwrap(),
        "--date",
        "20260115.120000",
        "--geometry",
        "128x64",
    ];
    // Soleil au centre du cadre, texel en pente à contre-jour.
    let mut args: Vec<&str> = base.to_vec();
    args.push("-o");
    args.push(plain.to_str().unwrap());
    let status = run(&args);
    check_success(&status);

    let mut args: Vec<&str> = base.to_vec();
    args.push("--bump-map");
    args.push(bump.to_str().unwrap());
    args.push("--bump-scale");
    args.push("25");
    args.push("-o");
    args.push(shaded.to_str().unwrap());
    let status = run(&args);
    check_success(&status);

    let a = image::open(&plain).unwrap().to_rgba8();
    let b = image::open(&shaded).unwrap().to_rgba8();
    assert_eq!((a.width(), a.height()), (128, 64));
    // Autour du point subsolaire (64, 32), la rampe assombrit forcément
    // certains texels par rapport au rendu plat.
    let mut diff = 0;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        if (pa.0[0] as i32 - pb.0[0] as i32).abs() > 3 {
            diff += 1;
        }
    }
    assert!(diff > 32, "seulement {diff} pixels ombrés par le relief");
}

#[test]
fn starfreq_fills_the_sky() {
    let dir = std::env::temp_dir().join("rustplanet-e2e-stars");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let out = dir.join("stars.png");
    write_solid(&day, [80, 120, 200]); // pas gris : impossible à confondre avec une étoile

    let status = run(&[
        "--projection",
        "orthographic",
        "--map",
        day.to_str().unwrap(),
        "--date",
        "20260115.120000",
        "--geometry",
        "64x64",
        "--radius",
        "30",
        "--background",
        "transparent",
        "--starfreq",
        "0.4",
        "-o",
        out.to_str().unwrap(),
    ]);
    check_success(&status);

    let img = image::open(&out).unwrap().to_rgba8();
    assert_eq!((img.width(), img.height()), (64, 64));
    // Le centre du disque garde la couleur de la carte (pas d'étoile dessus).
    assert_eq!(img.get_pixel(32, 32), &Rgba([80, 120, 200, 255]));
    // Étoiles : pixels gris opaques (r = g = b). Le reste : fond
    // transparent ou surface (jour/nuit — teintée, jamais grise).
    let mut stars = 0;
    let mut transparent = 0;
    for p in img.pixels() {
        if p[3] == 0 {
            transparent += 1;
        } else if p[0] == p[1] && p[1] == p[2] {
            stars += 1;
        }
    }
    assert!(stars > 200, "seulement {stars} étoiles");
    assert!(transparent > 0, "aucun fond transparent");
}

#[test]
fn jpeg_output_flattens_alpha() {
    let dir = std::env::temp_dir().join("rustplanet-e2e-jpeg");
    std::fs::create_dir_all(&dir).unwrap();
    let day = dir.join("day.png");
    let out = dir.join("globe.jpg");
    write_solid(&day, [80, 120, 200]);

    // Avant le fix, l'encodeur JPEG rejetait le RGBA : sortie en erreur.
    let status = run(&[
        "--projection",
        "orthographic",
        "--map",
        day.to_str().unwrap(),
        "--date",
        "20260115.120000",
        "--geometry",
        "64x64",
        "--radius",
        "45",
        "-o",
        out.to_str().unwrap(),
    ]);
    check_success(&status);

    // JPEG sans alpha, dimensions respectées, disque visible au centre
    // (avec la tolérance de perte du JPEG).
    let img = image::open(&out).unwrap();
    assert_eq!(img.color(), image::ColorType::Rgb8);
    assert_eq!((img.width(), img.height()), (64, 64));
    let rgb = img.to_rgb8();
    let p = rgb.get_pixel(32, 32);
    for (got, want) in p.0.iter().zip([80u8, 120, 200]) {
        assert!((i16::from(*got) - i16::from(want)).abs() <= 16, "pixel central : {p:?}");
    }
}
