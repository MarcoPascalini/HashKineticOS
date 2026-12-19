# Patch 007 — exFAT allocation reporting
Apply after patches 001–006. Full replacement files.
Adds bounded single-FAT exFAT bitmap accounting to the existing mount-time usage cache, displayed by My Computer and Drive Properties. Unsupported metadata yields unknown capacity. Clarifies imported snapshot limitations in Drive Properties. No write permissions enabled. Compilation and runtime tests not performed; cargo unavailable. Full live VFS and mutation support remain outstanding.
