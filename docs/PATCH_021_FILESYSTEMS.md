# Patch 021 — bounded FAT32 offset writes

Adds a copy-on-replace offset write API with checked bounds, zero-filled gaps and a regression test. Requires exclusive access; inherits existing mutation recovery limitations. Drive Properties reports experimental status. No VFS write enablement. Rust compilation and runtime tests not executed.
