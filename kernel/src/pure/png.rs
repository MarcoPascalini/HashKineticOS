// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Bounded PNG decoder for application icons and thumbnails (8-bit grey/RGB/palette/grey+alpha/RGBA,
//! non-interlaced, at most 2048x2048). Output pixels are 0xAARRGGBB. CRCs are not trusted for
//! safety; every length and index is bounds-checked and malformed input returns None.
use alloc::vec::Vec;
pub const MAX_DIM: usize = 2048;
pub const MAX_ENCODE_DIM: usize = 4096;

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn png_crc32(ty: &[u8], body: &[u8]) -> u32 {
    let crc = crc32_update(0xFFFF_FFFF, ty);
    crc32_update(crc, body) ^ 0xFFFF_FFFF
}

fn write_chunk(out: &mut Vec<u8>, ty: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(ty);
    out.extend_from_slice(body);
    out.extend_from_slice(&png_crc32(ty, body).to_be_bytes());
}

/// Bounded 8-bit RGB PNG encoder (color type 2, filter None, zlib level 1) with IEEE CRC-32.
/// Returns `None` on invalid dimensions, mismatched buffer length, or allocation failure.
pub fn encode_rgb(w: usize, h: usize, rgb: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > MAX_ENCODE_DIM || h > MAX_ENCODE_DIM {
        return None;
    }
    let expected = w.checked_mul(h)?.checked_mul(3)?;
    if rgb.len() != expected {
        return None;
    }
    let stride = w.checked_mul(3)?;
    let raw_len = stride.checked_add(1)?.checked_mul(h)?;
    let mut raw = Vec::new();
    raw.try_reserve_exact(raw_len).ok()?;
    for y in 0..h {
        raw.push(0u8);
        raw.extend_from_slice(&rgb[y * stride..(y + 1) * stride]);
    }
    let idat = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 1);
    let mut out = Vec::new();
    let approx = 8usize.saturating_add(25).saturating_add(12).saturating_add(idat.len()).saturating_add(12);
    out.try_reserve_exact(approx).ok()?;
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&(w as u32).to_be_bytes());
    ihdr[4..8].copy_from_slice(&(h as u32).to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 2; // RGB
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &idat);
    write_chunk(&mut out, b"IEND", &[]);
    Some(out)
}

/// Validate a PNG stream's signature, chunk structure, CRC-32s, IHDR, IDAT presence, and IEND.
/// Returns `(width, height, color_type)` for valid PNGs up to `MAX_ENCODE_DIM`.
pub fn inspect_png(d: &[u8]) -> Option<(usize, usize, u8)> {
    if d.len() < 8 || &d[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let (mut i, mut w, mut h, mut ct) = (8usize, 0usize, 0usize, 0u8);
    let (mut hdr, mut has_idat, mut has_iend) = (false, false, false);
    while i < d.len() {
        let len = u32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?) as usize;
        let ty = d.get(i + 4..i + 8)?;
        let body_end = i.checked_add(8)?.checked_add(len)?;
        let crc_end = body_end.checked_add(4)?;
        let body = d.get(i + 8..body_end)?;
        let stored_crc = u32::from_be_bytes(d.get(body_end..crc_end)?.try_into().ok()?);
        if stored_crc != png_crc32(ty, body) {
            return None;
        }
        i = crc_end;
        match ty {
            b"IHDR" => {
                if body.len() != 13 || hdr {
                    return None;
                }
                hdr = true;
                w = u32::from_be_bytes(body[0..4].try_into().ok()?) as usize;
                h = u32::from_be_bytes(body[4..8].try_into().ok()?) as usize;
                ct = body[9];
                if w == 0
                    || h == 0
                    || w > MAX_ENCODE_DIM
                    || h > MAX_ENCODE_DIM
                    || body[8] != 8
                    || !matches!(ct, 0 | 2 | 3 | 4 | 6)
                    || body[10] != 0
                    || body[11] != 0
                    || body[12] != 0
                {
                    return None;
                }
            }
            b"IDAT" => {
                if !hdr {
                    return None;
                }
                has_idat = true;
            }
            b"IEND" => {
                if !hdr || !body.is_empty() {
                    return None;
                }
                has_iend = true;
                break;
            }
            _ => {
                if !hdr {
                    return None;
                }
            }
        }
    }
    if hdr && has_idat && has_iend {
        Some((w, h, ct))
    } else {
        None
    }
}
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
    scale_rect(w, h, px, n, n)
}

