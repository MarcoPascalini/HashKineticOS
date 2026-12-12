// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Minimal bounded QOI image decoder (qoiformat.org spec) for built-in wallpapers; output 0xRRGGBB.
use alloc::vec::Vec;
pub fn decode(d: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
    if d.len() < 22 || &d[..4] != b"qoif" { return None; }
    let w = u32::from_be_bytes(d[4..8].try_into().ok()?) as usize; let h = u32::from_be_bytes(d[8..12].try_into().ok()?) as usize;
    if w == 0 || h == 0 || w > 8192 || h > 8192 { return None; }
    let n = w * h; let mut out = Vec::with_capacity(n);
    let mut idx = [[0u8; 4]; 64]; let mut p = [0u8, 0, 0, 255]; let mut i = 14; let end = d.len() - 8;
    while out.len() < n {
        if i >= end { return None; }
        let b = d[i]; i += 1;
        let mut run = 1usize;
        match b {
            0xFE => { if i + 3 > end { return None; } p[0] = d[i]; p[1] = d[i + 1]; p[2] = d[i + 2]; i += 3; }
            0xFF => { if i + 4 > end { return None; } p.copy_from_slice(&d[i..i + 4]); i += 4; }
            _ => match b >> 6 {
                0 => p = idx[b as usize],
                1 => { p[0] = p[0].wrapping_add((b >> 4 & 3).wrapping_sub(2)); p[1] = p[1].wrapping_add((b >> 2 & 3).wrapping_sub(2)); p[2] = p[2].wrapping_add((b & 3).wrapping_sub(2)); }
                2 => { if i >= end { return None; } let dg = (b & 63).wrapping_sub(32); let b2 = d[i]; i += 1;
                       p[0] = p[0].wrapping_add(dg.wrapping_add(b2 >> 4).wrapping_sub(8)); p[1] = p[1].wrapping_add(dg); p[2] = p[2].wrapping_add(dg.wrapping_add(b2 & 15).wrapping_sub(8)); }
                _ => run = (b & 63) as usize + 1,
            },
        }
        let hsh = (p[0] as usize * 3 + p[1] as usize * 5 + p[2] as usize * 7 + p[3] as usize * 11) % 64; idx[hsh] = p;
        let c = (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
        for _ in 0..run.min(n - out.len()) { out.push(c); }
    }
    Some((w, h, out))
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn decodes_rgb_run_diff_and_rejects_truncation() {
        // 2x2: RGB(10,20,30), run x1, DIFF(+1,0,-1), INDEX back to first colour.
        let mut f = b"qoif".to_vec(); f.extend(2u32.to_be_bytes()); f.extend(2u32.to_be_bytes()); f.extend([3, 0]);
        let h0 = (10 * 3 + 20 * 5 + 30 * 7 + 255 * 11) % 64;
        f.extend([0xFE, 10, 20, 30, 0xC0, 0x40 | 3 << 4 | 2 << 2 | 1, h0 as u8]); f.extend([0, 0, 0, 0, 0, 0, 0, 1]);
        let (w, h, px) = decode(&f).unwrap();
        assert_eq!((w, h), (2, 2)); assert_eq!(px, [0x0A141E, 0x0A141E, 0x0B141D, 0x0A141E]);
        assert!(decode(&f[..16]).is_none()); assert!(decode(b"nope").is_none());
    }
}
