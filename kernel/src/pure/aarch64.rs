// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! ARM64 (AArch64) architecture preparation: 4 KiB 4-level translation table descriptors,
//! GICv2/v3 MMIO constants, PSCI function IDs, and exception frame ABI layout.

pub const PAGE_SIZE: u64 = 4096;
pub const PTE_VALID: u64 = 1 << 0;
pub const PTE_TABLE: u64 = 1 << 1;
pub const PTE_PAGE: u64 = 1 << 1;
pub const PTE_AF: u64 = 1 << 10;
pub const PTE_SH_INNER: u64 = 3 << 8;
pub const PTE_AP_RW_EL1: u64 = 0 << 6;
pub const PTE_AP_RW_EL0: u64 = 1 << 6;
pub const PTE_AP_RO_EL1: u64 = 2 << 6;
pub const PTE_AP_RO_EL0: u64 = 3 << 6;
pub const PTE_PXN: u64 = 1 << 53;
pub const PTE_UXN: u64 = 1 << 54;
pub const PTE_ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;

/// Normal write-back cacheable MAIR index 0; device-nGnRnE MAIR index 1.
pub const MAIR_NORMAL_WB: u64 = 0xFF;
pub const MAIR_DEVICE_NGNRNE: u64 = 0x00;
pub const MAIR_VALUE: u64 = MAIR_NORMAL_WB | (MAIR_DEVICE_NGNRNE << 8);

/// Standard PSCI 0.2+ SMC/HVC64 function IDs.
pub const PSCI_VERSION: u32 = 0x8400_0000;
pub const PSCI_CPU_SUSPEND_64: u32 = 0xC400_0001;
pub const PSCI_CPU_OFF: u32 = 0x8400_0002;
pub const PSCI_CPU_ON_64: u32 = 0xC400_0003;
pub const PSCI_SYSTEM_OFF: u32 = 0x8400_0008;
pub const PSCI_SYSTEM_RESET: u32 = 0x8400_0009;

/// GICv2 / GICv3 distributor and CPU interface offsets.
pub const GICD_CTLR: usize = 0x0000;
pub const GICD_TYPER: usize = 0x0004;
pub const GICD_ISENABLER: usize = 0x0100;
pub const GICD_ICPENDR: usize = 0x0280;
pub const GICD_ITARGETSR: usize = 0x0800;
pub const GICC_CTLR: usize = 0x0000;
pub const GICC_PMR: usize = 0x0004;
pub const GICC_IAR: usize = 0x000C;
pub const GICC_EOIR: usize = 0x0010;
pub const GICD_IROUTER_BASE: usize = 0x6000;
pub const GICR_STRIDE: usize = 0x20000;
pub const GICR_SGI_OFFSET: usize = 0x10000;
pub const GIC_SPI_BASE: u32 = 32;
pub const GIC_SPI_MAX: u32 = 1019;

/// Convert a Shared Peripheral Interrupt (SPI) index into its GIC INTID (`32 + spi`).
pub const fn gic_spi_irq(spi: u32) -> Option<u32> {
    let irq = GIC_SPI_BASE.saturating_add(spi);
    if irq <= GIC_SPI_MAX { Some(irq) } else { None }
}

/// Byte offset of `GICD_IROUTER<n>` for a valid SPI INTID (`32..=1019`).
pub const fn gicd_irouter_offset(irq: u32) -> Option<usize> {
    if irq < GIC_SPI_BASE || irq > GIC_SPI_MAX { return None; }
    Some(GICD_IROUTER_BASE + (irq as usize) * 8)
}

/// Compute an ARM64 PCIe ECAM configuration MMIO address with bounds and alignment checks.
pub const fn ecam_mmio_address(
    ecam_base: u64,
    bus_start: u8,
    bus_end: u8,
    bus: u8,
    dev: u8,
    func: u8,
    reg: u16,
    width: u16,
) -> Option<u64> {
    if bus < bus_start || bus > bus_end || dev >= 32 || func >= 8 { return None; }
    if !matches!(width, 1 | 2 | 4) || reg % width != 0 { return None; }
    let Some(end) = reg.checked_add(width) else { return None; };
    if end > 4096 { return None; }
    let rel_bus = (bus - bus_start) as u64;
    let offset = (rel_bus << 20) | ((dev as u64) << 15) | ((func as u64) << 12) | (reg as u64);
    ecam_base.checked_add(offset)
}

