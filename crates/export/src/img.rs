//! Just enough image reading to place pictures: sizes of JPEG and PNG files, PNG chunk access
//! for PDF embedding, and base64 for HTML.

/// Pixel width and height.
pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    png_header(bytes)
        .map(|h| (h.width, h.height))
        .or_else(|| jpeg_info(bytes).map(|j| (j.width, j.height)))
}

pub struct JpegInfo {
    pub width: u32,
    pub height: u32,
    pub components: u8,
}

/// Width, height and colour components from a JPEG's start-of-frame marker.
pub fn jpeg_info(b: &[u8]) -> Option<JpegInfo> {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        // SOF0–SOF15 except DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&m) && m != 0xC4 && m != 0xC8 && m != 0xCC {
            let s = i + 4;
            if s + 6 > b.len() {
                return None;
            }
            let height = u16::from_be_bytes([b[s + 1], b[s + 2]]) as u32;
            let width = u16::from_be_bytes([b[s + 3], b[s + 4]]) as u32;
            return Some(JpegInfo {
                width,
                height,
                components: b[s + 5],
            });
        }
        i += 2 + len;
    }
    None
}

pub struct PngHeader {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub color_type: u8,
    pub interlace: u8,
}

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

pub fn png_header(b: &[u8]) -> Option<PngHeader> {
    if b.len() < 33 || b[..8] != PNG_SIG || &b[12..16] != b"IHDR" {
        return None;
    }
    let u = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    Some(PngHeader {
        width: u(16),
        height: u(20),
        bit_depth: b[24],
        color_type: b[25],
        interlace: b[28],
    })
}

/// The concatenated IDAT data (a zlib stream) and the palette, if any.
pub fn png_chunks(b: &[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    if b.len() < 8 || b[..8] != PNG_SIG {
        return None;
    }
    let mut i = 8;
    let mut idat = Vec::new();
    let mut plte = None;
    while i + 8 <= b.len() {
        let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let ty = &b[i + 4..i + 8];
        let data = b.get(i + 8..i + 8 + len)?;
        match ty {
            b"IDAT" => idat.extend_from_slice(data),
            b"PLTE" => plte = Some(data.to_vec()),
            b"IEND" => break,
            _ => {}
        }
        i += 12 + len;
    }
    (!idat.is_empty()).then_some((idat, plte))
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
}
