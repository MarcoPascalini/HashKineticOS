//! Pure signal-mask operations shared by scheduler code and host tests.

pub fn deliverable_mask(sig_counts: &[u8; 65], blocked_mask: u128) -> u128 {
    (1..65)
        .filter(|&signal| sig_counts[signal] != 0 && blocked_mask & (1u128 << signal) == 0)
        .fold(0u128, |mask, signal| mask | (1u128 << signal))
}

#[cfg(test)]
mod tests {
    use super::deliverable_mask;

    #[test]
    fn returns_only_pending_unblocked_signals() {
        let mut counts = [0; 65];
        counts[2] = 1;
        counts[32] = 1;
        counts[64] = 1;
        let blocked = 1u128 << 32;
        assert_eq!(deliverable_mask(&counts, blocked), (1u128 << 2) | (1u128 << 64));
    }
}
