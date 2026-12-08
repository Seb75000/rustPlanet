//! Champ d'étoiles aléatoires en arrière-plan — la méthode xplanet.
//!
//! Portage de `DisplayBase::SetBackground` (xplanet 1.3.0) : `freq` ×
//! aire pixels deviennent des étoiles — position uniforme, luminosité
//! grise uniforme sur 0..=255, un pixel chacune, avant que la planète
//! ne soit dessinée par-dessus. Le générateur est déterministe (graine
//! fixe), comme `random()` non ensemencé dans xplanet : le ciel est
//! identique à chaque rendu.
//!
//! Écart assumé : sur fond transparent, les étoiles sont opaques
//! (alpha 255) — xplanet laisse un alpha nul et les rend invisibles
//! dans ses PNG transparents.

use image::{Rgba, RgbaImage};

/// xorshift64 : petit générateur déterministe, sans dépendance.
struct Xorshift64(u64);

impl Xorshift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

/// Graine fixe — même ciel à chaque rendu, comme xplanet.
const SEED: u64 = 0x2545_F491_4F6C_DD1D;

/// Génère le champ d'étoiles : image transparente de `width × height`
/// dont `freq` × aire pixels sont des étoiles grises opaques.
/// `freq` est borné à [0, 1] (comme l'option `-starfreq` de xplanet).
pub fn star_field(width: u32, height: u32, freq: f64) -> RgbaImage {
    assert!(width > 0 && height > 0, "géométrie de sortie nulle");
    let freq = freq.clamp(0.0, 1.0);
    let mut img = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
    if freq <= 0.0 {
        return img;
    }
    let num = (width as f64 * height as f64 * freq) as u64;
    let mut rng = Xorshift64(SEED);
    for _ in 0..num {
        let x = (rng.next() % width as u64) as u32;
        let y = (rng.next() % height as u64) as u32;
        let b = (rng.next() % 256) as u8;
        img.put_pixel(x, y, Rgba([b, b, b, 255]));
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_stars(img: &RgbaImage) -> usize {
        img.pixels().filter(|p| p[3] == 255).count()
    }

    #[test]
    fn zero_frequency_is_empty() {
        let img = star_field(64, 32, 0.0);
        assert_eq!(count_stars(&img), 0);
        // Tout transparent, rien d'écrit.
        assert_eq!(img.get_pixel(0, 0), &Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn stars_are_opaque_gray_dots() {
        let img = star_field(200, 100, 0.05); // 1000 étoiles sur 20 000 px
        let stars = count_stars(&img);
        // 1000 tirages sur 20 000 pixels : quelques collisions attendues.
        assert!(stars >= 900, "seulement {stars} étoiles");
        assert!(stars <= 1000, "{stars} étoiles de trop");
        for p in img.pixels() {
            if p[3] == 255 {
                assert_eq!((p[0], p[1], p[2]), (p[0], p[0], p[0]), "étoile non grise");
            } else {
                assert_eq!(p, &Rgba([0, 0, 0, 0]), "pixel de fond non transparent");
            }
        }
    }

    #[test]
    fn full_frequency_draws_one_star_per_pixel() {
        // freq = 1 : aire tirages sur aire pixels — la couverture
        // attendue est 1 - 1/e ≈ 63 % (tirages uniformes avec
        // collisions, comme dans xplanet), pas 100 %.
        let img = star_field(50, 20, 1.0); // 1000 étoiles sur 1000 px
        let stars = count_stars(&img);
        assert!(stars >= 550, "seulement {stars} étoiles couvertes");
        assert!(stars <= 1000);
    }

    #[test]
    fn frequency_is_clamped_like_xplanet() {
        // freq > 1 : borné à 1 (même densité que freq = 1).
        assert_eq!(count_stars(&star_field(50, 20, 7.0)), count_stars(&star_field(50, 20, 1.0)));
        assert_eq!(count_stars(&star_field(50, 20, -1.0)), 0);
    }

    #[test]
    fn same_seed_same_sky() {
        let a = star_field(300, 150, 0.02);
        let b = star_field(300, 150, 0.02);
        assert_eq!(a, b, "le ciel doit être déterministe");
    }
}
