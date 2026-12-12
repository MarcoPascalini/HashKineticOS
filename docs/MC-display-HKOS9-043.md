# Patch 043
Display dispatch now exposes the current firmware mode and existing VirtIO modes. PCI graphics inventory identifies vendor families and VirtualBox/VMware adapters; this is detection, not native acceleration. No new hardware programming is performed.
PTY poll readiness respects VMIN for untimed noncanonical reads; timed reads retain byte readiness. Runtime and compilation unverified.
