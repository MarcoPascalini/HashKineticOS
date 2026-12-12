// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! PS/2 scancode set 1 decoding to key events (US layout).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key { Char(u8), Enter, Backspace, Tab, Escape, Up, Down, Left, Right, Home, End, Delete, PageUp, PageDown, F(u8), Super, PrintScreen, Unknown }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent { pub key: Key, pub pressed: bool, pub ctrl: bool, pub alt: bool, pub shift: bool, pub super_key: bool }

#[derive(Default)]
pub struct Decoder { extended: bool, pause_skip: u8, shift: bool, ctrl: bool, alt: bool, caps: bool, num: bool, sup: bool }

const NORMAL: &[u8; 58] = b"\0\x1b1234567890-=\x08\tqwertyuiop[]\n\0asdfghjkl;'`\0\\zxcvbnm,./\0*\0 ";
const SHIFTED: &[u8; 58] = b"\0\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\0ASDFGHJKL:\"~\0|ZXCVBNM<>?\0*\0 ";

impl Decoder {
    pub const fn new() -> Self { Self { extended: false, pause_skip: 0, shift: false, ctrl: false, alt: false, caps: false, num: false, sup: false } }
    pub fn feed(&mut self, sc: u8) -> Option<KeyEvent> {
        if self.pause_skip != 0 { self.pause_skip -= 1; return None; }
        if sc == 0xe1 { self.pause_skip = 5; self.extended = false; return None; }
        if sc == 0xe0 { self.extended = true; return None; }
        let ext = core::mem::replace(&mut self.extended, false);
        let pressed = sc & 0x80 == 0; let code = sc & 0x7f;
        let key = if ext {
            match code {
                0x48 => Key::Up, 0x50 => Key::Down, 0x4b => Key::Left, 0x4d => Key::Right,
                0x47 => Key::Home, 0x4f => Key::End, 0x53 => Key::Delete, 0x49 => Key::PageUp, 0x51 => Key::PageDown,
                0x1c => Key::Enter, 0x1d => { self.ctrl = pressed; Key::Unknown } 0x38 => { self.alt = pressed; Key::Unknown }
                0x5b | 0x5c => { self.sup = pressed; Key::Super }
                0x37 => Key::PrintScreen,
                0x35 => Key::Char(b'/'),
                _ => return None,
            }
        } else {
            match code {
                0x2a | 0x36 => { self.shift = pressed; Key::Unknown }
                0x1d => { self.ctrl = pressed; Key::Unknown }
                0x38 => { self.alt = pressed; Key::Unknown }
                0x3a => { if pressed { self.caps = !self.caps; } return None; }
                0x45 => { if pressed { self.num = !self.num; } return None; }
                0x47..=0x53 => match code { 0x4a => Key::Char(b'-'), 0x4e => Key::Char(b'+'), 0x4c => if self.num ^ self.shift { Key::Char(b'5') } else { Key::Unknown }, c => { let numeric = self.num ^ self.shift; match (c,numeric) { (0x47,true)=>Key::Char(b'7'), (0x48,true)=>Key::Char(b'8'), (0x49,true)=>Key::Char(b'9'), (0x4b,true)=>Key::Char(b'4'), (0x4d,true)=>Key::Char(b'6'), (0x4f,true)=>Key::Char(b'1'), (0x50,true)=>Key::Char(b'2'), (0x51,true)=>Key::Char(b'3'), (0x52,true)=>Key::Char(b'0'), (0x53,true)=>Key::Char(b'.'), (0x47,false)=>Key::Home, (0x48,false)=>Key::Up, (0x49,false)=>Key::PageUp, (0x4b,false)=>Key::Left, (0x4d,false)=>Key::Right, (0x4f,false)=>Key::End, (0x50,false)=>Key::Down, (0x51,false)=>Key::PageDown, (0x53,false)=>Key::Delete, _=>Key::Unknown } } },
                0x01 => Key::Escape, 0x0e => Key::Backspace, 0x0f => Key::Tab, 0x1c => Key::Enter,
                0x3b..=0x44 => Key::F(code - 0x3a), 0x57 => Key::F(11), 0x58 => Key::F(12),
                c if (c as usize) < NORMAL.len() => {
                    let mut ch = if self.shift { SHIFTED[c as usize] } else { NORMAL[c as usize] };
                    if self.caps && ch.is_ascii_alphabetic() { ch ^= 0x20; }
                    if ch == 0 { Key::Unknown } else { Key::Char(ch) }
                }
                _ => Key::Unknown,
            }
        };
        Some(KeyEvent { key, pressed, ctrl: self.ctrl, alt: self.alt, shift: self.shift, super_key: self.sup })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn letters_shift_caps() {
        let mut d = Decoder::new();
        assert_eq!(d.feed(0x1e).unwrap().key, Key::Char(b'a'));
        d.feed(0x2a); assert_eq!(d.feed(0x1e).unwrap().key, Key::Char(b'A')); d.feed(0xaa);
        d.feed(0x3a); assert_eq!(d.feed(0x1e).unwrap().key, Key::Char(b'A'));
        assert!(!d.feed(0x9e).unwrap().pressed);
    }
    #[test] fn extended_arrows_and_ctrl() {
        let mut d = Decoder::new(); assert!(d.feed(0xe0).is_none()); assert_eq!(d.feed(0x48).unwrap().key, Key::Up);
        d.feed(0x1d); assert!(d.feed(0x2e).unwrap().ctrl);
    }
}