/// Encode a 4 KiB table descriptor pointing to a 4 KiB-aligned next-level page table.
pub const fn table_pte(next_table_phys: u64) -> Option<u64> {
    if next_table_phys & (PAGE_SIZE - 1) != 0 || (next_table_phys & !PTE_ADDR_MASK) != 0 {
        return None;
    }
    Some(next_table_phys | PTE_VALID | PTE_TABLE)
}

/// Encode a 4 KiB leaf page-table entry for AArch64 EL0/EL1 mappings.
pub const fn leaf_pte(phys: u64, user: bool, writable: bool, executable: bool, device: bool) -> u64 {
    let ap = match (user, writable) {
        (false, true) => PTE_AP_RW_EL1,
        (false, false) => PTE_AP_RO_EL1,
        (true, true) => PTE_AP_RW_EL0,
        (true, false) => PTE_AP_RO_EL0,
    };
    let xn = if executable {
        if user { PTE_PXN } else { PTE_UXN }
    } else {
        PTE_PXN | PTE_UXN
    };
    let attr = if device { 1 << 2 } else { 0 };
    (phys & PTE_ADDR_MASK) | PTE_VALID | PTE_PAGE | PTE_AF | PTE_SH_INNER | ap | xn | attr
}

/// Extract the 4-level translation table indices for a 48-bit virtual address.
pub const fn table_indices(va: u64) -> [usize; 4] {
    [
        ((va >> 39) & 0x1FF) as usize,
        ((va >> 30) & 0x1FF) as usize,
        ((va >> 21) & 0x1FF) as usize,
        ((va >> 12) & 0x1FF) as usize,
    ]
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Aarch64TrapFrame {
    pub x: [u64; 31],
    pub sp_el0: u64,
    pub elr_el1: u64,
    pub spsr_el1: u64,
    pub esr_el1: u64,
    pub far_el1: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_wx_leaf_ptes_and_indices() {
        let rx_user = leaf_pte(0x4000_1000, true, false, true, false);
        assert_eq!(rx_user & PTE_ADDR_MASK, 0x4000_1000);
        assert_ne!(rx_user & PTE_PXN, 0);
        assert_eq!(rx_user & PTE_UXN, 0);
        assert_eq!(rx_user & PTE_AP_RO_EL0, PTE_AP_RO_EL0);

        let rw_kernel = leaf_pte(0x8000_2000, false, true, false, true);
        assert_ne!(rw_kernel & PTE_PXN, 0);
        assert_ne!(rw_kernel & PTE_UXN, 0);
        assert_ne!(rw_kernel & (1 << 2), 0);

        assert_eq!(table_indices(0xFFFF_8000_0020_1000), [256, 0, 1, 1]);
        assert_eq!(core::mem::size_of::<Aarch64TrapFrame>(), 36 * 8);
    }

    #[test]
    fn arm64_pci_ecam_and_gic_foundations() {
        assert_eq!(ecam_mmio_address(0x40_1000_0000, 0, 15, 1, 2, 3, 0x10, 4), Some(0x40_1011_3010));
        assert_eq!(ecam_mmio_address(0x40_1000_0000, 0, 15, 16, 0, 0, 0, 4), None);
        assert_eq!(ecam_mmio_address(0x40_1000_0000, 0, 15, 0, 32, 0, 0, 4), None);
        assert_eq!(ecam_mmio_address(0x40_1000_0000, 0, 15, 0, 0, 0, 0x1001, 4), None);
        assert_eq!(ecam_mmio_address(0x40_1000_0000, 0, 15, 0, 0, 0, 0x0ffe, 4), None);

        assert_eq!(gic_spi_irq(0), Some(32));
        assert_eq!(gic_spi_irq(987), Some(1019));
        assert_eq!(gic_spi_irq(988), None);
        assert_eq!(gicd_irouter_offset(32), Some(0x6100));
        assert_eq!(gicd_irouter_offset(31), None);

        assert_eq!(table_pte(0x4000_2000), Some(0x4000_2003));
        assert_eq!(table_pte(0x4000_2001), None);
    }
}
