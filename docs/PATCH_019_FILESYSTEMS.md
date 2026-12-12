# Patch 019 — FAT stream failure atomicity

Based on Patch 018. Stream cursor changes are published only after successful reads and terminal FAT validation. Reject impossible file sizes and overflowing sector ranges. Drive Properties explains foreign write protection. Adds a retry regression fixture. No new write capability; compiler and guest tests not run.
