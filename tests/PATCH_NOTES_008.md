# Patch 008 — ext4 allocation accounting
Based on HKOS4 and Patch 007. Requires previous patches.
Adds bounded ext4 superblock counter reading and connects it to the existing My Computer usage bar and drive properties. Dirty, recovery-needed and bigalloc volumes report unknown capacity. Counters are not independently verified against allocation bitmaps or checksums; free space includes reserved blocks. No write access is enabled. Rust compilation and QEMU tests not run.
