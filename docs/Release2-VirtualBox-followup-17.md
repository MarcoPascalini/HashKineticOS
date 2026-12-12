# Patch 17
HKFS2 format initialization generates bitmap pages bytewise and avoids writing the bitmap area twice. The resident bitmap and 128 GiB safety limit remain unchanged. Added boundary tests and updated Drive Properties. No encryption or HKFS3 activation. Rust compiler and VM unavailable; tests not executed. This is a preparatory step, not a bounded runtime allocator.
