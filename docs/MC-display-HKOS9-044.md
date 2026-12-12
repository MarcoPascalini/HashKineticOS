# Patch 044
Linux fallback NSS account files (existing files take precedence). DISPI mode switching for matching VirtualBox VGA/SVGA and Bochs PCI adapters only when firmware framebuffer matches BAR0 and active 32-bit BGR DISPI mode. Restricts modes to original mapped extent, retains stride, checks register readback. No VMSVGA native driver or acceleration. Build and VM tests pending.
