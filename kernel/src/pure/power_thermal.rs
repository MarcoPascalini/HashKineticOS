// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! CPU power-state, thermal zone policy, and suspend/hibernation state validation.
use crate::storage::crc32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerGovernor {
    Performance,
    Balanced,
    PowerSaver,
}

impl PowerGovernor {
    /// Intel IA32_ENERGY_PERF_BIAS (0=performance, 6=balanced, 15=power-save).
    pub const fn energy_perf_bias(self) -> u64 {
        match self {
            Self::Performance => 0,
            Self::Balanced => 6,
            Self::PowerSaver => 15,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuPowerCaps {
    pub dts: bool,
    pub ptm: bool,
    pub turbo: bool,
    pub hwp: bool,
    pub aperf_mperf: bool,
    pub mwait: bool,
    pub mwait_c1_substates: u8,
}

impl CpuPowerCaps {
    /// Decode from CPUID leaf 0x05 (ECX, EDX) and leaf 0x06 (EAX, ECX).
    pub const fn from_cpuid(leaf5_ecx: u32, leaf5_edx: u32, leaf6_eax: u32, leaf6_ecx: u32) -> Self {
        Self {
            dts: (leaf6_eax & (1 << 0)) != 0,
            turbo: (leaf6_eax & (1 << 1)) != 0,
            ptm: (leaf6_eax & (1 << 6)) != 0,
            hwp: (leaf6_eax & (1 << 7)) != 0,
            aperf_mperf: (leaf6_ecx & (1 << 0)) != 0,
            mwait: (leaf5_ecx & (1 << 0)) != 0,
            mwait_c1_substates: ((leaf5_edx >> 4) & 0xF) as u8,
        }
    }
}

/// Decode Intel IA32_THERM_STATUS (0x19C) or IA32_PACKAGE_THERM_STATUS (0x1B1) into millicelsius.
pub const fn decode_dts_millic(msr: u64, tj_max_c: i32) -> Option<i32> {
    if (msr & (1 << 31)) == 0 {
        return None;
    }
    let delta = ((msr >> 16) & 0x7F) as i32;
    let c = tj_max_c - delta;
    Some(c * 1000)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalAction {
    Normal,
    ActiveCooling,
    PassiveThrottle(u8),
    CriticalShutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThermalPolicy {
    pub active_mc: i32,
    pub passive_mc: i32,
    pub critical_mc: i32,
    pub hysteresis_mc: i32,
}

impl Default for ThermalPolicy {
    fn default() -> Self {
        Self {
            active_mc: 65_000,
            passive_mc: 85_000,
            critical_mc: 105_000,
            hysteresis_mc: 3_000,
        }
    }
}

impl ThermalPolicy {
    pub fn evaluate(self, temp_mc: i32, prev: ThermalAction) -> ThermalAction {
        if temp_mc >= self.critical_mc {
            return ThermalAction::CriticalShutdown;
        }
        if temp_mc >= self.passive_mc {
            let over = ((temp_mc - self.passive_mc) / 2_000).clamp(1, 5) as u8;
            return ThermalAction::PassiveThrottle((over * 15).min(75));
        }
        if matches!(prev, ThermalAction::PassiveThrottle(_)) && temp_mc > self.passive_mc - self.hysteresis_mc {
            return prev;
        }
        if temp_mc >= self.active_mc {
            return ThermalAction::ActiveCooling;
        }
        if prev == ThermalAction::ActiveCooling && temp_mc > self.active_mc - self.hysteresis_mc {
            return ThermalAction::ActiveCooling;
        }
        ThermalAction::Normal
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepState {
    S0Working,
    S1Standby,
    S3SuspendToRam,
    S4HibernateToDisk,
    S5SoftOff,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SleepCapabilities {
    pub s3_slp_typ: Option<u8>,
    pub s4_slp_typ: Option<u8>,
    pub s5_slp_typ: Option<u8>,
    pub wakeup_vector_ready: bool,
    pub swap_storage_ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuspendError {
    Unsupported,
    PageCacheDirty,
    VolumeDirty,
    DiskFlushFailed,
    NoWakeupVector,
    NoHibernateStorage,
}

pub fn check_suspend_readiness(
    state: SleepState,
    caps: &SleepCapabilities,
    page_cache_clean: bool,
    volume_clean: bool,
    disks_flushed: bool,
) -> Result<u8, SuspendError> {
    if !page_cache_clean { return Err(SuspendError::PageCacheDirty); }
    if !volume_clean { return Err(SuspendError::VolumeDirty); }
    if !disks_flushed { return Err(SuspendError::DiskFlushFailed); }
    match state {
        SleepState::S3SuspendToRam => {
            let typ = caps.s3_slp_typ.ok_or(SuspendError::Unsupported)?;
            if !caps.wakeup_vector_ready { return Err(SuspendError::NoWakeupVector); }
            Ok(typ)
        }
        SleepState::S4HibernateToDisk => {
            let typ = caps.s4_slp_typ.ok_or(SuspendError::Unsupported)?;
            if !caps.swap_storage_ready { return Err(SuspendError::NoHibernateStorage); }
            Ok(typ)
        }
        SleepState::S5SoftOff => caps.s5_slp_typ.ok_or(SuspendError::Unsupported),
        SleepState::S0Working | SleepState::S1Standby => Ok(0),
    }
}

pub const HIBERNATE_MAGIC: &[u8; 8] = b"HKHIB001";
pub const HIBERNATE_HEADER_SIZE: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HibernateHeader {
    pub version: u32,
    pub flags: u32,
    pub kernel_cr3: u64,
    pub resume_rip: u64,
    pub image_pages: u64,
    pub image_bytes: u64,
    pub image_sha256: [u8; 32],
}

impl HibernateHeader {
    pub fn encode(&self) -> [u8; HIBERNATE_HEADER_SIZE] {
        let mut b = [0u8; HIBERNATE_HEADER_SIZE];
        b[0..8].copy_from_slice(HIBERNATE_MAGIC);
        b[8..12].copy_from_slice(&self.version.to_le_bytes());
        b[12..16].copy_from_slice(&self.flags.to_le_bytes());
        b[16..24].copy_from_slice(&self.kernel_cr3.to_le_bytes());
        b[24..32].copy_from_slice(&self.resume_rip.to_le_bytes());
        b[32..40].copy_from_slice(&self.image_pages.to_le_bytes());
        b[40..48].copy_from_slice(&self.image_bytes.to_le_bytes());
        b[48..80].copy_from_slice(&self.image_sha256);
        let c = crc32(&b[..92]);
        b[92..96].copy_from_slice(&c.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < HIBERNATE_HEADER_SIZE || &b[0..8] != HIBERNATE_MAGIC {
            return None;
        }
        let expected = u32::from_le_bytes(b[92..96].try_into().ok()?);
        if crc32(&b[..92]) != expected {
            return None;
        }
        let version = u32::from_le_bytes(b[8..12].try_into().ok()?);
        if version != 1 {
            return None;
        }
        let flags = u32::from_le_bytes(b[12..16].try_into().ok()?);
        let kernel_cr3 = u64::from_le_bytes(b[16..24].try_into().ok()?);
        let resume_rip = u64::from_le_bytes(b[24..32].try_into().ok()?);
        let image_pages = u64::from_le_bytes(b[32..40].try_into().ok()?);
        let image_bytes = u64::from_le_bytes(b[40..48].try_into().ok()?);
        if kernel_cr3 == 0 || resume_rip == 0 || image_pages == 0 || image_bytes == 0 {
            return None;
        }
        let mut image_sha256 = [0u8; 32];
        image_sha256.copy_from_slice(&b[48..80]);
        Some(Self { version, flags, kernel_cr3, resume_rip, image_pages, image_bytes, image_sha256 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thermal_hysteresis_and_critical_trip() {
        let pol = ThermalPolicy::default();
        assert_eq!(pol.evaluate(50_000, ThermalAction::Normal), ThermalAction::Normal);
        assert_eq!(pol.evaluate(66_000, ThermalAction::Normal), ThermalAction::ActiveCooling);
        assert_eq!(pol.evaluate(64_000, ThermalAction::ActiveCooling), ThermalAction::ActiveCooling);
        assert_eq!(pol.evaluate(61_000, ThermalAction::ActiveCooling), ThermalAction::Normal);
        assert!(matches!(pol.evaluate(87_000, ThermalAction::ActiveCooling), ThermalAction::PassiveThrottle(_)));
        assert_eq!(pol.evaluate(106_000, ThermalAction::Normal), ThermalAction::CriticalShutdown);
        assert_eq!(decode_dts_millic((1 << 31) | (25 << 16), 100), Some(75_000));
        assert_eq!(decode_dts_millic(25 << 16, 100), None);
    }

    #[test]
    fn suspend_and_hibernate_validation() {
        let mut caps = SleepCapabilities { s3_slp_typ: Some(5), s4_slp_typ: Some(6), s5_slp_typ: Some(7), wakeup_vector_ready: false, swap_storage_ready: false };
        assert_eq!(check_suspend_readiness(SleepState::S3SuspendToRam, &caps, true, true, true), Err(SuspendError::NoWakeupVector));
        caps.wakeup_vector_ready = true;
        assert_eq!(check_suspend_readiness(SleepState::S3SuspendToRam, &caps, true, true, true), Ok(5));
        assert_eq!(check_suspend_readiness(SleepState::S4HibernateToDisk, &caps, true, true, true), Err(SuspendError::NoHibernateStorage));
        caps.swap_storage_ready = true;
        assert_eq!(check_suspend_readiness(SleepState::S4HibernateToDisk, &caps, false, true, true), Err(SuspendError::PageCacheDirty));
        assert_eq!(check_suspend_readiness(SleepState::S4HibernateToDisk, &caps, true, true, true), Ok(6));

        let hdr = HibernateHeader { version: 1, flags: 0, kernel_cr3: 0x2000, resume_rip: 0xFFFF_8000_0000_1000, image_pages: 1024, image_bytes: 4096 * 1024, image_sha256: [0xAB; 32] };
        let mut raw = hdr.encode();
        assert_eq!(HibernateHeader::decode(&raw), Some(hdr));
        raw[93] ^= 1;
        assert_eq!(HibernateHeader::decode(&raw), None);
    }
}

/// ACPI legacy fixed-event register layout. Discovery only: no I/O or event acknowledgement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedEventLayout {
    pub sci: u16,
    pub pm1a: Option<u16>,
    pub pm1b: Option<u16>,
    pub event_len: u8,
    pub power_button_fixed: bool,
    pub sleep_button_fixed: bool,
    pub hardware_reduced: bool,
}

pub fn fixed_event_layout(f: &[u8]) -> Option<FixedEventLayout> {
    if f.len() < 116 || &f[..4] != b"FACP" { return None; }
    let flags = u32::from_le_bytes(f[112..116].try_into().ok()?);
    let len = f[88];
    let reduced = flags & (1 << 20) != 0;
    let port = |offset: usize| {
        let base = u32::from_le_bytes(f[offset..offset+4].try_into().ok()?);
        if reduced || len != 4 || base == 0 || base.checked_add(u32::from(len)-1)? > 65535 { None } else { Some(base as u16) }
    };
    Some(FixedEventLayout { sci: u16::from_le_bytes(f[46..48].try_into().ok()?),
        pm1a: port(56), pm1b: port(60), event_len: len,
        power_button_fixed: !reduced && flags & (1 << 4) == 0,
        sleep_button_fixed: !reduced && flags & (1 << 5) == 0,
        hardware_reduced: reduced })
}

#[cfg(test)]
mod fixed_event_tests {
    use super::*;
    #[test]
    fn legacy_layout_and_invalid_ports() {
        let mut f = [0u8; 116]; f[..4].copy_from_slice(b"FACP");
        f[46..48].copy_from_slice(&9u16.to_le_bytes());
        f[56..60].copy_from_slice(&0x400u32.to_le_bytes()); f[88] = 4;
        let l = fixed_event_layout(&f).unwrap();
        assert_eq!(l.pm1a, Some(0x400)); assert_eq!(l.pm1b, None); assert_eq!(l.sci, 9);
        f[56..60].copy_from_slice(&65534u32.to_le_bytes());
        assert_eq!(fixed_event_layout(&f).unwrap().pm1a, None);
        assert!(fixed_event_layout(&f[..115]).is_none());
    }
    #[test]
    fn reduced_hardware_has_no_legacy_ports() {
        let mut f = [0u8; 116]; f[..4].copy_from_slice(b"FACP");
        f[56..60].copy_from_slice(&0x400u32.to_le_bytes()); f[88] = 4;
        f[112..116].copy_from_slice(&(1u32 << 20).to_le_bytes());
        let l = fixed_event_layout(&f).unwrap();
        assert!(l.hardware_reduced); assert_eq!(l.pm1a, None); assert!(!l.power_button_fixed);
    }
}

/// Fixed button events are write-one-to-clear. Never acknowledge disabled or
/// unrelated status bits, and never treat control-method buttons as fixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedButtonEvents {
    pub power: bool,
    pub sleep: bool,
    pub acknowledge: u16,
}

pub fn decode_fixed_buttons(layout: &FixedEventLayout, status: u16, enable: u16) -> FixedButtonEvents {
    let mut supported = 0u16;
    if !layout.hardware_reduced && layout.event_len == 4 && (layout.pm1a.is_some() || layout.pm1b.is_some()) {
        if layout.power_button_fixed { supported |= 1 << 8; }
        if layout.sleep_button_fixed { supported |= 1 << 9; }
    }
    let acknowledge = status & enable & supported;
    FixedButtonEvents { power: acknowledge & (1 << 8) != 0, sleep: acknowledge & (1 << 9) != 0, acknowledge }
}

#[cfg(test)]
mod fixed_button_tests {
    use super::*;
    fn layout() -> FixedEventLayout {
        FixedEventLayout { sci: 9, pm1a: Some(0x400), pm1b: None, event_len: 4, power_button_fixed: true, sleep_button_fixed: true, hardware_reduced: false }
    }
    #[test]
    fn only_enabled_supported_buttons_are_acknowledged() {
        let l = layout();
        let e = decode_fixed_buttons(&l, 0xffff, 0x0101);
        assert_eq!(e, FixedButtonEvents { power: true, sleep: false, acknowledge: 0x100 });
        assert_eq!(decode_fixed_buttons(&l, 0xffff, 0xffff).acknowledge, 0x300);
        assert_eq!(decode_fixed_buttons(&l, 0, 0xffff).acknowledge, 0);
    }
    #[test]
    fn unsupported_layouts_and_control_method_buttons_are_ignored() {
        let mut l = layout();
        l.power_button_fixed = false;
        assert_eq!(decode_fixed_buttons(&l, 0xffff, 0xffff).acknowledge, 0x200);
        l.hardware_reduced = true;
        assert_eq!(decode_fixed_buttons(&l, 0xffff, 0xffff).acknowledge, 0);
        l.hardware_reduced = false; l.pm1a = None;
        assert_eq!(decode_fixed_buttons(&l, 0xffff, 0xffff).acknowledge, 0);
    }
}

/// Decode each bank independently: status in one bank must never be combined
/// with enable bits from another. Absent banks cannot generate events.
pub fn decode_button_banks(layout: &FixedEventLayout, a: (u16,u16), b: (u16,u16)) -> [FixedButtonEvents; 2] {
    let empty = FixedButtonEvents { power: false, sleep: false, acknowledge: 0 };
    [if layout.pm1a.is_some() { decode_fixed_buttons(layout, a.0, a.1) } else { empty },
     if layout.pm1b.is_some() { decode_fixed_buttons(layout, b.0, b.1) } else { empty }]
}

#[cfg(test)]
mod button_bank_tests {
    use super::*;
    #[test]
    fn banks_are_independent() {
        let mut l = FixedEventLayout { sci: 9, pm1a: Some(0x400), pm1b: Some(0x404), event_len: 4, power_button_fixed: true, sleep_button_fixed: true, hardware_reduced: false };
        let e = decode_button_banks(&l, (0x100,0x200), (0x200,0x100));
        assert_eq!(e[0].acknowledge | e[1].acknowledge, 0);
        let e = decode_button_banks(&l, (0x100,0x100), (0x200,0x200));
        assert!(e[0].power && e[1].sleep);
        l.pm1b = None;
        assert_eq!(decode_button_banks(&l, (0,0), (0x200,0x200))[1].acknowledge, 0);
    }
}

/// ACPI General Purpose Event (GPE) block layout from FADT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpeBlockLayout {
    pub gpe0_port: Option<u16>,
    pub gpe0_bytes: u8,
    pub gpe1_port: Option<u16>,
    pub gpe1_bytes: u8,
    pub gpe1_base: u8,
}

pub fn decode_gpe_layout(f: &[u8]) -> Option<GpeBlockLayout> {
    if f.len() < 96 || &f[..4] != b"FACP" { return None; }
    let gpe0_len = f[92];
    let gpe1_len = f[93];
    let gpe1_base = f[94];
    let valid_port = |off: usize, bytes: u8| -> Option<u16> {
        if bytes == 0 || bytes % 2 != 0 || bytes > 16 { return None; }
        let base = u32::from_le_bytes(f[off..off + 4].try_into().ok()?);
        if base == 0 || base.checked_add(u32::from(bytes) - 1)? > 65535 { None } else { Some(base as u16) }
    };
    Some(GpeBlockLayout {
        gpe0_port: valid_port(80, gpe0_len),
        gpe0_bytes: gpe0_len,
        gpe1_port: valid_port(84, gpe1_len),
        gpe1_bytes: gpe1_len,
        gpe1_base,
    })
}

/// Decode ACPI `_TMP` (tenths of Kelvin) to millicelsius, rejecting bogus out-of-range values.
pub const fn decode_acpi_temp_dk(raw_dk: u64) -> Option<i32> {
    if raw_dk < 2000 || raw_dk > 4500 { return None; }
    Some(((raw_dk as i32) - 2732) * 100)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcpiBatteryStatus {
    pub discharging: bool,
    pub charging: bool,
    pub critical: bool,
    pub present_rate: u32,
    pub remaining_capacity: u32,
    pub present_voltage: u32,
}

pub fn decode_bst(fields: &[u64; 4]) -> Option<AcpiBatteryStatus> {
    let state = u32::try_from(fields[0]).ok()?;
    if state & !0x7 != 0 || (state & 0x3) == 0x3 { return None; }
    let rate = if fields[1] == u64::MAX || fields[1] == 0xFFFF_FFFF { 0 } else { u32::try_from(fields[1]).ok()? };
    let cap = if fields[2] == u64::MAX || fields[2] == 0xFFFF_FFFF { 0 } else { u32::try_from(fields[2]).ok()? };
    let volt = if fields[3] == u64::MAX || fields[3] == 0xFFFF_FFFF { 0 } else { u32::try_from(fields[3]).ok()? };
    Some(AcpiBatteryStatus {
        discharging: state & 1 != 0,
        charging: state & 2 != 0,
        critical: state & 4 != 0,
        present_rate: rate,
        remaining_capacity: cap,
        present_voltage: volt,
    })
}

#[cfg(test)]
mod acpi_sensor_tests {
    use super::*;
    #[test]
    fn gpe_temp_and_battery_decoding() {
        let mut f = [0u8; 96];
        f[..4].copy_from_slice(b"FACP");
        f[80..84].copy_from_slice(&0x620u32.to_le_bytes());
        f[92] = 4;
        let g = decode_gpe_layout(&f).unwrap();
        assert_eq!(g.gpe0_port, Some(0x620));
        assert_eq!(g.gpe1_port, None);
        assert_eq!(decode_acpi_temp_dk(3002), Some(27_000));
        assert_eq!(decode_acpi_temp_dk(0), None);
        assert_eq!(decode_acpi_temp_dk(9999), None);
        let bst = decode_bst(&[1, 12000, 45000, 11400]).unwrap();
        assert!(bst.discharging && !bst.charging && bst.remaining_capacity == 45000);
        assert!(decode_bst(&[3, 0, 0, 0]).is_none());
    }
}
