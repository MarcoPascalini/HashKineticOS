// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Size-delta accounting shared by VFS growth and truncation.
pub fn adjusted(used: u64, old: usize, new: usize, limit: u64) -> Option<u64> {
    if new <= old { return Some(used.saturating_sub((old - new) as u64)); }
    let next = used.checked_add((new - old) as u64)?;
    if next > limit { None } else { Some(next) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LIMIT: u64 = 64 * 1024 * 1024;
    #[test] fn filling_truncating_and_writing_again_releases_quota() {
        let full = adjusted(0, 0, LIMIT as usize, LIMIT).unwrap();
        assert_eq!(full, 67108864);
        assert_eq!(adjusted(full, 0, 1, LIMIT), None);
        let freed = adjusted(full, LIMIT as usize, 0, LIMIT).unwrap();
        assert_eq!(freed, 0);
        assert_eq!(adjusted(freed, 0, LIMIT as usize, LIMIT), Some(LIMIT));
    }
    #[test] fn partial_shrink_releases_only_the_removed_bytes() {
        assert_eq!(adjusted(LIMIT, 4096, 1024, LIMIT), Some(LIMIT - 3072));
    }
    #[test] fn same_size_overwrite_preserves_usage_even_above_limit() {
        assert_eq!(adjusted(LIMIT + 100, 4096, 4096, LIMIT), Some(LIMIT + 100));
    }
    #[test] fn shrinking_over_limit_never_refuses_or_underflows() {
        assert_eq!(adjusted(LIMIT + 4096, 8192, 4096, LIMIT), Some(LIMIT));
        assert_eq!(adjusted(1, 4096, 0, LIMIT), Some(0));
    }
    #[test] fn overflowing_growth_is_refused() {
        assert_eq!(adjusted(u64::MAX, 0, 1, u64::MAX), None);
    }
}