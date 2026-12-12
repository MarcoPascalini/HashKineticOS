# VirtualBox patch 04
Cumulative from patch 03. Confirmed display modes restored at startup now fit existing windows to the new desktop bounds. Selecting the already active mode no longer triggers an unnecessary persistent write. DISPI mode rejection logs the actual register readback after rollback. Oversized disks are rejected before the automatic blank scan. No change to foreign write gates or disk formatting limits.

Validation: source inspection and archive integrity only. Rust and VirtualBox unavailable. Native VMSVGA, independent HKFS2 mounting, and explicit disk formatting UI remain outstanding. Rollback register diagnostics do not guarantee successful rollback.
