//! Placing pictures that were decoded elsewhere. Folio decodes pictures only in the limited
//! extractor child (ADR-0034, ADR-0037); this crate receives 8-bit RGBA samples and never parses
//! a picture file. It splits samples into colour and alpha for PDF, and writes a plain PNG of the
//! same samples for Word and the web page.

use miniz_oxide::deflate::compress_to_vec_zlib;

use crate::zip::crc32;
use crate::Picture;

/// A picture's samples as PDF wants them: colours per pixel (1 grey or 3 RGB), the colour samples,
/// and the alpha samples when any pixel is not fully opaque.
pub struct Planes {
    pub colors: u8,
    pub color: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
}

/// The picture as shown in the paper: cropped, mirrored, then turned clockwise (Picture Format,
/// wave 17). The decoded original is untouched; PDF and the web page draw this copy, Word gets
/// the original with the crop and turn as its own picture settings.
pub fn shown(p: &Picture, l: &crate::model::PictureLayout) -> Picture {
    if !l.transforms() {
        return p.clone();
    }
    let (sw, src) = (p.width() as usize, p.rgba());
    let (x0, y0, w, h) = l.crop_rect(p.width(), p.height());
    let (x0, y0, w, h) = (x0 as usize, y0 as usize, w as usize, h as usize);
    let (ow, oh) = if l.sideways() { (h, w) } else { (w, h) };
    let mut out = vec![0u8; ow * oh * 4];
    for y in 0..h {
        for x in 0..w {
            let s = ((y0 + y) * sw + x0 + x) * 4;
            // Mirrored within the cropped picture first, then turned.
            let fx = if l.flip_h { w - 1 - x } else { x };
            let fy = if l.flip_v { h - 1 - y } else { y };
            let (dx, dy) = match l.rotate {
                90 => (h - 1 - fy, fx),
                180 => (w - 1 - fx, h - 1 - fy),
                270 => (fy, w - 1 - fx),
                _ => (fx, fy),
            };
            let d = (dy * ow + dx) * 4;
            out[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    Picture::new(ow as u32, oh as u32, out).unwrap_or_else(|| p.clone())
}

pub fn planes(p: &Picture) -> Planes {
    let px = p.rgba().as_chunks::<4>().0.iter();
    let grey = px.clone().all(|c| c[0] == c[1] && c[1] == c[2]);
    let opaque = px.clone().all(|c| c[3] == 255);
    let colors: u8 = if grey { 1 } else { 3 };
    let n = (p.width() as usize) * (p.height() as usize);
    let mut color = Vec::with_capacity(n * colors as usize);
    let mut alpha = (!opaque).then(|| Vec::with_capacity(n));
    for c in px {
        if grey {
            color.push(c[0]);
        } else {
            color.extend_from_slice(&c[..3]);
        }
        if let Some(a) = alpha.as_mut() {
            a.push(c[3]);
        }
    }
    Planes { colors, color, alpha }
}

/// A PNG of the picture's samples (grey or RGB, with alpha only when it is used), written here
/// from pixels already decoded in the child: the original file is never copied into the paper.
pub fn encode_png(p: &Picture) -> Vec<u8> {
    let pl = planes(p);
    let per = pl.colors as usize + pl.alpha.is_some() as usize;
    let color_type: u8 = match (pl.colors, pl.alpha.is_some()) {
        (1, false) => 0,
        (1, true) => 4,
        (_, false) => 2,
        (_, true) => 6,
    };
    let (w, h) = (p.width() as usize, p.height() as usize);
    let stride = w * per;
    // Filter type 2 ("up") on every row: simple and compresses drawings and charts well.
    let mut raw = Vec::with_capacity(h * (stride + 1));
    let mut prev = vec![0u8; stride];
    let mut row = vec![0u8; stride];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let c = pl.colors as usize;
            row[x * per..x * per + c].copy_from_slice(&pl.color[i * c..i * c + c]);
            if let Some(a) = &pl.alpha {
                row[x * per + c] = a[i];
            }
        }
        raw.push(2);
        raw.extend(row.iter().zip(&prev).map(|(v, u)| v.wrapping_sub(*u)));
        std::mem::swap(&mut prev, &mut row);
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&p.width().to_be_bytes());
    ihdr.extend_from_slice(&p.height().to_be_bytes());
    ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &compress_to_vec_zlib(&raw, 6));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let n =
            (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        s.push(A[(n >> 18) as usize & 63] as char);
        s.push(A[(n >> 12) as usize & 63] as char);
        s.push(if ch.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if ch.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    s
}

/// Display size in points, fitting `max_w` × `max_h` and treating pixels as 96 per inch.
pub fn fit_points(w: u32, h: u32, max_w: f64, max_h: f64) -> (f64, f64) {
    let (w, h) = (w.max(1) as f64 * 0.75, h.max(1) as f64 * 0.75);
    let k = (max_w / w).min(max_h / h).min(1.0);
    (w * k, h * k)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn planes_keep_grey_colour_and_alpha_only_when_used() {
        let grey = Picture::new(2, 1, vec![10, 10, 10, 255, 20, 20, 20, 255]).expect("p");
        let g = planes(&grey);
        assert_eq!((g.colors, g.color, g.alpha), (1, vec![10, 20], None));
        let rgba = Picture::new(1, 1, vec![1, 2, 3, 4]).expect("p");
        let c = planes(&rgba);
        assert_eq!((c.colors, c.color, c.alpha), (3, vec![1, 2, 3], Some(vec![4])));
        assert!(Picture::new(2, 2, vec![0; 15]).is_none(), "wrong length refused");
        let png = encode_png(&rgba);
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(png[25], 6, "RGBA colour type");
    }
}
