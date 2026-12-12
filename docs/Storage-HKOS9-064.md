# Storage patch 064
Legacy FAT12/16 non-root directory expansion: zero new cluster, flush, link mirrored FAT, then publish entry. Fixed root remains bounded. Added 40-entry growth and reclamation regression fixture for both formats. Offline only; no compiler available. Growth may remain allocated if subsequent file creation fails.
