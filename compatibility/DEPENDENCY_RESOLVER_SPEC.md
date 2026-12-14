<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Dependency Resolver Specification (`hkpkg` & `compat_diag`)

**Source Authority:** `kernel/src/pure/hkpkg.rs`, `kernel/src/pure/debpkg.rs`, `kernel/src/pure/dotnet_compat.rs`, `kernel/src/pure/compat_diag.rs`  
**Baseline:** `master` `14125df` (`VERSION` = `0.1.16`)

## 1. Debian / HKPKG Resolver (`kernel/src/pure/hkpkg.rs`)

### 1.1 Repository & Payload Verification
- **Release Policy (`check_release_meta`):** Parses RFC 2822 UTC `Date` / `Valid-Until`, enforces anti-rollback, suite matching, and architecture validation (`ReleasePolicyError::{MissingDate, Expired, Rollback, WrongSuite, UnsupportedArch}`).
- **Path & Hash Safety (`safe_path`, `check_download`):** Rejects traversal (`..`, leading `/`, NUL/control chars) and verifies exact byte `size` + `sha256` against `Release` `IndexEntry`.
- **Signature Verification (`user/Cargo.toml`):** RSA PKCS#1 v1.5 (`rsa`) and Ed25519 (`ed25519-dalek`) for `Release.gpg` / `InRelease` plus `RepoKeyPin` in `pure/hkdb.rs`.
- **Decompression:** `.zst` (`ruzstd`), `.xz` (`lzma-rust2`), `.gz` (`miniz_oxide` + explicit CRC32/ISIZE bounds).

### 1.2 Backtracking Dependency Solver (`Index`, `resolve_with`, `plan`)
- **Fields Retained (`KEPT_FIELDS`):** `Package`, `Version`, `Architecture`, `Depends`, `Pre-Depends`, `Provides`, `Conflicts`, `Breaks`, `Filename`, `Size`, `SHA256`, `Description`, `Section`, `Installed-Size`, `Multi-Arch`, `Essential`.
- **Multi-Arch & Foreign i386 (`Arch`, `MultiArch`):** Supports `amd64`, `i386`, `all`, and `MultiArch::{None, Foreign, Same, Allowed}` with explicit `allow_foreign_i386` policy.
- **Bidirectional Conflict Checking:** Checks `Conflicts` and `Breaks` both from candidate -> installed/planned and from installed/planned -> candidate.
- **Bounded Work Budget:** Returns `ResolveError::{NotFound, Unsatisfiable, Conflict, Malformed, TooComplex}` deterministically within a bounded backtracking budget so malicious or pathological graphs cannot hang the kernel or installer.
- **Output:** Produces `Vec<PlanItem>` with verified `sha256` and `size`; `plan_initial_bundle_install` performs duplicate-ID and SHA-256 preflight validation.

## 2. Universal Topological Dependency & Diagnostic Resolver (`pure/compat_diag.rs`)

- **Topological Sort (`DepGraph::resolve`):** Resolves native, PE DLL, ELF `.so`, and managed assembly dependency DAGs in deterministic install/load order.
- **Cycle & Architecture Mismatch Detection:** Explicitly rejects dependency cycles and cross-architecture mismatches (e.g., PE32 `0x14c` importing PE32+ `0x8664` DLL without WOW64 bridge) before execution.
- **Structured Diagnostics (`CompatDiagnostic`):** Categorizes failures into `MissingApi`, `MissingDll`, `MissingSharedLib`, `MissingSymbol`, `MissingRuntime`, `UnsupportedSyscall`, `UnsupportedIoctl`, `AbiMismatch`, `PermissionFailure`, `FilesystemIncompat`, `DependencyConflict`, and `Crash`, with deterministic `dedup_key()`.

## 3. Managed (.NET) Dependency Resolution (`pure/dotnet_compat.rs`)

- `resolve_managed_deps` inspects `IMAGE_COR20_HEADER` and `BSJB` metadata (`CoreClr` vs `FrameworkLegacy` vs `NativeAot`) and maps Target Framework Monikers (TFMs) against available runtime contracts without bundling proprietary .NET Framework binaries.
