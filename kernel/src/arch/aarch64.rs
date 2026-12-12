// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! ARM64 (AArch64) architecture backend preparation.
//! Uses pure descriptor/GIC/PSCI definitions from `hkos_kernel::aarch64`.
//! Target-specific assembly instructions are compiled only on `target_arch = "aarch64"`.
#[allow(unused_imports)]
pub use hkos_kernel::aarch64::{
    Aarch64TrapFrame, GICC_CTLR, GICC_EOIR, GICC_IAR, GICC_PMR, GICD_CTLR, GICD_ISENABLER,
    GICD_TYPER, MAIR_VALUE, PAGE_SIZE, PSCI_CPU_ON_64, PSCI_SYSTEM_OFF, PSCI_SYSTEM_RESET,
    leaf_pte, table_indices,
};

#[cfg(target_arch = "aarch64")]
pub mod native {
    use core::arch::asm;

    #[inline]
    pub fn enable_interrupts() { unsafe { asm!("msr daifclr, #2", options(nomem, nostack)); } }
    #[inline]
    pub fn disable_interrupts() { unsafe { asm!("msr daifset, #2", options(nomem, nostack)); } }
    #[inline]
    pub fn wait_for_interrupt() { unsafe { asm!("wfi", options(nomem, nostack)); } }
    #[inline]
    pub fn counter() -> u64 {
        let v: u64;
        unsafe { asm!("mrs {}, cntpct_el0", out(reg) v, options(nomem, nostack)); }
        v
    }
    #[inline]
    pub fn counter_freq() -> u64 {
        let v: u64;
        unsafe { asm!("mrs {}, cntfrq_el0", out(reg) v, options(nomem, nostack)); }
        v
    }
    pub unsafe fn psci_hvc(func: u32, a1: u64, a2: u64, a3: u64) -> i64 {
        let ret: i64;
        asm!("hvc #0", inlateout("x0") func as u64 => ret, in("x1") a1, in("x2") a2, in("x3") a3, options(nomem, nostack));
        ret
    }
}
