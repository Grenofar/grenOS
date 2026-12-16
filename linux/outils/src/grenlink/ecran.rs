//! « Voir l'écran » : une image de tout l'écran X, réduite et en JPEG, pour
//! le téléphone. Le téléphone en redemande une toutes les secondes environ.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

/// L'écran entier en JPEG, au plus `largeur` pixels de large.
pub fn capture_jpeg(largeur: u32, qualite: u8) -> Result<Vec<u8>, String> {
    let (c, n) = x11rb::connect(None).map_err(|e| format!("pas d'écran X : {e}"))?;
    let ecran = &c.setup().roots[n];
    let (l, h) = (ecran.width_in_pixels, ecran.height_in_pixels);
    let image = c
        .get_image(ImageFormat::Z_PIXMAP, ecran.root, 0, 0, l, h, u32::MAX)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?;
    let profondeur = image.depth;
    let bpp = c
        .setup()
        .pixmap_formats
        .iter()
        .find(|f| f.depth == profondeur)
        .map(|f| f.bits_per_pixel)
        .unwrap_or(32);
    if bpp != 32 {
        return Err(format!("format d'écran non pris en charge ({bpp} bits par pixel)"));
    }
    let (rgb, l2, h2) = reduire_bgrx(&image.data, l as usize, h as usize, largeur.max(160) as usize);
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, qualite)
        .encode(&rgb, l2 as u16, h2 as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(jpeg)
}

/// BGRX (X11, petit-boutiste) vers RGB, réduit par moyenne de blocs.
pub fn reduire_bgrx(data: &[u8], l: usize, h: usize, largeur_max: usize) -> (Vec<u8>, usize, usize) {
    let l2 = l.min(largeur_max).max(1);
    let h2 = ((h as u64 * l2 as u64) / l.max(1) as u64).max(1) as usize;
    let mut sortie = Vec::with_capacity(l2 * h2 * 3);
    for y in 0..h2 {
        let y0 = y * h / h2;
        let y1 = ((y + 1) * h / h2).max(y0 + 1).min(h);
        for x in 0..l2 {
            let x0 = x * l / l2;
            let x1 = ((x + 1) * l / l2).max(x0 + 1).min(l);
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for yy in y0..y1 {
                let ligne = yy * l * 4;
                for xx in x0..x1 {
                    let p = ligne + xx * 4;
                    if p + 2 < data.len() {
                        b += data[p] as u32;
                        g += data[p + 1] as u32;
                        r += data[p + 2] as u32;
                        n += 1;
                    }
                }
            }
            let n = n.max(1);
            sortie.extend_from_slice(&[(r / n) as u8, (g / n) as u8, (b / n) as u8]);
        }
    }
    (sortie, l2, h2)
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn reduction() {
        // 4×2 : deux blocs 2×2, l'un rouge, l'autre bleu.
        let mut d = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                d.extend_from_slice(if x < 2 { &[0, 0, 255, 0] } else { &[255, 0, 0, 0] });
            }
        }
        let (rgb, l, h) = reduire_bgrx(&d, 4, 2, 2);
        assert_eq!((l, h), (2, 1));
        assert_eq!(rgb, vec![255, 0, 0, 0, 0, 255]);
        // Pas d'agrandissement.
        let (_, l, h) = reduire_bgrx(&d, 4, 2, 1000);
        assert_eq!((l, h), (4, 2));
    }
}
