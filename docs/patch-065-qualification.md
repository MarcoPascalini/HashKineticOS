# Patch 065 qualification — Ticket 016 (G01-B) & 001–015 reconciliation

## Implemented in Patch 065 (Ticket 016 / G01-B)
- **Trusted BAR extent provider & cross-device resource registry (`kernel/src/pure/pci_res.rs`, `kernel/src/drivers/pci.rs`):**
  - Boot-time serialized PCI BAR size-mask probing (`probe_trusted_bars()`, skipping active display controllers `class == 3`) with command-register decode masking and exact restore.
  - Cross-device BAR overlap detection, RAM overlap rejection against `frame::MAP`, PCI-to-PCI bridge forwarding window decoding (`BridgeWindows::decode`) and downstream containment validation.
  - Exclusive PCI function ownership (`claim_device` / `release_device`) and `authorize_mmio` / `authorize_msix_mmio`.
- **Safe MMIO mapping & authorized MSI-X access (`kernel/src/mm/paging.rs`, `kernel/src/drivers/pci.rs`):**
  - `paging::map_mmio_checked` validates alignment, physical bounds, and zero RAM overlap, maps missing 4 KiB pages with `W | nx() | PCD | PWT`, and verifies every page's attributes and translation.
  - `pci::map_authorized_bar`, `pci::read_msix_pba_authorized`, `pci::read_msix_table_entry_authorized`, and `pci::set_msix_function_mask_owned` require exclusive, conflict-free device ownership.
- **Interrupt lifecycle & cross-CPU drain (`kernel/src/pure/msi.rs`, `kernel/src/arch/idt.rs`, `kernel/src/arch/apic.rs`, `kernel/src/drivers/mod.rs`, `kernel/src/hal.rs`):**
  - `VectorRegistry` enforces `Reserved -> Registered -> Prepared -> Published -> Quiescing -> Drained -> Retired` and refuses unqualified hardware activation (`device_qualified == false`).
  - `apic::drain_vector_barrier` broadcasts `VEC_IRQ_DRAIN` (`0xF3`) across all online CPUs and verifies IRR/ISR are clear on every CPU.
  - `drivers::quiesce_and_retire_msi` and `hal::irq` expose full quiesce -> hardware mask -> in-flight drain -> cross-CPU APIC barrier -> retire.
- **Bridge-local routing & ACPI events / thermal / battery (`kernel/src/aml.rs`, `kernel/src/acpi.rs`, `kernel/src/pure/power_thermal.rs`, `kernel/src/power_state.rs`, `kernel/src/ui/desktop.rs`):**
  - `aml::init` scans all `PNP0A03`/`PNP0A08` roots with `_BBN` support and exposes `aml::route_for_any`.
  - `acpi::init_sci` activates shared legacy SCI (`sci_irq`) with W1C fixed power/sleep button handling deferred to `workqueue`, and falls back safely on hardware-reduced or uncovered systems.
  - Task-context AML thermal zone (`_TMP`) and battery (`PNP0C0A` `_STA`/`_BST`) discovery with CPU DTS and AC/desktop fallback, surfaced in `power_state` and System Information UI.

## Remaining for full 016 closure
- Separate physical-machine testing (physical PCIe bridges, real ACPI SCI/GPE/battery/thermal hardware, and physical MSI/MSI-X qualification). QEMU cannot certify physical hardware.
