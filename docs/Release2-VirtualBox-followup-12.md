# Patch 12 — mount/installer exclusion

Reject overlapping or out-of-range GPT entries during foreign discovery. Serialize installer execution against foreign mount publication and reject targets with mounted secondary or system volumes. Existing installer error propagation is reused. This is conservative: even a read-only mounted target is refused. No explicit unmount or writable secondary mount is introduced. Other raw write paths are not covered by this exclusion. Compilation and runtime tests not run.