/// USB HID keyboard usage -> PS/2 set-1 scancode (with 0xE0 prefix flag).
pub fn hid_to_set1(u: u8) -> Option<(bool, u8)> {
    const LETTERS: [u8; 26] = [0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c];
    Some(match u {
        0x04..=0x1d => (false, LETTERS[(u - 4) as usize]),
        0x1e..=0x26 => (false, u - 0x1e + 0x02), 0x27 => (false, 0x0b),
        0x28 => (false, 0x1c), 0x29 => (false, 0x01), 0x2a => (false, 0x0e), 0x2b => (false, 0x0f), 0x2c => (false, 0x39),
        0x2d => (false, 0x0c), 0x2e => (false, 0x0d), 0x2f => (false, 0x1a), 0x30 => (false, 0x1b), 0x31 => (false, 0x2b),
        0x33 => (false, 0x27), 0x34 => (false, 0x28), 0x35 => (false, 0x29), 0x36 => (false, 0x33), 0x37 => (false, 0x34), 0x38 => (false, 0x35),
        0x39 => (false, 0x3a), 0x3a..=0x43 => (false, u - 0x3a + 0x3b), 0x44 => (false, 0x57), 0x45 => (false, 0x58),
        0x46 => (true, 0x37),
        0x4a => (true, 0x47), 0x4b => (true, 0x49), 0x4c => (true, 0x53), 0x4d => (true, 0x4f), 0x4e => (true, 0x51),
        0x4f => (true, 0x4d), 0x50 => (true, 0x4b), 0x51 => (true, 0x50), 0x52 => (true, 0x48), 0x58 => (true, 0x1c),
        0x53 => (false,0x45), 0x54 => (true,0x35), 0x55 => (false,0x37), 0x56 => (false,0x4a), 0x57 => (false,0x4e),
        0x59..=0x61 => (false,[0x4f,0x50,0x51,0x4b,0x4c,0x4d,0x47,0x48,0x49][(u-0x59) as usize]), 0x62 => (false,0x52), 0x63 => (false,0x53),
        _ => return None,
    })
}
/// Modifier bit -> set-1 scancode: LCtrl LShift LAlt LGui RCtrl RShift RAlt RGui.
const MODS: [(bool, u8); 8] = [(false, 0x1d), (false, 0x2a), (false, 0x38), (true, 0x5b), (true, 0x1d), (false, 0x36), (true, 0x38), (true, 0x5c)];
/// Compare two 8-byte boot-protocol reports and emit the scancode bytes for the changes.
pub fn hid_report_diff(prev: &[u8; 8], cur: &[u8; 8], out: &mut [u8; 64]) -> usize {
    let mut n = 0;
    let mut emit = |ext: bool, sc: u8, pressed: bool, n: &mut usize| { if *n + 2 > out.len() { return; } if ext { out[*n] = 0xe0; *n += 1; } out[*n] = if pressed { sc } else { sc | 0x80 }; *n += 1; };
    if cur[2] == 1 { return 0; } // phantom/rollover error report
    for (bit, &(ext, sc)) in MODS.iter().enumerate() {
        let (a, b) = (prev[0] >> bit & 1, cur[0] >> bit & 1);
        if a != b { emit(ext, sc, b == 1, &mut n); }
    }
    for &u in &prev[2..] { if u > 3 && !cur[2..].contains(&u) { if let Some((e, s)) = hid_to_set1(u) { emit(e, s, false, &mut n); } } }
    for &u in &cur[2..] { if u > 3 && !prev[2..].contains(&u) { if let Some((e, s)) = hid_to_set1(u) { emit(e, s, true, &mut n); } } }
    n
}

#[cfg(test)]
mod hid_tests {
    use super::*;
    extern crate std;
    #[test] fn letter_press_release_decodes() {
        let mut d = Decoder::new(); let mut out = [0u8; 64];
        let n = hid_report_diff(&[0; 8], &[2, 0, 0x04, 0, 0, 0, 0, 0], &mut out); // Shift + 'a'
        let evs: std::vec::Vec<_> = out[..n].iter().filter_map(|&b| d.feed(b)).collect();
        assert_eq!(evs.last().unwrap().key, Key::Char(b'A'));
        let n = hid_report_diff(&[2, 0, 0x04, 0, 0, 0, 0, 0], &[0; 8], &mut out);
        assert!(out[..n].iter().all(|&b| b & 0x80 != 0));
    }
    #[test] fn arrows_digits_and_rollover() {
        let mut d = Decoder::new(); let mut out = [0u8; 64];
        let n = hid_report_diff(&[0; 8], &[0, 0, 0x52, 0x1e, 0x27, 0, 0, 0], &mut out);
        let keys: std::vec::Vec<_> = out[..n].iter().filter_map(|&b| d.feed(b)).map(|e| e.key).collect();
        assert_eq!(keys, [Key::Up, Key::Char(b'1'), Key::Char(b'0')]);
        assert_eq!(hid_report_diff(&[0; 8], &[0, 0, 1, 1, 1, 1, 1, 1], &mut out), 0);
    }
}

#[cfg(test)]
#[test]
fn print_screen_sequences() {
 let mut d=Decoder::new();
 for b in [0xe0,0x2a,0xe0] { assert!(d.feed(b).is_none()); }
 let e=d.feed(0x37).unwrap(); assert_eq!(e.key,Key::PrintScreen); assert!(e.pressed && !e.shift);
 d.feed(0xe0); assert!(!d.feed(0xb7).unwrap().pressed);
 assert_eq!(hid_to_set1(0x46),Some((true,0x37)));
}

#[cfg(test)]
#[test]
fn keypad_modes() { let mut d=Decoder::new(); assert_eq!(d.feed(0x48).unwrap().key,Key::Up); d.feed(0x45); assert_eq!(d.feed(0x48).unwrap().key,Key::Char(b'8')); assert_eq!(hid_to_set1(0x62),Some((false,0x52))); }