/// Box-filter scale of an ARGB image to a `tw x th` rectangle (premultiplied averaging).
pub fn scale_rect(w: usize, h: usize, px: &[u32], tw: usize, th: usize) -> Vec<u32> {
    let mut o = Vec::with_capacity(tw.saturating_mul(th));
    if w == 0 || h == 0 || tw == 0 || th == 0 || px.len() < w.saturating_mul(h) {
        return o;
    }
    for oy in 0..th {
        for ox in 0..tw {
            let (x0, x1, y0, y1) = (
                ox * w / tw,
                ((ox + 1) * w / tw).max(ox * w / tw + 1),
                oy * h / th,
                ((oy + 1) * h / th).max(oy * h / th + 1),
            );
            let (mut s, mut cnt) = ([0u64; 4], 0u64);
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let p = px[y * w + x];
                    let a = (p >> 24) as u64;
                    s[0] += a;
                    s[1] += ((p >> 16) & 255) as u64 * a;
                    s[2] += ((p >> 8) & 255) as u64 * a;
                    s[3] += (p & 255) as u64 * a;
                    cnt += 1;
                }
            }
            let a = (s[0] / cnt.max(1)) as u32;
            let d = s[0].max(1);
            o.push(a << 24 | ((s[1] / d) as u32) << 16 | ((s[2] / d) as u32) << 8 | (s[3] / d) as u32);
        }
    }
    o
}

/// Scale an ARGB image preserving aspect ratio so its longest side is at most `max_dim`.
pub fn scale_aspect(w: usize, h: usize, px: &[u32], max_dim: usize) -> Option<(usize, usize, Vec<u32>)> {
    if w == 0 || h == 0 || max_dim == 0 || px.len() != w.checked_mul(h)? {
        return None;
    }
    let scale = w.max(h).max(max_dim);
    let tw = (w.saturating_mul(max_dim) / scale).max(1);
    let th = (h.saturating_mul(max_dim) / scale).max(1);
    Some((tw, th, scale_rect(w, h, px, tw, th)))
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
    #[test] fn encode_rgb_roundtrip_and_inspect() {
        let rgb = [
            255, 0, 0,  0, 255, 0,  0, 0, 255,
            10, 20, 30, 40, 50, 60, 70, 80, 90,
        ];
        let bytes = encode_rgb(3, 2, &rgb).expect("encode 3x2");
        assert_eq!(inspect_png(&bytes), Some((3, 2, 2)));
        let (w, h, px) = decode(&bytes).expect("decode 3x2");
        assert_eq!((w, h), (3, 2));
        assert_eq!(px, [0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFF0A141E, 0xFF28323C, 0xFF46505A]);
        // Corrupt a CRC byte -> inspect_png must reject
        let mut bad = bytes.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        assert!(inspect_png(&bad).is_none());
        // Invalid dimensions / length rejected
        assert!(encode_rgb(0, 1, &[]).is_none());
        assert!(encode_rgb(2, 2, &[0u8; 3]).is_none());
        assert!(encode_rgb(MAX_ENCODE_DIM + 1, 1, &[]).is_none());
        // Region-sized capture (632x400) encodes and passes inspect_png
        let big = alloc::vec![0x5Au8; 632 * 400 * 3];
        let big_png = encode_rgb(632, 400, &big).expect("encode 632x400");
        assert_eq!(inspect_png(&big_png), Some((632, 400, 2)));
    }
}
