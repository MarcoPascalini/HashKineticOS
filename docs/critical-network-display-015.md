# Patch 015
- Idempotent on-disk package parent creation; reject non-directory collisions and report exact errors.
- Bound network RX polling to 64 packets per pass; abort DNS retries on epoch change.
- Skip unchanged small GPU damage rectangles; suppress modes after queue timeout.
- Preserve package index read errno; clarify System Information package status.
- No new hardware drivers or measured speedup. Compile and runtime tests pending.
