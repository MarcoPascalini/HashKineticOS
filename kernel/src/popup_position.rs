#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub size: [i32; 2],
    pub rect: [i32; 4],
    pub anchor: i32,
    pub gravity: i32,
    pub offset: [i32; 2],
    pub adjust: i32,
}
impl Position {
    pub fn place(self, bounds: [i32; 2]) -> Option<[i32; 4]> {
        let mut out = [0; 4];
        if !(0..=8).contains(&self.anchor) || !(0..=8).contains(&self.gravity) {
            return None;
        }
        for i in 0..2 {
            let n = self.size[i];
            let r = self.rect[i + 2];
            if !(1..=16384).contains(&n) || r < 1 {
                return None;
            }
            let axis = |v| match (i, v) {
                (0, 3 | 5 | 6) | (1, 1 | 5 | 7) => -1,
                (0, 4 | 7 | 8) | (1, 2 | 6 | 8) => 1,
                _ => 0,
            };
            let at = |sign: i64| {
                self.rect[i] as i64
                    + self.offset[i] as i64
                    + r as i64 * (1 + sign * axis(self.anchor)) / 2
                    - n as i64 * (1 - sign * axis(self.gravity)) / 2
            };
            let mut p = at(1);
            let end = (bounds[i] - n).max(0) as i64;
            if bounds[i] > 0 {
                if self.adjust & (4 << i) != 0
                    && !(0..=end).contains(&p)
                    && (0..=end).contains(&at(-1))
                {
                    p = at(-1)
                }
                if self.adjust & (1 << i) != 0 {
                    p = p.clamp(0, end)
                }
            }
            out[i] = i32::try_from(p).ok()?;
            out[i + 2] = n;
        }
        Some(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placement() {
        let mut p = Position {
            size: [40, 30],
            rect: [85, 20, 10, 5],
            anchor: 8,
            gravity: 8,
            adjust: 5,
            ..Default::default()
        };
        assert_eq!(p.place([100, 100]), Some([45, 25, 40, 30]));
        p.adjust = 1;
        assert_eq!(p.place([100, 100]), Some([60, 25, 40, 30]));
        p.size[0] = 0;
        assert!(p.place([100, 100]).is_none());
    }
}
