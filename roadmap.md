<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Roadmap (current)
Graphics plan from "Current starting point" (GFX-01..23), then desktop apps.
- [x] GFX-02 wakeable input wait (no 30 ms poll), bounded queue with drop counter, button-preserving motion coalescing — VM suite passes
- [x] GFX-03 pointer-only presentation (saved background, clipped rects) — VM mouse/keyboard suite 3 of 4 runs all-pass (1 button-click miss); latency/pixel stress tests still open
- [ ] GFX-01 / GFX-07 baseline + before/after timing (needs serial timing probes and matched runs on Marco's Windows host)
- [ ] GFX-04 damage regions + caches, GFX-05 slow work off UI path, GFX-06 adaptive effects
- [ ] GFX-08..11 PCI/BAR/MSI-X manager, DMA/IOMMU, display contracts, recovery
- [ ] GFX-12..16 virtio-gpu 2D driver first, then 3D (virgl) only if the Windows QEMU backend qualifies
- [ ] GFX-17..23 physical NVIDIA/AMD/Intel via Linux driver adapter layer — needs chosen hardware
- [x] This PC drives view (letters, double-click opens drive; C: shows used/free bar). Other formats show total only until their readers report free space
- [x] USB hotplug: plug-in auto-mount with remembered letters, safe unplug (tools/qemu-acceptance/usb_hotplug.py all pass); hubs behind a hot-plugged port and new partitions on existing disks only rescan on the next USB change
- [x] Task Manager (processes, CPU %, memory, threads, End task for own tasks/root; refreshes every 2 s) — VM test tools/qemu-acceptance/taskmgr.py all pass
- [x] hk get/remove/update/search on Debian 12 (QEMU test tools/qemu-acceptance/hk_packages.py all pass)
- [x] Add/Remove Programs on hk: installed/available browsing, dependency review, acknowledged setup-script warning, confirmed install/remove, background progress; QEMU 22 checks passed (Debian 12 repository only)
- [ ] Additional Ubuntu/Fedora repositories (separate from the current hk window)
- [x] Bootable UEFI disk image (mkliveusb, 512 MiB) delivered; boots to desktop in VM
