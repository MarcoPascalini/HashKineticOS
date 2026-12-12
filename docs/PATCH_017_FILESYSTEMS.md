# Patch 017 — filesystem correctness and access reporting (partial Task 001)

Corrects FAT snapshot reads to honor the selected FAT32 table, rejects invalid active table indices, reads only the required FAT entry bytes, and ignores reserved high cluster words on FAT12/16. The FAT12 fixture now exercises a nonzero reserved high word. This PC and Drive Properties share an access label that distinguishes volatile RAM, persistent read/write, snapshot reads and FAT32 live file reads.

No foreign write permission is enabled. Full native read/write for FAT12/16/32, exFAT, NTFS, ext4, Btrfs and XFS remains outstanding. Existing HKFS2 behavior is unchanged. No compiler or guest runtime was available in this environment; the changed regression fixture has not been executed. Run existing kernel host tests and desktop/storage acceptance tests before deployment.
