# Patch 061
MSI configuration-space mask/pending inspection uses existing serialized snapshot. Checks MMC/MME, layout bounds and repeated register reads. No hardware writes; repeated reads are not atomic hardware snapshots or drain proof. MSI-X PBA MMIO remains blocked. Added pure regression test for both layouts and invalid bounds. Rust/QEMU execution pending.
