# Release Readiness (Baseline)

- **Baseline Version:** `0.1.58` (commit `9a59285`)
- **Date:** 2026-12-26
- **Overall Status:** `NOT_READY` (Active swarm execution in progress; physical hardware qualification & full M1-26 SBOM/license audit open).

## Baseline Observed Evidence (`STATUS.md`)
- `kernel --lib`: 905 passed, 0 failed, 2 ignored (reported in `STATUS.md` for `0.1.58`).
- `tools/kernel-regressions`: 20 passed, 0 failed (reported in `STATUS.md` for `0.1.58`).
- `scripts/test-daily-apps-ui.ps1 -Profile release -NoBuild`: PASS (reported in `STATUS.md` for `0.1.58`).

## Swarm Verification Gate
- No features are marked `VERIFIED` or `VERIFIED_LIVE` in `FEATURE_INVENTORY.json` until `@verifier` posts passing evidence in this swarm.
