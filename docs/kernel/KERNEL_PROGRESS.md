# HKOS Stage 1 Kernel Progress

- **Stage**: `STAGE_1_COMPLETE_INDEPENDENT_HYBRID_KERNEL` (Wave 6 active)
- **Version**: `0.1.59` (verified ISO/packaging baseline `b23360e`)
- **Upstream Trees**: Pinned in `K:\MadOS\upstream\` (`wine-10.0`, `reactos releases/0.4.14`, `mono-6.12.0.206`, `dxvk master`, `windows-rs master`)
- **Completed**:
  - `docs/kernel/` baseline, upstream manifest, source provenance, license inventory, NT/Linux syscall inventories, and test matrix.
  - Host kernel baseline tests (`905` `kernel --lib`, `20` `kernel-regressions`, `114+1` `hk-tests`) and `v0.1.59` ISO/DVD packaging & boot verification (`package.ps1`, `test-package.ps1`, `test-dvd.ps1`).
  - Waves 1–5 clean-room-adapted Rust ports across ReactOS (`NtLockVirtualMemory`, `NtUnlockVirtualMemory`, `NtQueryVolumeInformationFile`, `Rtl*`), Wine (`OpenMutexA/W`, `OpenSemaphoreA/W`, `CancelSynchronousIo`, `shlwapi`/`shell32`/`ole32`/`ws2_32`), Mono (`GenericParam`, `GenericParamConstraint`, `ExportedType`, `NestedClass`, `PInvokeFlags`, `ModuleRef`/`ImplMap`), and DXVK (`D3D11CoreCreateDevice`, `D3D12CreateDevice`, `DXGI*`, `d3d9`).
