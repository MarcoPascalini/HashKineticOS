# Patch 18
HKFS2 uses Arc-backed allocation pages. Staged edits clone page references, not the entire bitmap payload; mutations copy only shared pages. Existing disk layout and 128 GiB limit remain unchanged. Runtime cache is still resident. UI reports this distinction. Added snapshot-sharing rollback regression test. Rust and VM tests not run.
