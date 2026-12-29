use alloc::{string::String, vec::Vec};

pub fn multi_sz_to_ansi(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() % 2 != 0 { return None; }
    let units: Vec<u16> = data.chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    Some(String::from_utf16_lossy(&units).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn ansi_multisz_preserves_embedded_and_trailing_nuls() {
        let wide: Vec<u8> = "one\0two\0\0".encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(multi_sz_to_ansi(&wide).as_deref(), Some(&b"one\0two\0\0"[..]));
    }

    #[test]
    fn ansi_multisz_rejects_odd_utf16_data() {
        assert_eq!(multi_sz_to_ansi(&[0x41, 0]), Some(vec![b'A']));
        assert_eq!(multi_sz_to_ansi(&[0x41]), None);
    }
}
