use super::*;
impl Session {
    pub fn bitmap(&mut self, w: i32, h: i32, mut px: Vec<u32>) -> u64 {
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) || self.bitmaps.len() >= 256 {
            return 0;
        }
        let n = (w * h) as usize;
        if self
            .bitmaps
            .values()
            .map(|b| b.surface.len())
            .sum::<usize>()
            + n
            > 8 * 1024 * 1024
        {
            return 0;
        }
        if px.is_empty() {
            if px.try_reserve_exact(n).is_err() {
                return 0;
            }
            px.resize(n, 0)
        }
        if px.len() != n {
            return 0;
        }
        let id = self.next_obj;
        self.next_obj += 4;
        self.bitmaps.insert(
            id,
            Win {
                properties: Default::default(),
                hwnd: id,
                class: String::new(),
                title: String::new(),
                style: 0,
                ex_style: 0,
                parent: 0,
                x: 0,
                y: 0,
                w,
                h,
                wndproc: 0,
                visible: false,
                invalid: false,
                erase: false,
                user_data: 0,
                id,
                surface: px,
                generation: 0,
                background: 0,
            },
        );
        id
    }
    pub fn memory_dc(&mut self) -> u64 {
        let b = self.bitmap(1, 1, Vec::new());
        if b == 0 {
            return 0;
        }
        let h = self.next_obj;
        self.next_obj += 4;
        self.defaults.insert(h, b);
        self.dcs.insert(
            h,
            Dc {
                map: Default::default(),
                hwnd: b,
                text: 0,
                bk: 0xffffff,
                opaque: true,
                brush: STOCK_BASE,
                pen: STOCK_BASE | 7,
                font: STOCK_BASE | 13,
                pos: (0, 0),
            },
        );
        h
    }
    pub fn delete_dc(&mut self, h: u64) -> bool {
        let Some(b) = self.defaults.remove(&h) else {
            return false;
        };
        self.dcs.remove(&h);
        self.bitmaps.remove(&b);
        true
    }
    pub fn blit(&mut self, dst: u64, d: [i32; 4], src: u64, s: [i32; 4]) -> bool {
        let mapped = |id, [x,y,w,h]:[i32;4]| {
            let map=self.dcs.get(&id)?.map;
            let (a,b)=map.point(x,y,false)?;
            let (u,v)=map.point(x.checked_add(w)?,y.checked_add(h)?,false)?;
            Some((a.min(u),b.min(v),(u-a).abs(),(v-b).abs(),u<a,v<b))
        };
        let Some((x,y,w,h,dx,dy))=mapped(dst,d) else {return false};
        let Some((sx,sy,sw,sh,rx,ry))=mapped(src,s) else {return false};
        if [w, h, sw, sh].iter().any(|&v| !(1..=4096).contains(&v)) {
            return false;
        }
        let Some(key) = self.dcs.get(&src).map(|d| d.hwnd) else {
            return false;
        };
        let Some(from) = self.wins.get(&key).or_else(|| self.bitmaps.get(&key)) else {
            return false;
        };
        if sx < 0 || sy < 0 || sx > from.w - sw || sy > from.h - sh {
            return false;
        }
        let Some(dst_key) = self.dcs.get(&dst).map(|d| d.hwnd) else {
            return false;
        };
        let Some(to) = self
            .wins
            .get(&dst_key)
            .or_else(|| self.bitmaps.get(&dst_key))
        else {
            return false;
        };
        let x0 = x.clamp(0, to.w);
        let y0 = y.clamp(0, to.h);
        let x1 = x.saturating_add(w).clamp(0, to.w);
        let y1 = y.saturating_add(h).clamp(0, to.h);
        if x0 >= x1 || y0 >= y1 {
            return true;
        }
        let mut tmp = Vec::new();
        let stride = (x1 - x0) as usize;
        if tmp.try_reserve_exact(stride * (y1 - y0) as usize).is_err() {
            return false;
        }
        for j in y0..y1 {
            let offset=(j-y)*sh/h;
            let row=(sy+if dy!=ry {sh-1-offset} else {offset})*from.w+sx;
            if sw == w && dx == rx {
                let start = (row + x0 - x) as usize;
                tmp.extend_from_slice(&from.surface[start..start + stride]);
            } else {
                for i in x0..x1 {
                    let col=(i-x)*sw/w;
                    tmp.push(from.surface[(row+if dx!=rx {sw-1-col} else {col}) as usize])
                }
            }
        }
        let Some((_, out)) = self.target(dst) else {
            return false;
        };
        for (j, line) in tmp.chunks_exact(stride).enumerate() {
            let start = (y0 as usize + j) * out.w as usize + x0 as usize;
            out.surface[start..start + stride].copy_from_slice(line)
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapping_round_trip_and_mirrored_surface() {
        let mut g=Session::new();
        let a=g.memory_dc();
        let b=g.memory_dc();
        let src=g.bitmap(2,1,vec![11,22]);
        let dst=g.bitmap(4,2,vec![]);
        g.select(a,src);
        g.select(b,dst);
        let map=&mut g.dcs.get_mut(&b).unwrap().map;
        for (mode,units) in [(2,254),(3,2540),(4,100),(5,1000),(6,1440)] {
            assert!(map.select(mode));
            assert_eq!(map.point(units,units,false),Some((96,-96)));
            assert_eq!(map.point(96,-96,true),Some((units,units)));
        }
        assert!(map.select(7));
        map.logical=(2,2);
        map.device=(-4,6);
        map.adjust();
        assert_eq!(map.device,(-4,4));
        assert!(map.select(8));
        map.viewport=(4,0);
        map.window=(1,0);
        assert!(g.blit(b,[1,0,2,1],a,[0,0,2,1]));
        assert_eq!(g.bitmaps[&dst].surface,vec![22,22,11,11,22,22,11,11]);
        assert_eq!(g.get_pixel(b,2,0),Some(11));
        assert_eq!(g.get_pixel(a,1,0),Some(22));
    }

    #[test]
    fn bitmap_lifetime_and_clipped_stretch() {
        let mut g = Session::new();
        let a = g.memory_dc();
        let b = g.memory_dc();
        let src = g.bitmap(2, 1, vec![11, 22]);
        let dst = g.bitmap(3, 2, vec![]);
        let old = g.select(a, src);
        assert_ne!(old, 0);
        assert!(!g.delete_object(src));
        assert_eq!(g.select(b, src), 0);
        g.select(b, dst);
        assert!(g.blit(b, [-1, 0, 4, 2], a, [0, 0, 2, 1]));
        assert_eq!(g.bitmaps[&dst].surface, vec![11, 22, 22, 11, 22, 22]);
        assert_eq!(g.select(a, old), src);
        assert!(g.delete_object(src));
        assert!(g.delete_dc(a));
        assert!(g.delete_dc(b));
        assert!(g.delete_object(dst));
        assert!(g.bitmaps.is_empty());
    }
}
