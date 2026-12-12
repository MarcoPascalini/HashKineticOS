# Patch 020 — FAT32 rename primitive
Adds same-directory short-name rename on exclusively held checked FAT32 volumes, collision checks including raw aliases, readback and regression test. Drive Properties reports experimental status. No VFS write authorization changes. Compilation and guest tests not run (toolchain unavailable). Not full filesystem support.
