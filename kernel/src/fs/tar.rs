// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! ustar archive iteration for the initramfs.
/// `link`: target of a symbolic link entry (type '2').
pub struct Entry<'a> { pub name: &'a str, pub data: &'a [u8], pub is_dir: bool, pub link: Option<&'a str> }
fn octal(b: &[u8]) -> Option<usize> {
    let mut v = 0usize; let mut seen = false;
    for &c in b { if c == 0 || c == b' ' { if seen { break; } continue; } if !(b'0'..=b'7').contains(&c) { return None; } seen = true; v = v.checked_mul(8)?.checked_add((c - b'0') as usize)?; }
    Some(v)
}
pub struct Iter<'a> { a: &'a [u8], pos: usize }
pub fn entries(a: &[u8]) -> Iter<'_> { Iter { a, pos: 0 } }
impl<'a> Iterator for Iter<'a> {
    type Item = Entry<'a>;
    fn next(&mut self) -> Option<Entry<'a>> {
        loop {
            let h = self.a.get(self.pos..self.pos + 512)?;
            if h.iter().all(|&b| b == 0) || &h[257..262] != b"ustar" { return None; }
            let sum: usize = h.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { b as usize }).sum();
            if octal(&h[148..156])? != sum { return None; }
            let size = octal(&h[124..136])?;
            let start = self.pos + 512;
            let data = self.a.get(start..start.checked_add(size)?)?;
            self.pos = start + ((size + 511) & !511);
            let nlen = h[..100].iter().position(|&b| b == 0).unwrap_or(100);
            let plen = h[345..500].iter().position(|&b| b == 0).unwrap_or(155);
            let name = core::str::from_utf8(&h[..nlen]).ok()?;
            if plen > 0 { /* prefix field unsupported for simplicity: names must fit in 100 bytes */ }
            match h[156] {
                0 | b'0' => return Some(Entry { name, data, is_dir: false, link: None }),
                b'5' => return Some(Entry { name, data, is_dir: true, link: None }),
                b'2' => { let l = h[157..257].iter().position(|&b| b == 0).unwrap_or(100); let Ok(t) = core::str::from_utf8(&h[157..157 + l]) else { continue }; if t.is_empty() { continue; } return Some(Entry { name, data, is_dir: false, link: Some(t) }); }
                _ => continue,
            }
        }
    }
}
