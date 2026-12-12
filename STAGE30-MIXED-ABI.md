# Stage 30 — mixed ABI acceptance

The existing process loader selects PE or Linux ELF per process, and syscall dispatch checks the current process. This patch exposes that selection in `ps` and adds `mixrun`, a shell smoke test. It does not introduce a VM or a global personality switch.

Build fixtures under Linux/WSL with `bash tools/qemu-acceptance/mixed-tests/build.sh /tmp/hkos-mixed` (gcc with static libc, clang and lld-link required). Prebuilt fixtures are included in the mixed-tests/fixtures directory. Copy both binaries to an accessible guest volume; Linux executable permissions must be available. In HKOS terminal, use actual guest paths, e.g. `mixrun /home/user/mixwin.exe /home/user/mixlinux`. Both programs emit five messages at one-second intervals. Require `MIXRUN overlap=true`, both message streams and `MIXRUN PASS`. `ps` now includes ABI after HND. The test checks a single overlapping live-process snapshot and successful exits, not simultaneous CPU instruction execution or GUI interoperability. A hung child can block the test; use a host-side VM timeout. Paths containing spaces are not supported by mixrun. Existing background launch syntax `run <path> &` remains available.

Next acceptance gates: repeat on 1/4 CPUs, dynamic ELF and PE DLL fixtures, mixed filesystem/network workloads, crash isolation, GUI focus/input/clipboard, thread synchronization, process lifecycle and resource reclamation. Do not claim compatibility for applications not actually tested.

Validation here: both C fixtures compiled with gcc/clang/lld-link; file formats inspected. Rust toolchain unavailable; no kernel build or guest execution. New sh.rs is based on the original project archive; compare local modifications before replacement.
