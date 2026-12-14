<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# HashKineticOS Compatibility Definition of Done (DoD)

**Baseline:** `master` `14125df` (`VERSION` = `0.1.16`)  
**Source Contract:** `tools/compatibility/QUALIFICATION.md` & `AGENTS.md`

An API, subsystem, application, game, or driver **cannot** be marked `VERIFIED` or `COMPLETE` by header detection, compilation, or host-only unit tests alone. Every item must pass the applicable gates below with preserved, reproducible evidence.

## 1. Seven Verification Dimensions (`compatibility/schemas/api-record.schema.json`)

| Field | Gate Requirement |
| :--- | :--- |
| `abi_verified` | Calling convention, struct sizes/offsets, stack alignment, error codes, and return registers match the target ABI specification in guest execution. |
| `semantic_behavior_verified` | Functional behavior, edge cases, negative/error paths, and state transitions match reference OS behavior on pinned fixtures. |
| `security_verified` | User-pointer bounds (`copy_in`/`copy_out`), capability/UID/session checks, W^X, integer overflow guards, and crash containment pass negative tests. |
| `concurrency_verified` | Multi-threaded / SMP (1 and 4 vCPUs) execution, lock ordering, handle close races, and process termination leave zero leaks or deadlocks. |
| `integration_verified` | Runs end-to-end inside the shipped QEMU image (`HashKineticOS-<ver>-live.iso` / `hkos-live-usb.img` / `hkos-bios.img`) with real VFS/MM/scheduler/compositor. |
| `real_world_verified` | Unmodified third-party application, game, or hardware driver executes real workloads (mixed launch orders, sustained progress, clean exit) with recorded version, SHA-256, logs, and limitations. |

## 2. Subsystem-Specific Exit Criteria

- **PE32 / PE32+ Loader:** Dependency graph, TLS callbacks, delay imports, `DllMain` attach/detach under multithreading, SEH/VEH unwind, and clean unload.
- **Linux ABI:** ELF64 & ELF32 (`int 0x80` / `sysenter`), dynamic interpreter (`ld.so`), TLS, signals (`sigaltstack`), shared futexes, `epoll`, sockets (`MSG_PEEK` concurrency), `/proc`, and TTY job control.
- **.NET Runtime:** User-space MIT `dotnet/runtime` CoreCLR PAL ported to HKOS VM/W^X/threads/signals/sockets; verified on self-contained and framework-dependent console + ASP.NET + P/Invoke fixtures.
- **DirectX / Vulkan / Games:** Native Vulkan 1.3 ICD + WSI compositor integration; verified 3D rendering, shader cache, audio, input, and frame-pacing telemetry (not contract structs alone).
- **Drivers & Hardware:** Isolated user-mode driver hosts + IOMMU-constrained DMA; disposable virtual device fault-injection before physical hardware qualification.
