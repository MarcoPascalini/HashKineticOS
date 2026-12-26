# HKOS Stage 1 Kernel Release Readiness (`v0.1.59`)

- **Verified Baseline**: `b23360e` (`VERSION=0.1.59`)
- **Packaging & Boot Verification**:
  - `scripts/package.ps1`: PASS (`HashKineticOS-0.1.59-live.iso`, `hkos-bios-release-0.1.59.img`, `hkos-live-usb-release-0.1.59.img`, `dist/preview-0.1.59`, DVD verified)
  - `scripts/test-package.ps1`: PASS (`PASS: desktop screenshot 1280x800`, `Packaged preview 0.1.59 verified.`)
  - `scripts/test-dvd.ps1`: PASS (`PASS: dvd-uefi`)
- **Host & GPU Suites**:
  - `kernel --lib`: `905 passed; 0 failed; 2 ignored`
  - `tools/kernel-regressions`: `20 passed; 0 failed; 0 ignored`
  - `tools/hk-tests`: `114 passed; 0 failed; 1 ignored` (lib) + `1 passed; 0 failed` (`hk-media`)
  - `scripts/test-dx-gpu.ps1`: `HKOS_DX_GPU_SUITE_OK`
