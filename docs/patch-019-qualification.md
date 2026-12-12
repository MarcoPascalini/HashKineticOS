# Patch 019 — regression gate

Correct four inverted HKFS2 assertions and one stale DNS question-type expectation. No production code changes. Preserve positive large-volume mount test. User reported 375 passed, 5 failed, 2 ignored before patch. Rust unavailable locally; rerun cargo test --locked --lib on Windows before continuing.
