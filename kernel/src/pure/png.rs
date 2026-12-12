// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Bounded PNG decoder for application icons (8-bit grey/RGB/palette/grey+alpha/RGBA,
//! non-interlaced, at most 512x512). Output pixels are 0xAARRGGBB. CRCs are not trusted for
//! safety; every length and index is bounds-checked and malformed input returns None.
use alloc::vec::Vec;
pub const MAX_DIM: usize = 512;
pub fn decode(d: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
    if d.len() < 8 || &d[..8] != b"\x89PNG\r\n\x1a\n" { return None; }
    let (mut i, mut w, mut h, mut ct) = (8usize, 0usize, 0usize, 0u8);
    let mut pal: Vec<[u8; 4]> = Vec::new(); let mut idat = Vec::new(); let mut hdr = false;
    loop {
        let len = u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?) as usize;
        let ty = d.get(i + 4..i + 8)?; let body = d.get(i + 8..i.checked_add(8)?.checked_add(len)?)?;
        i = i + 12 + len;
        match ty {
            b"IHDR" => {
                if body.len() != 13 || hdr { return None; } hdr = true;
                w = u32::from_be_bytes(body[0..4].try_into().ok()?) as usize; h = u32::from_be_bytes(body[4..8].try_into().ok()?) as usize;
                ct = body[9];
                if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || body[8] != 8 || !matches!(ct, 0 | 2 | 3 | 4 | 6) || body[10] != 0 || body[11] != 0 || body[12] != 0 { return None; }
            }
            b"PLTE" => { if body.len() % 3 != 0 || body.len() > 768 { return None; } pal = body.chunks(3).map(|c| [c[0], c[1], c[2], 255]).collect(); }
            b"tRNS" if ct == 3 => { for (k, a) in body.iter().enumerate() { if let Some(p) = pal.get_mut(k) { p[3] = *a; } } }
            b"IDAT" => { if !hdr || idat.len() + body.len() > 4 << 20 { return None; } idat.extend_from_slice(body); }
            b"IEND" => break,
            _ => { if !hdr && ty != b"IHDR" { return None; } }
        }
    }
    if !hdr || (ct == 3 && pal.is_empty()) { return None; }
    let bpp = match ct { 0 => 1, 2 => 3, 3 => 1, 4 => 2, _ => 4 };
    let stride = w * bpp; let need = (stride + 1) * h;
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, need).ok()?;
    if raw.len() != need { return None; }
    let mut cur = alloc::vec![0u8; stride]; let mut prev = alloc::vec![0u8; stride]; let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= bpp { cur[x - bpp] as i16 } else { 0 }; let b = prev[x] as i16; let c = if x >= bpp { prev[x - bpp] as i16 } else { 0 };
            let pred = match row[0] { 0 => 0, 1 => a, 2 => b, 3 => (a + b) / 2, 4 => { let p = a + b - c; let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs()); if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c } } _ => return None };
            cur[x] = row[1 + x].wrapping_add(pred as u8);
        }
        for px in cur.chunks(bpp) {
            let [r, g, b, a] = match ct { 0 => [px[0], px[0], px[0], 255], 2 => [px[0], px[1], px[2], 255], 3 => *pal.get(px[0] as usize)?, 4 => [px[0], px[0], px[0], px[1]], _ => [px[0], px[1], px[2], px[3]] };
            out.push((a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32);
        }
        core::mem::swap(&mut cur, &mut prev);
    }
    Some((w, h, out))
}
/// Box-filter scale of an ARGB image to an n x n square (premultiplied averaging).
pub fn scale(w: usize, h: usize, px: &[u32], n: usize) -> Vec<u32> {
    let mut o = Vec::with_capacity(n * n);
    for oy in 0..n { for ox in 0..n {
        let (x0, x1, y0, y1) = (ox * w / n, ((ox + 1) * w / n).max(ox * w / n + 1), oy * h / n, ((oy + 1) * h / n).max(oy * h / n + 1));
        let (mut s, mut cnt) = ([0u32; 4], 0u32);
        for y in y0..y1.min(h) { for x in x0..x1.min(w) { let p = px[y * w + x]; let a = p >> 24; s[0] += a; s[1] += (p >> 16 & 255) * a; s[2] += (p >> 8 & 255) * a; s[3] += (p & 255) * a; cnt += 1; } }
        let a = s[0] / cnt.max(1); let d = s[0].max(1);
        o.push(a << 24 | (s[1] / d) << 16 | (s[2] / d) << 8 | s[3] / d);
    } }
    o
}
#[cfg(test)] mod tests {
    use super::*;
    fn chunk(o: &mut Vec<u8>, t: &[u8], b: &[u8]) { o.extend((b.len() as u32).to_be_bytes()); o.extend(t); o.extend(b); o.extend([0; 4]); }
    fn png(w: u32, h: u32, ct: u8, raw: &[u8]) -> Vec<u8> {
        let mut o = b"\x89PNG\r\n\x1a\n".to_vec(); let mut ih = Vec::new(); ih.extend(w.to_be_bytes()); ih.extend(h.to_be_bytes()); ih.extend([8, ct, 0, 0, 0]);
        chunk(&mut o, b"IHDR", &ih); chunk(&mut o, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(raw, 6)); chunk(&mut o, b"IEND", &[]); o
    }
    #[test] fn decodes_rgba_with_filters() {
        // 2x2 RGBA: row0 filter None, row1 filter Up (adds row above)
        let raw = [0, 255, 0, 0, 255, 0, 0, 255, 128, 2, 0, 0, 0, 0, 0, 255, 0, 127];
        let (w, h, p) = decode(&png(2, 2, 6, &raw)).unwrap();
        assert_eq!((w, h), (2, 2)); assert_eq!(p, [0xFFFF0000, 0x800000FF, 0xFFFF0000, 0xFF00FFFF]);
    }
    #[test] fn rejects_malformed() {
        assert!(decode(b"notapng").is_none());
        assert!(decode(&png(2, 2, 6, &[0; 5])).is_none()); // short image data
        assert!(decode(&png(4096, 1, 6, &[0; 16385])).is_none()); // too large
        let mut t = png(1, 1, 2, &[0, 1, 2, 3]); t.truncate(30); assert!(decode(&t).is_none());
        assert!(decode(&png(1, 1, 2, &[9, 1, 2, 3])).is_none()); // bad filter
    }
    #[test] fn scale_keeps_colour() { assert_eq!(scale(2, 2, &[0xFF102030; 4], 1), [0xFF102030]); }
}
