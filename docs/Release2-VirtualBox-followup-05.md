# Patch 05 — HKOS partition discovery
Existing HKOS GPT partitions take precedence over blank disk initialization. The system persistence engine records its exact disk/start identity; foreign discovery skips only that partition and reports other HKOS partitions as unavailable, without replay or writes. Drive properties explain the limitation. Signature detection is not filesystem validation. No secondary mount or VFS writes are implemented.

Manual regression: boot with an earlier blank disk and a later existing HKOSDATA disk; verify existing disk backs C: and blank disk is untouched. Boot with two HKOSDATA disks; verify secondary appears in df and My Computer, remains unavailable and unchanged. Repeat with failed system mount. Compile and run on VirtualBox before acceptance.
