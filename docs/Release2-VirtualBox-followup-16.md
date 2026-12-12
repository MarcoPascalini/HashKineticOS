# Patch 16 — HKFS2 allocation transaction groundwork

Track changed bitmap pages in a BTreeSet, restore that set on failed staged edits, and clear it only on successful commit. Commit examines changed pages rather than the whole bitmap. Free-space counting uses byte population counts with boundary handling. Existing disk format and 128 GiB safety limit remain unchanged. Added regression test for rollback, accounting and remount. Drive Properties reports current limitations.

Crypto source audit: existing pure/crypto.rs exposes RustCrypto AES-XTS, Argon2id, HMAC-SHA256 and self-tests; random.rs reports degraded entropy and refuses key generation in that state. Reuse these providers rather than duplicate primitives. No encrypted block adapter or key management implemented. HKFS3 remains experimental; HKFS2 remains default. Next: paged bitmap and bounded transactional memory, then capacity qualification. No Rust compiler or VM available; tests not executed. ZIP integrity only.
