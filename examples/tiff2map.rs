//! Convertit un TIFF géant (cartes NASA 43200x21600 et plus) en carte JPEG
//! de travail, en flux : bande par bande, ~100 Mo de RAM quel que soit le
//! fichier source. Réduction par moyenne de surface (box filter), le bon
//! filtre pour de forts rapports de réduction.
//!
//! Usage :
//! ```console
//! cargo run --release --example tiff2map -- Earth-Color.tif maps/earth-color.jpg 8192
//! ```

use std::env;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use image::{ImageBuffer, Rgb};
use tiff::decoder::{DecodingResult, Decoder as TiffDecoder};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() != 4 {
        eprintln!("usage : tiff2map <source.tif> <sortie.jpg> <largeur>");
        std::process::exit(2);
    }
    let src = Path::new(&args[1]);
    let dst = Path::new(&args[2]);
    let out_w: u32 = args[3].parse().unwrap_or_else(|_| {
        eprintln!("largeur invalide : {}", args[3]);
        std::process::exit(2);
    });
    if let Err(e) = convert(src, dst, out_w) {
        eprintln!("tiff2map : {e}");
        std::process::exit(1);
    }
}

fn convert(src: &Path, dst: &Path, out_w: u32) -> Result<(), String> {
    let file = File::open(src).map_err(|e| format!("{} : {e}", src.display()))?;
    let mut dec = TiffDecoder::new(file).map_err(|e| format!("{} : {e}", src.display()))?;

    let (src_w, src_h) = dec
        .dimensions()
        .map_err(|e| format!("dimensions illisibles : {e}"))?;
    let strips = dec
        .strip_count()
        .map_err(|e| format!("bandes illisibles : {e}"))?;
    if src_w == 0 || src_h == 0 || strips == 0 {
        return Err("image vide".into());
    }

    let out_h = ((out_w as f64) * (src_h as f64) / (src_w as f64)).round() as u32;
    if out_h == 0 {
        return Err("largeur de sortie trop petite".into());
    }
    let sx = src_w as f64 / out_w as f64;
    let sy = src_h as f64 / out_h as f64;

    eprintln!(
        "{} : {}x{} -> {}x{} ({} bandes)",
        src.display(),
        src_w,
        src_h,
        out_w,
        out_h,
        strips
    );

    let mut out = ImageBuffer::new(out_w, out_h);
    let mut state = ReduceState::new(out_w);
    let mut global_row = 0u32;

    for strip_i in 0..strips {
        let (cw, ch) = dec.chunk_data_dimensions(strip_i);
        if cw == 0 || ch == 0 {
            continue;
        }
        let bytes = match dec.read_chunk(strip_i) {
            Ok(DecodingResult::U8(v)) => v,
            Ok(_) => return Err("format non géré : attendu RGB 8 bits".into()),
            Err(e) => return Err(format!("bande {strip_i} : {e}")),
        };
        debug_assert_eq!(bytes.len(), (cw * ch * 3) as usize, "bande {strip_i}");

        for row in 0..ch {
            let base = (row * cw) as usize * 3;
            let row_bytes = &bytes[base..base + (cw as usize) * 3];
            state.push_row(row_bytes, global_row, sx, sy, &mut out, out_h);
            global_row += 1;
        }
    }
    if global_row != src_h {
        return Err(format!("bandes incomplètes : {global_row} lignes sur {src_h}"));
    }
    state.flush(&mut out);

    if dst.extension().is_some_and(|e| e == "png") {
        out.save(dst).map_err(|e| format!("écriture de {} : {e}", dst.display()))?;
    } else {
        let jpeg = BufWriter::new(
            File::create(dst).map_err(|e| format!("{} : {e}", dst.display()))?,
        );
        image::codecs::jpeg::JpegEncoder::new_with_quality(jpeg, 90)
            .encode(out.as_raw(), out_w, out_h, image::ExtendedColorType::Rgb8)
            .map_err(|e| format!("écriture de {} : {e}", dst.display()))?;
    }
    eprintln!("écrit : {}", dst.display());
    Ok(())
}

/// Machine à états de la réduction : accumule les lignes sources pondérées
/// dans la ligne de sortie en cours.
struct ReduceState {
    acc: Vec<f64>,
    acc_weight: f64,
    out_y: u32,
}

impl ReduceState {
    fn new(out_w: u32) -> Self {
        Self { acc: vec![0.0; (out_w as usize) * 3], acc_weight: 0.0, out_y: 0 }
    }

