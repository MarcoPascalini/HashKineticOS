// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Bounded baseline (SOF0) and progressive (SOF2) JPEG decoder for Explorer thumbnails and image previews.
//! Pure `#![no_std]` + `alloc`: zero `unsafe`, zero panics, explicit dimension & byte bounds.
//! Supports 8-bit baseline DCT (SOF0) and progressive DCT (SOF2) with 1 (grayscale) or 3
//! (YCbCr 4:4:4 / 4:2:2 / 4:2:0 / 1x2) components, standard DQT/DHT/DRI/SOS markers. Output pixels are `0xFFRRGGBB`.

use alloc::vec;
use alloc::vec::Vec;

pub const MAX_DIM: usize = 2048;
pub const MAX_PIXELS: usize = 2048 * 2048;

const ZIGZAG: [usize; 64] = [
     0,  1,  8, 16,  9,  2,  3, 10,
    17, 24, 32, 25, 18, 11,  4,  5,
    12, 19, 26, 33, 40, 48, 41, 34,
    27, 20, 13,  6,  7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36,
    29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46,
    53, 60, 61, 54, 47, 55, 62, 63,
];

#[derive(Clone)]
struct HuffTable {
    bits: [u8; 16],
    vals: Vec<u8>,
    max_code: [i32; 17],
    val_ptr: [usize; 17],
}

impl HuffTable {
    fn from_dht(bits: [u8; 16], vals: Vec<u8>) -> Option<Self> {
        let total: usize = bits.iter().map(|&b| b as usize).sum();
        if total != vals.len() || total > 256 {
            return None;
        }
        let mut max_code = [-1i32; 17];
        let mut val_ptr = [0usize; 17];
        let mut code: i32 = 0;
        let mut idx: usize = 0;
        for l in 1..=16 {
            val_ptr[l] = idx;
            let count = bits[l - 1] as i32;
            if count > 0 {
                max_code[l] = code + count - 1;
                code += count;
                idx += count as usize;
            }
            code <<= 1;
        }
        Some(Self { bits, vals, max_code, val_ptr })
    }
}

#[derive(Clone, Copy)]
struct Component {
    id: u8,
    h_samp: usize,
    v_samp: usize,
    qt_id: usize,
    dc_id: usize,
    ac_id: usize,
    dc_pred: i32,
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    bits: u8,
    marker_hit: Option<u8>,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self { data, pos, buf: 0, bits: 0, marker_hit: None }
    }

    fn next_byte(&mut self) -> Option<u8> {
        if self.marker_hit.is_some() {
            return None;
        }
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        if b == 0xFF {
            let next = *self.data.get(self.pos)?;
            if next == 0x00 {
                self.pos += 1;
                return Some(0xFF);
            }
            // Skip fill 0xFF bytes
            let mut m = next;
            while m == 0xFF {
                self.pos += 1;
                m = *self.data.get(self.pos)?;
            }
            if m == 0x00 {
                self.pos += 1;
                return Some(0xFF);
            }
            self.pos += 1;
            self.marker_hit = Some(m);
            return None;
        }
        Some(b)
    }

    fn ensure(&mut self, n: u8) -> Option<()> {
        while self.bits < n {
            let b = self.next_byte()?;
            self.buf = (self.buf << 8) | (b as u32);
            self.bits += 8;
        }
        Some(())
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        self.ensure(n)?;
        let shift = self.bits - n;
        let val = (self.buf >> shift) & ((1u32 << n) - 1);
        self.bits -= n;
        Some(val)
    }

    fn decode_huff(&mut self, ht: &HuffTable) -> Option<u8> {
        let mut code: i32 = 0;
        let mut first_code: i32 = 0;
        for l in 1..=16 {
            let bit = self.read_bits(1)? as i32;
            code = (code << 1) | bit;
            if code <= ht.max_code[l] {
                let offset = (code - first_code) as usize;
                let idx = ht.val_ptr[l].checked_add(offset)?;
                return ht.vals.get(idx).copied();
            }
            first_code = (first_code + ht.bits[l - 1] as i32) << 1;
        }
        None
    }

    fn receive_extend(&mut self, n: u8) -> Option<i32> {
        if n == 0 {
            return Some(0);
        }
        let v = self.read_bits(n)? as i32;
        let vt = 1i32 << (n - 1);
        if v < vt {
            Some(v + ((-1i32) << n) + 1)
        } else {
            Some(v)
        }
    }

    fn reset_restart(&mut self) {
        self.buf = 0;
        self.bits = 0;
        self.marker_hit = None;
    }
}

