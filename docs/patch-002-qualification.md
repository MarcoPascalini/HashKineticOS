# Patch 002 — BUILD-01

Run `./scripts/build-evidence.ps1 -Profile release` and repeat with debug on Windows.
Evidence is under build/evidence-<profile>. The CI workflow runs both profiles on
separate Windows runners. Existing preview publication remains unchanged.
Run test-bios.ps1 and test-boot.ps1 after successful builds. Compare artifact hashes
from independent clean builds before claiming bit reproducibility. Test missing
user binaries and lockfile mismatch on disposable source copies only.

Host-only checks: Python source inventory generation/verification and YAML parsing.
Not run: Rust, PowerShell, CI, QEMU, negative build tests. No ticket qualification.
Git review and ticket mapping from Patch 001 remain pending. CI action major tags
are not immutable commit pins. Direct Cargo invocations outside the shared helper
are not globally locked. Root library tests now build userspace first in test.ps1.