    /// Intègre la ligne source `global_row` en la répartissant sur les
    /// lignes de sortie qu'elle recouvre (recouvrement fractionnaire).
    fn push_row(
        &mut self,
        row: &[u8],
        global_row: u32,
        sx: f64,
        sy: f64,
        out: &mut ImageBuffer<Rgb<u8>, Vec<u8>>,
        out_h: u32,
    ) {
        let (r0, r1) = (global_row as f64, global_row as f64 + 1.0);
        let mut seg = r0;
        while seg < r1 {
            let j = (((seg / sy).floor()) as u32).min(out_h - 1);
            // La dernière ligne de sortie absorbe tout ce qui dépasse.
            let seg_end = if j + 1 >= out_h { r1 } else { r1.min((j + 1) as f64 * sy) };
            let w = seg_end - seg;
            if j > self.out_y {
                self.store(out, out_h);
                self.reset(j);
            }
            self.reduce_horizontal(row, sx, w);
            self.acc_weight += w;
            seg = seg_end;
        }
    }

    /// Réduction horizontale pondérée de la ligne dans l'accumulateur.
    /// La somme est normalisée par `sx` : l'accumulateur reçoit la moyenne
    /// de surface, à poids de ligne près.
    fn reduce_horizontal(&mut self, row: &[u8], sx: f64, weight: f64) {
        let out_w = self.acc.len() / 3;
        for x in 0..out_w {
            let x0f = x as f64 * sx;
            let x1f = (x + 1) as f64 * sx;
            let x0 = x0f.floor() as usize;
            let x1 = (x1f.ceil() as usize).min(row.len() / 3);
            for c in 0..3 {
                let mut sum = 0.0;
                for xi in x0..x1 {
                    let a = (xi as f64).max(x0f);
                    let b = ((xi + 1) as f64).min(x1f);
                    sum += row[xi * 3 + c] as f64 * (b - a);
                }
                self.acc[x * 3 + c] += (sum / sx) * weight;
            }
        }
    }

    fn store(&self, out: &mut ImageBuffer<Rgb<u8>, Vec<u8>>, out_h: u32) {
        if self.acc_weight <= 0.0 || self.out_y >= out_h {
            return;
        }
        let y = self.out_y;
        for x in 0..(out.width() as usize) {
            let px = [0, 1, 2].map(|c| {
                let v = self.acc[x * 3 + c] / self.acc_weight;
                v.round().clamp(0.0, 255.0) as u8
            });
            out.put_pixel(x as u32, y, Rgb(px));
        }
    }

    fn reset(&mut self, out_y: u32) {
        self.acc.fill(0.0);
        self.acc_weight = 0.0;
        self.out_y = out_y;
    }

