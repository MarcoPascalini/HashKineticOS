// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kinetic Glass rendering math: real backdrop blur (three box passes ≈ Gaussian, integer only
//! because the kernel is soft-float) and animation easing.

/// Blur the `rw`×`rh` region at (x, y) of a 0xRRGGBB buffer `w` pixels wide in place.
/// The region is clamped to the buffer; `scratch` is reused between calls.
pub fn blur(buf: &mut [u32], w: usize, h: usize, x: i32, y: i32, rw: i32, rh: i32, radius: usize, scratch: &mut alloc::vec::Vec<u32>) {
    let x0 = x.clamp(0, w as i32) as usize; let y0 = y.clamp(0, h as i32) as usize;
    let x1 = (x + rw).clamp(0, w as i32) as usize; let y1 = (y + rh).clamp(0, h as i32) as usize;
    if radius == 0 || x1 <= x0 || y1 <= y0 { return; }
    let (bw, bh) = (x1 - x0, y1 - y0);
    scratch.clear(); scratch.resize(bw.max(bh), 0);
    for _ in 0..3 {
        for row in y0..y1 { let o = row * w + x0; box_line(&mut buf[o..o + bw], 1, bw, radius, scratch); }
        for col in x0..x1 { let o = y0 * w + col; box_line(&mut buf[o..], w, bh, radius, scratch); }
    }
}
fn box_line(line: &mut [u32], step: usize, n: usize, r: usize, tmp: &mut [u32]) {
    for i in 0..n { tmp[i] = line[i * step]; }
    let at = |i: isize| tmp[i.clamp(0, n as isize - 1) as usize];
    let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
    let r = r as isize; let d = (2 * r + 1) as u32;
    for i in -r..=r { let p = at(i); sr += p >> 16 & 0xff; sg += p >> 8 & 0xff; sb += p & 0xff; }
    for i in 0..n as isize {
        line[i as usize * step] = (sr / d) << 16 | (sg / d) << 8 | sb / d;
        let (a, b) = (at(i + r + 1), at(i - r));
        sr = sr + (a >> 16 & 0xff) - (b >> 16 & 0xff); sg = sg + (a >> 8 & 0xff) - (b >> 8 & 0xff); sb = sb + (a & 0xff) - (b & 0xff);
    }
}
/// Ease-out cubic progress 0..=256 for `elapsed` of `dur` milliseconds.
pub fn ease_out(elapsed: u64, dur: u64) -> u32 {
    if dur == 0 || elapsed >= dur { return 256; }
    let t = 256 - (elapsed * 256 / dur) as u32; 256 - t * t / 256 * t / 256
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn blur_spreads_a_bright_pixel_and_keeps_flat_areas() {
        let (w, h) = (21, 21); let mut b = alloc::vec![0u32; w * h]; b[10 * w + 10] = 0xFFFFFF;
        let mut s = alloc::vec::Vec::new(); blur(&mut b, w, h, 0, 0, 21, 21, 2, &mut s);
        assert!(b[10 * w + 10] & 0xff < 0xff && b[10 * w + 10] & 0xff > 0); assert!(b[10 * w + 12] & 0xff > 0);
        let mut f = alloc::vec![0x204060u32; 64]; blur(&mut f, 8, 8, -5, -5, 50, 50, 3, &mut s); assert!(f.iter().all(|&p| p == 0x204060));
    }
    #[test] fn blur_stays_inside_its_region() {
        let mut b = alloc::vec![0u32; 100]; b[0] = 0xFFFFFF; let mut s = alloc::vec::Vec::new();
        blur(&mut b, 10, 10, 5, 5, 5, 5, 2, &mut s); assert_eq!(b[0], 0xFFFFFF);
    }
    #[test] fn easing_is_monotonic_and_bounded() {
        assert_eq!(ease_out(0, 200), 0); assert_eq!(ease_out(200, 200), 256); assert_eq!(ease_out(5, 0), 256);
        let mut last = 0; for t in 0..=200 { let e = ease_out(t, 200); assert!(e >= last && e <= 256); last = e; }
    }
}