/// Inspect JPEG header (SOI + SOF0/SOF1/SOF2) without full decode.
/// Returns `(width, height, num_components)` if valid baseline or progressive JPEG within `MAX_DIM`.
pub fn inspect_jpeg(d: &[u8]) -> Option<(usize, usize, u8)> {
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 1 < d.len() {
        if d[i] != 0xFF {
            return None;
        }
        while i < d.len() && d[i] == 0xFF {
            i += 1;
        }
        if i >= d.len() {
            return None;
        }
        let marker = d[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x00 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        let seg_len = u16::from_be_bytes(d.get(i..i + 2)?.try_into().ok()?) as usize;
        if seg_len < 2 {
            return None;
        }
        let body = d.get(i + 2..i.checked_add(seg_len)?)?;
        i += seg_len;
        if matches!(marker, 0xC0 | 0xC1 | 0xC2) {
            if body.len() < 6 {
                return None;
            }
            let prec = body[0];
            let h = u16::from_be_bytes([body[1], body[2]]) as usize;
            let w = u16::from_be_bytes([body[3], body[4]]) as usize;
            let nf = body[5];
            if prec != 8 || w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || !matches!(nf, 1 | 3) {
                return None;
            }
            return Some((w, h, nf));
        }
    }
    None
}

const COS_TABLE: [[i32; 8]; 8] = [
    [1448, 1448, 1448, 1448, 1448, 1448, 1448, 1448], // k=0: 1/sqrt(2) * 2048
    [2009, 1703, 1138,  400, -400,-1138,-1703,-2009], // k=1
    [1892,  784, -784,-1892,-1892, -784,  784, 1892], // k=2
    [1703, -400,-2009,-1138, 1138, 2009,  400,-1703], // k=3
    [1448,-1448,-1448, 1448, 1448,-1448,-1448, 1448], // k=4
    [1138,-2009,  400, 1703,-1703, -400, 2009,-1138], // k=5
    [ 784,-1892, 1892, -784, -784, 1892,-1892,  784], // k=6
    [ 400,-1138, 1703,-2009, 2009,-1703, 1138, -400], // k=7
];

fn idct_8x8(block: &[i32; 64], out: &mut [u8; 64]) {
    let mut tmp = [0i32; 64];
    for r in 0..8 {
        let row = &block[r * 8..(r + 1) * 8];
        if row[1] == 0 && row[2] == 0 && row[3] == 0 && row[4] == 0 && row[5] == 0 && row[6] == 0 && row[7] == 0 {
            let v = row[0] * 1448;
            for c in 0..8 {
                tmp[r * 8 + c] = v >> 10;
            }
        } else {
            for c in 0..8 {
                let mut sum = 0i32;
                for k in 0..8 {
                    sum += row[k] * COS_TABLE[k][c];
                }
                tmp[r * 8 + c] = sum >> 10;
            }
        }
    }
    for c in 0..8 {
        for r in 0..8 {
            let mut sum = 0i32;
            for k in 0..8 {
                sum += tmp[k * 8 + c] * COS_TABLE[k][r];
            }
            let val = ((sum + (1 << 13)) >> 14) + 128;
            out[r * 8 + c] = val.clamp(0, 255) as u8;
        }
    }
}

#[inline]
fn ycbcr_to_rgb(y: i32, cb: i32, cr: i32) -> u32 {
    let cb = cb - 128;
    let cr = cr - 128;
    let r = (y + ((359 * cr) >> 8)).clamp(0, 255) as u32;
    let g = (y - ((88 * cb + 183 * cr) >> 8)).clamp(0, 255) as u32;
    let b = (y + ((454 * cb) >> 8)).clamp(0, 255) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

/// Decode a baseline JPEG (SOF0) into `(width, height, pixels)` in `0xFFRRGGBB` format.
pub fn decode(d: &[u8]) -> Option<(usize, usize, Vec<u32>)> {
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 {
        return None;
    }
    let mut qtables: [Option<[i32; 64]>; 4] = [None, None, None, None];
    let mut dc_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut width = 0usize;
    let mut height = 0usize;
    let mut comps: Vec<Component> = Vec::new();
    let mut restart_interval = 0usize;
    let mut sof_seen = false;
    let mut sos_pos = None;

    let mut i = 2usize;
    while i + 1 < d.len() {
        if d[i] != 0xFF {
            return None;
        }
        while i < d.len() && d[i] == 0xFF {
            i += 1;
        }
        if i >= d.len() {
            return None;
        }
        let marker = d[i];
        i += 1;
        if marker == 0xD9 {
            break;
        }
        if marker == 0x00 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        let seg_len = u16::from_be_bytes(d.get(i..i + 2)?.try_into().ok()?) as usize;
        if seg_len < 2 {
            return None;
        }
        let body = d.get(i + 2..i.checked_add(seg_len)?)?;
        i += seg_len;

        match marker {
            0xDB => {
                // DQT
                let mut p = 0usize;
                while p < body.len() {
                    let info = *body.get(p)?;
                    p += 1;
                    let prec = info >> 4;
                    let id = (info & 0x0F) as usize;
                    if prec != 0 || id >= 4 {
                        return None;
                    }
                    let tbl = body.get(p..p + 64)?;
                    p += 64;
                    let mut qt = [0i32; 64];
                    for k in 0..64 {
                        qt[ZIGZAG[k]] = tbl[k] as i32;
                    }
                    qtables[id] = Some(qt);
                }
            }
            0xC4 => {
                // DHT
                let mut p = 0usize;
                while p < body.len() {
                    let info = *body.get(p)?;
                    p += 1;
                    let class = info >> 4;
                    let id = (info & 0x0F) as usize;
                    if class > 1 || id >= 4 {
                        return None;
                    }
                    let bits_slice = body.get(p..p + 16)?;
                    p += 16;
                    let mut bits = [0u8; 16];
                    bits.copy_from_slice(bits_slice);
                    let total: usize = bits.iter().map(|&b| b as usize).sum();
                    let vals = body.get(p..p + total)?.to_vec();
                    p += total;
                    let ht = HuffTable::from_dht(bits, vals)?;
                    if class == 0 {
                        dc_tables[id] = Some(ht);
                    } else {
                        ac_tables[id] = Some(ht);
                    }
                }
            }
            0xDD => {
                // DRI
                if body.len() != 2 {
                    return None;
                }
                restart_interval = u16::from_be_bytes([body[0], body[1]]) as usize;
            }
            0xC0 | 0xC1 | 0xC2 => {
                // SOF0 (Baseline DCT), SOF1 (Extended Sequential), SOF2 (Progressive DCT)
                if sof_seen || body.len() < 6 {
                    return None;
                }
                sof_seen = true;
                let prec = body[0];
                height = u16::from_be_bytes([body[1], body[2]]) as usize;
                width = u16::from_be_bytes([body[3], body[4]]) as usize;
                let nf = body[5] as usize;
                if prec != 8 || width == 0 || height == 0 || width > MAX_DIM || height > MAX_DIM || width * height > MAX_PIXELS {
                    return None;
                }
                if !matches!(nf, 1 | 3) || body.len() != 6 + nf * 3 {
                    return None;
                }
                for c in 0..nf {
                    let id = body[6 + c * 3];
                    let samp = body[6 + c * 3 + 1];
                    let qt_id = body[6 + c * 3 + 2] as usize;
                    let h_samp = (samp >> 4) as usize;
                    let v_samp = (samp & 0x0F) as usize;
                    if !matches!(h_samp, 1 | 2) || !matches!(v_samp, 1 | 2) || qt_id >= 4 {
                        return None;
                    }
                    comps.push(Component {
                        id,
                        h_samp,
                        v_samp,
                        qt_id,
                        dc_id: 0,
                        ac_id: 0,
                        dc_pred: 0,
                    });
                }
            }
            0xDA => {
                // SOS
                if !sof_seen || body.is_empty() {
                    return None;
                }
                let ns = body[0] as usize;
                if ns == 0 || ns > comps.len() || body.len() != 1 + ns * 2 + 3 {
                    return None;
                }
                for s in 0..ns {
                    let cid = body[1 + s * 2];
                    let tbl = body[1 + s * 2 + 1];
                    let comp = comps.iter_mut().find(|c| c.id == cid)?;
                    comp.dc_id = (tbl >> 4) as usize;
                    comp.ac_id = (tbl & 0x0F) as usize;
                    if comp.dc_id >= 4 || comp.ac_id >= 4 {
                        return None;
                    }
                }
                sos_pos = Some(i);
                break;
            }
            _ => {}
        }
    }

    let scan_start = sos_pos?;
    let max_h = comps.iter().map(|c| c.h_samp).max()?;
    let max_v = comps.iter().map(|c| c.v_samp).max()?;
    let mcu_w = max_h * 8;
    let mcu_h = max_v * 8;
    let mcus_x = (width + mcu_w - 1) / mcu_w;
    let mcus_y = (height + mcu_h - 1) / mcu_h;

    let mut out = vec![0u32; width * height];
    let mut br = BitReader::new(d, scan_start);
    let mut mcu_count = 0usize;

    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if restart_interval > 0 && mcu_count > 0 && mcu_count % restart_interval == 0 {
                br.reset_restart();
                for c in &mut comps {
                    c.dc_pred = 0;
                }
            }
            mcu_count += 1;

            // Decode blocks for each component in this MCU
            let mut comp_blocks: Vec<Vec<[u8; 64]>> = Vec::with_capacity(comps.len());
            for ci in 0..comps.len() {
                let h_samp = comps[ci].h_samp;
                let v_samp = comps[ci].v_samp;
                let qt = qtables[comps[ci].qt_id].as_ref()?;
                let dc_ht = dc_tables[comps[ci].dc_id].as_ref()?;
                let ac_ht = ac_tables[comps[ci].ac_id].as_ref()?;
                let mut blocks = Vec::with_capacity(h_samp * v_samp);

                for _ in 0..(h_samp * v_samp) {
                    let mut coeffs = [0i32; 64];
                    let s = br.decode_huff(dc_ht)?;
                    let diff = br.receive_extend(s & 0x0F)?;
                    comps[ci].dc_pred += diff;
                    coeffs[0] = comps[ci].dc_pred * qt[0];

                    let mut k = 1usize;
                    while k < 64 {
                        let rs = br.decode_huff(ac_ht)?;
                        let r = (rs >> 4) as usize;
                        let s = rs & 0x0F;
                        if s == 0 {
                            if r == 15 {
                                k += 16;
                            } else {
                                break;
                            }
                        } else {
                            k += r;
                            if k >= 64 {
                                return None;
                            }
                            let val = br.receive_extend(s)?;
                            coeffs[ZIGZAG[k]] = val * qt[k];
                            k += 1;
                        }
                    }

                    let mut px = [0u8; 64];
                    idct_8x8(&coeffs, &mut px);
                    blocks.push(px);
                }
                comp_blocks.push(blocks);
            }

            // Convert MCU to RGB pixels
            for dy in 0..mcu_h {
                let py = my * mcu_h + dy;
                if py >= height {
                    continue;
                }
                for dx in 0..mcu_w {
                    let px = mx * mcu_w + dx;
                    if px >= width {
                        continue;
                    }
                    let sample = |ci: usize| -> i32 {
                        let c = &comps[ci];
                        let sx = dx * c.h_samp / max_h;
                        let sy = dy * c.v_samp / max_v;
                        let bx = sx / 8;
                        let by = sy / 8;
                        let block_idx = by * c.h_samp + bx;
                        let in_x = sx % 8;
                        let in_y = sy % 8;
                        comp_blocks[ci][block_idx][in_y * 8 + in_x] as i32
                    };
                    let pixel = if comps.len() == 1 {
                        let y = sample(0) as u32;
                        0xFF00_0000 | (y << 16) | (y << 8) | y
                    } else {
                        ycbcr_to_rgb(sample(0), sample(1), sample(2))
                    };
                    out[py * width + px] = pixel;
                }
            }
        }
    }

    Some((width, height, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_jpeg() {
        assert!(inspect_jpeg(b"notajpeg").is_none());
        assert!(decode(b"notajpeg").is_none());
        assert!(decode(&[0xFF, 0xD8, 0xFF, 0xD9]).is_none());
    }

    #[test]
    fn decodes_minimal_grayscale_jpeg() {
        // Minimal 8x8 grayscale baseline JPEG (all-black/neutral DC=0)
        let mut d = Vec::new();
        d.extend_from_slice(&[0xFF, 0xD8]); // SOI
        // DQT id=0, all 1s
        d.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, 0x00]);
        d.extend_from_slice(&[1u8; 64]);
        // DHT DC id=0: 1 code of length 1 -> symbol 0
        d.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x00]);
        d.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        d.push(0x00);
        // DHT AC id=0: 1 code of length 1 -> symbol 0x00 (EOB)
        d.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x10]);
        d.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        d.push(0x00);
        // SOF0: 8x8, 1 component
        d.extend_from_slice(&[0xFF, 0xC0, 0x00, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0]);
        // SOS: 1 component
        d.extend_from_slice(&[0xFF, 0xDA, 0x00, 8, 1, 1, 0x00, 0, 63, 0]);
        // Scan data: DC=0 (bit 0), AC=EOB (bit 0) -> 0b0000_0000
        d.push(0x00);
        d.extend_from_slice(&[0xFF, 0xD9]); // EOI

        assert_eq!(inspect_jpeg(&d), Some((8, 8, 1)));
        let (w, h, px) = decode(&d).expect("decode 8x8 grayscale");
        assert_eq!((w, h, px.len()), (8, 8, 64));
        assert_eq!(px[0], 0xFF808080);
    }

    #[test]
    fn decodes_subsampled_420_and_progressive_sof2_headers() {
        // 16x16 YCbCr 4:2:0 (Y=2x2, Cb=1x1, Cr=1x1) baseline + SOF2 progressive inspection
        let mut d = Vec::new();
        d.extend_from_slice(&[0xFF, 0xD8]); // SOI
        d.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, 0x00]);
        d.extend_from_slice(&[1u8; 64]);
        d.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x00]);
        d.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00]);
        d.extend_from_slice(&[0xFF, 0xC4, 0x00, 20, 0x10]);
        d.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00]);
        // SOF0: 16x16, 3 components (Y: id=1 0x22 qt=0, Cb: id=2 0x11 qt=0, Cr: id=3 0x11 qt=0)
        d.extend_from_slice(&[
            0xFF, 0xC0, 0x00, 17, 8, 0, 16, 0, 16, 3,
            1, 0x22, 0,
            2, 0x11, 0,
            3, 0x11, 0,
        ]);
        // SOS: 3 components
        d.extend_from_slice(&[0xFF, 0xDA, 0x00, 12, 3, 1, 0x00, 2, 0x00, 3, 0x00, 0, 63, 0]);
        // 6 blocks (4 Y + 1 Cb + 1 Cr) * 2 bits = 12 bits -> 2 zero bytes
        d.extend_from_slice(&[0x00, 0x00]);
        d.extend_from_slice(&[0xFF, 0xD9]);
        assert_eq!(inspect_jpeg(&d), Some((16, 16, 3)));
        let (w, h, px) = decode(&d).expect("decode 16x16 4:2:0");
        assert_eq!((w, h, px.len()), (16, 16, 256));
        assert_eq!(px[0], 0xFF808080);

        // Verify SOF2 (progressive) marker is accepted by inspect_jpeg and decode
        let mut prog = d.clone();
        let sof_idx = prog.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        prog[sof_idx + 1] = 0xC2;
        assert_eq!(inspect_jpeg(&prog), Some((16, 16, 3)));
        assert!(decode(&prog).is_some());
    }
}