    fn flush(&mut self, out: &mut ImageBuffer<Rgb<u8>, Vec<u8>>) {
        let out_h = out.height();
        self.store(out, out_h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// pousse des lignes RGB et vérifie le résultat de la réduction
    fn run(rows: &[&[u8]], src_w: u32, src_h: u32, out_w: u32) -> ImageBuffer<Rgb<u8>, Vec<u8>> {
        let out_h = ((out_w as f64) * (src_h as f64) / (src_w as f64)).round() as u32;
        let sx = src_w as f64 / out_w as f64;
        let sy = src_h as f64 / out_h as f64;
        let mut out = ImageBuffer::new(out_w, out_h);
        let mut st = ReduceState::new(out_w);
        for (r, row) in rows.iter().enumerate() {
            st.push_row(row, r as u32, sx, sy, &mut out, out_h);
        }
        st.flush(&mut out);
        out
    }

    #[test]
    fn exact_reduction_4x2_to_2x1() {
        // 2 lignes, 4 colonnes -> 1 ligne, 2 colonnes : moyennes entières.
        let rows = [
            vec![10u8, 0, 0, 20, 0, 0, 30, 0, 0, 40, 0, 0],
            vec![50u8, 0, 0, 60, 0, 0, 70, 0, 0, 80, 0, 0],
        ];
        let out = run(&[&rows[0], &rows[1]], 4, 2, 2);
        // colonne 0 : (10+20+50+60)/4 = 35 ; colonne 1 : (30+40+70+80)/4 = 55
        assert_eq!(out.get_pixel(0, 0), &Rgb([35, 0, 0]));
        assert_eq!(out.get_pixel(1, 0), &Rgb([55, 0, 0]));
    }

    #[test]
    fn fractional_reduction_3x3_to_2x2() {
        // sx = sy = 1.5 : les pixels de sortie recouvrent des surfaces
        // fractionnaires des pixels sources.
        let mk = |v: u8| vec![v, 0, 0, v, 0, 0, v, 0, 0];
        let rows = [mk(10), mk(10), mk(70)];
        let out = run(&[&rows[0], &rows[1], &rows[2]], 3, 3, 2);
        // Ligne 0 : rows [0, 1.5) -> 10 partout.
        assert_eq!(out.get_pixel(0, 0), &Rgb([10, 0, 0]));
        assert_eq!(out.get_pixel(1, 0), &Rgb([10, 0, 0]));
        // Ligne 1 : rows [1.5, 3) = 1/2 de row 1 (10) + row 2 (70)
        //  -> (0.5*10 + 70) / 1.5 = 50.
        assert_eq!(out.get_pixel(0, 1), &Rgb([50, 0, 0]));
        assert_eq!(out.get_pixel(1, 1), &Rgb([50, 0, 0]));
    }

    /// Écrit à la main un TIFF minimal (LE, RGB 8 bits, non compressé, une
    /// bande par ligne — même structure que les cartes NASA). Fixture de
    /// test déterministe, indépendante de tout encodeur tiers.
    fn write_test_tiff(path: &Path, w: u32, h: u32, rows: &[u8]) {
        assert_eq!(rows.len(), (w * h * 3) as usize);
        let strip_bytes = (w * 3) as u32;

        // En-tête : « II », version 42, IFD à l'offset 8.
        let mut f = Vec::new();
        f.extend_from_slice(b"II");
        f.extend_from_slice(&42u16.to_le_bytes());
        f.extend_from_slice(&8u32.to_le_bytes());

        // 9 entrées IFD (12 octets chacune), triées par tag.
        let ifd: [(u16, u16, u32, u32); 9] = [
            (256, 3, 1, w),                     // ImageWidth (SHORT)
            (257, 3, 1, h),                     // ImageLength (SHORT)
            (258, 3, 3, 122),                  // BitsPerSample -> [8,8,8]
            (259, 3, 1, 1),                     // Compression = none
            (262, 3, 1, 2),                     // Photometric = RGB
            (273, 4, h, 128),                   // StripOffsets -> tableau
            (277, 3, 1, 3),                     // SamplesPerPixel
            (278, 3, 1, 1),                     // RowsPerStrip = 1
            (279, 4, h, 128 + 4 * h as u32),    // StripByteCounts -> tableau
        ];
        f.extend_from_slice(&(ifd.len() as u16).to_le_bytes());
        for (tag, ty, count, val) in ifd {
            f.extend_from_slice(&tag.to_le_bytes());
            f.extend_from_slice(&ty.to_le_bytes());
            f.extend_from_slice(&count.to_le_bytes());
            f.extend_from_slice(&val.to_le_bytes());
        }
        f.extend_from_slice(&0u32.to_le_bytes()); // pas d'IFD suivante

        // Données hors IFD.
        assert_eq!(f.len(), 122);
        for v in [8u16, 8, 8] {
            f.extend_from_slice(&v.to_le_bytes()); // BitsPerSample
        }
        assert_eq!(f.len(), 128);
        let data_at = 128 + 8 * (h as usize); // 2 tableaux de h u32
        for r in 0..(h as usize) {
            let off = (data_at + r * (strip_bytes as usize)) as u32;
            f.extend_from_slice(&off.to_le_bytes());
        }
        for _ in 0..h {
            f.extend_from_slice(&strip_bytes.to_le_bytes());
        }
        assert_eq!(f.len(), data_at);
        f.extend_from_slice(rows);

        std::fs::write(path, f).unwrap();
    }

    #[test]
    fn end_to_end_small_tiff() {
        // Génère un TIFF 4x2 (écrit à la main : voir write_test_tiff),
        // le convertit en 2x1 (PNG, sans perte), puis relit.
        let dir = std::env::temp_dir().join("tiff2map-test");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("in.tif");
        let dst = dir.join("out.png");

        let mut flat = Vec::new();
        for y in 0..2u32 {
            for x in 0..4u32 {
                let v = (10 + 10 * (x + 4 * y)) as u8;
                flat.extend_from_slice(&[v, 0, 0]);
            }
        }
        write_test_tiff(&src, 4, 2, &flat);

        convert(&src, &dst, 2).unwrap();

        let out = image::open(&dst).unwrap();
        let out = out.to_rgb8();
        assert_eq!((out.width(), out.height()), (2, 1));
        // Mêmes moyennes que le premier test.
        assert_eq!(out.get_pixel(0, 0), &Rgb([35, 0, 0]));
        assert_eq!(out.get_pixel(1, 0), &Rgb([55, 0, 0]));
    }
}
