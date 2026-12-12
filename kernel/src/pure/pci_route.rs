//! Bounded PCI INTx swizzling through uniquely identified upstream bridges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hop { pub bus: u8, pub dev: u8, pub func: u8, pub pin: u8 }
#[derive(Clone, Copy)]
pub struct Bridge { pub bus: u8, pub dev: u8, pub func: u8, pub secondary: u8, pub subordinate: u8 }
pub fn parent_hop(h: Hop, bridges: &[Bridge]) -> Option<Hop> {
    if h.bus == 0 || !(1..=4).contains(&h.pin) || h.dev >= 32 || h.func >= 8 { return None; }
    let mut parents = bridges.iter().filter(|b| b.secondary == h.bus);
    let b = parents.next()?;
    if parents.next().is_some() || b.subordinate < b.secondary || b.dev >= 32 || b.func >= 8 || b.bus == h.bus { return None; }
    Some(Hop { bus: b.bus, dev: b.dev, func: b.func, pin: (h.pin - 1 + h.dev) % 4 + 1 })
}
pub fn root_hop(mut h: Hop, bridges: &[Bridge]) -> Option<Hop> {
    if !(1..=4).contains(&h.pin) || h.dev >= 32 || h.func >= 8 { return None; }
    let mut seen = [false; 256];
    while h.bus != 0 {
        if seen[h.bus as usize] { return None; }
        seen[h.bus as usize] = true;
        h = parent_hop(h, bridges)?;
    }
    Some(h)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn nested() {
        let b = [Bridge { bus: 0, dev: 3, func: 0, secondary: 1, subordinate: 2 }, Bridge { bus: 1, dev: 2, func: 0, secondary: 2, subordinate: 2 }];
        assert_eq!(root_hop(Hop { bus: 2, dev: 1, func: 0, pin: 1 }, &b), Some(Hop { bus: 0, dev: 3, func: 0, pin: 4 }));
        assert_eq!(root_hop(Hop { bus: 2, dev: 1, func: 0, pin: 1 }, &[]), None);
        assert_eq!(root_hop(Hop { bus: 1, dev: 1, func: 0, pin: 1 }, &[b[0], b[0]]), None);
    }
    #[test] fn immediate_parent() {
        let b = Bridge { bus: 0, dev: 3, func: 0, secondary: 1, subordinate: 2 };
        let h = Hop { bus: 1, dev: 2, func: 0, pin: 4 };
        assert_eq!(parent_hop(h, &[b]), Some(Hop { bus: 0, dev: 3, func: 0, pin: 2 }));
        assert_eq!(parent_hop(h, &[b,b]), None);
    }
    #[test] fn cycle() {
        let b = Bridge { bus: 1, dev: 0, func: 0, secondary: 1, subordinate: 1 };
        assert_eq!(root_hop(Hop { bus: 1, dev: 0, func: 0, pin: 1 }, &[b]), None);
    }
    #[test] fn multi_root_and_out_of_range_bus() {
        let b = [Bridge { bus: 4, dev: 1, func: 0, secondary: 5, subordinate: 6 }];
        assert_eq!(parent_hop(Hop { bus: 5, dev: 2, func: 0, pin: 2 }, &b), Some(Hop { bus: 4, dev: 1, func: 0, pin: 4 }));
        assert_eq!(root_hop(Hop { bus: 5, dev: 2, func: 0, pin: 2 }, &b), None);
        assert_eq!(parent_hop(Hop { bus: 0, dev: 1, func: 0, pin: 1 }, &b), None);
    }
}
