// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! CPU power-state management, thermal zone monitoring, and S3/S4 suspend & hibernation control.
use crate::arch::cpu;
use crate::sync::SpinLock;
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use hkos_kernel::events::EventTopic;
use hkos_kernel::power_thermal::{
    check_suspend_readiness, decode_dts_millic, AcpiBatteryStatus, CpuPowerCaps, HibernateHeader,
    PowerGovernor, SleepState, SuspendError, ThermalAction, ThermalPolicy,
};

static CAPS: SpinLock<CpuPowerCaps> = SpinLock::new(CpuPowerCaps {
    dts: false, ptm: false, turbo: false, hwp: false, aperf_mperf: false, mwait: false, mwait_c1_substates: 0,
});
static GOVERNOR: SpinLock<PowerGovernor> = SpinLock::new(PowerGovernor::Balanced);
static THERMAL_POLICY: SpinLock<ThermalPolicy> = SpinLock::new(ThermalPolicy {
    active_mc: 65_000, passive_mc: 85_000, critical_mc: 105_000, hysteresis_mc: 3_000,
});
static THERMAL_ACTION: SpinLock<ThermalAction> = SpinLock::new(ThermalAction::Normal);
static LAST_TEMP_MC: SpinLock<Option<i32>> = SpinLock::new(None);
static LAST_CHECK_TICK: AtomicU64 = AtomicU64::new(0);
static LAST_HIBERNATE: SpinLock<Option<HibernateHeader>> = SpinLock::new(None);
static LAST_AML_TEMPS: SpinLock<Vec<(String, i32)>> = SpinLock::new(Vec::new());
static LAST_BATTERIES: SpinLock<Vec<(String, AcpiBatteryStatus)>> = SpinLock::new(Vec::new());
static HAS_ACPI_SENSORS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn init() {
    let caps = cpu::read_power_caps();
    *CAPS.lock() = caps;
    apply_governor(PowerGovernor::Balanced);
    let temp = read_cpu_temp_millic();
    *LAST_TEMP_MC.lock() = temp;
    HAS_ACPI_SENSORS.store(
        !crate::aml::thermal_zone_paths().is_empty() || !crate::aml::battery_paths().is_empty(),
        Ordering::Release,
    );
    poll_acpi_sensors();
    crate::kprintln!(
        "HKOS_POWER_MGMT_OK dts={} ptm={} turbo={} hwp={} mwait={} temp_mc={:?} acpi_tz={} batteries={}",
        caps.dts, caps.ptm, caps.turbo, caps.hwp, caps.mwait, temp,
        LAST_AML_TEMPS.lock().len(), LAST_BATTERIES.lock().len()
    );
    if let Some(e) = crate::acpi::fixed_event_layout() {
        if e.power_button_fixed {
            crate::drivers::pnp::register_acpi("PNP0C0C", "0", "acpi-power-btn", "ACPI Power Button");
        }
        if e.sleep_button_fixed {
            crate::drivers::pnp::register_acpi("PNP0C0E", "0", "acpi-sleep-btn", "ACPI Sleep Button");
        }
    }
    for (idx, (path, _)) in LAST_AML_TEMPS.lock().clone().iter().enumerate() {
        crate::drivers::pnp::register_acpi("THERMAL", &format!("{}", idx), "acpi-thermal", path);
    }
    for (idx, (path, _)) in LAST_BATTERIES.lock().clone().iter().enumerate() {
        crate::drivers::pnp::register_acpi("PNP0C0A", &format!("{}", idx), "acpi-battery", path);
    }
}

/// Evaluate AML thermal zones and batteries in task context (never IRQ context).
pub fn poll_acpi_sensors() {
    let zones = crate::aml::eval_thermal_zones();
    let mut hottest: Option<i32> = None;
    for &(_, mc) in &zones {
        hottest = Some(hottest.map_or(mc, |prev| prev.max(mc)));
    }
    *LAST_AML_TEMPS.lock() = zones;
    let bats = crate::aml::eval_batteries();
    *LAST_BATTERIES.lock() = bats;
    if let Some(mc) = hottest {
        evaluate_thermal_reading(mc);
    }
}

pub fn aml_temps() -> Vec<(String, i32)> { LAST_AML_TEMPS.lock().clone() }
pub fn batteries() -> Vec<(String, AcpiBatteryStatus)> { LAST_BATTERIES.lock().clone() }
pub fn last_cpu_temp() -> Option<i32> { *LAST_TEMP_MC.lock() }

pub(crate) fn on_button_work(kind: u64) {
    match kind {
        1 => {
            crate::kprintln!("HKOS_ACPI_POWER_BUTTON");
            let _ = crate::events::publish(EventTopic::PowerTransition, 1, "ACPI fixed power button pressed".into());
            crate::acpi::clean(hkos_kernel::power::Op::Shutdown);
        }
        2 => {
            crate::kprintln!("HKOS_ACPI_SLEEP_BUTTON");
            let _ = crate::events::publish(EventTopic::PowerTransition, 2, "ACPI fixed sleep button pressed".into());
        }
        _ => {}
    }
}

pub fn caps() -> CpuPowerCaps {
    *CAPS.lock()
}

pub fn governor() -> PowerGovernor {
    *GOVERNOR.lock()
}

pub fn set_governor(gov: PowerGovernor) {
    *GOVERNOR.lock() = gov;
    apply_governor(gov);
}

fn apply_governor(gov: PowerGovernor) {
    let max = cpu::cpuid(0, 0).0;
    if max >= 6 {
        let (_, _, ecx, _) = cpu::cpuid(6, 0);
        // IA32_ENERGY_PERF_BIAS (0x1B0) is present only when CPUID.06H:ECX[3] == 1.
        if (ecx & (1 << 3)) != 0 {
            unsafe { cpu::wrmsr(cpu::MSR_IA32_ENERGY_PERF_BIAS, gov.energy_perf_bias()); }
        }
    }
}

pub fn read_cpu_temp_millic() -> Option<i32> {
    let caps = *CAPS.lock();
    if !caps.dts && !caps.ptm {
        return None;
    }
    let tj_max = if cpu::cpuid(0, 0).0 >= 6 {
        let t = unsafe { cpu::rdmsr(cpu::MSR_IA32_TEMPERATURE_TARGET) };
        let val = ((t >> 16) & 0xFF) as i32;
        if (60..=125).contains(&val) { val } else { 100 }
    } else {
        100
    };
    let msr = if caps.ptm {
        unsafe { cpu::rdmsr(cpu::MSR_IA32_PACKAGE_THERM_STATUS) }
    } else {
        unsafe { cpu::rdmsr(cpu::MSR_IA32_THERM_STATUS) }
    };
    decode_dts_millic(msr, tj_max)
}

pub fn on_tick(tick: u64) {
    let last = LAST_CHECK_TICK.load(Ordering::Relaxed);
    if tick.saturating_sub(last) < 500 {
        return;
    }
    if LAST_CHECK_TICK.compare_exchange(last, tick, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    poll_thermal();
    if HAS_ACPI_SENSORS.load(Ordering::Acquire) {
        let _ = crate::workqueue::submit(poll_acpi_work, 0);
    }
}

fn poll_acpi_work(_: u64) {
    poll_acpi_sensors();
}

pub fn poll_thermal() {
    let Some(temp) = read_cpu_temp_millic() else { return; };
    *LAST_TEMP_MC.lock() = Some(temp);
    evaluate_thermal_reading(temp);
}

fn evaluate_thermal_reading(temp: i32) {
    let pol = *THERMAL_POLICY.lock();
    let prev = *THERMAL_ACTION.lock();
    let next = pol.evaluate(temp, prev);
    if next != prev {
        *THERMAL_ACTION.lock() = next;
        crate::kprintln!("HKOS_THERMAL_EVENT temp_mc={} action={:?}", temp, next);
        let _ = crate::events::publish(
            EventTopic::ThermalAlert,
            temp as u64,
            format!("thermal state {:?} at {} mC", next, temp),
        );
        match next {
            ThermalAction::PassiveThrottle(_) => set_governor(PowerGovernor::PowerSaver),
            ThermalAction::Normal => set_governor(PowerGovernor::Balanced),
            ThermalAction::CriticalShutdown => {
                crate::acpi::clean(hkos_kernel::power::Op::Shutdown);
            }
            ThermalAction::ActiveCooling => {}
        }
    }
}

/// Request ACPI S3 suspend or S4 hibernation after validating flush and firmware readiness.
pub fn request_sleep(state: SleepState) -> Result<(), SuspendError> {
    let (pc, vol, disks) = crate::acpi::flush_all();
    let mut caps = crate::acpi::sleep_caps();
    caps.swap_storage_ready = crate::mm::swap::disk_info().1 > 0;
    let slp_typ = check_suspend_readiness(state, &caps, pc, vol, disks)?;
    let _ = crate::events::publish(
        EventTopic::PowerTransition,
        slp_typ as u64,
        format!("sleep transition {:?}", state),
    );
    match state {
        SleepState::S3SuspendToRam => {
            crate::drivers::pnp::suspend_all();
            let entered = crate::acpi::enter_sleep(slp_typ);
            crate::drivers::pnp::resume_all();
            if !entered {
                return Err(SuspendError::Unsupported);
            }
            Ok(())
        }
        SleepState::S4HibernateToDisk => {
            let hdr = HibernateHeader {
                version: 1,
                flags: 0,
                kernel_cr3: crate::mm::paging::kernel_root(),
                resume_rip: 0,
                image_pages: crate::mm::frame::stats().total,
                image_bytes: crate::mm::frame::stats().total.saturating_mul(4096),
                image_sha256: [0; 32],
            };
            *LAST_HIBERNATE.lock() = Some(hdr);
            crate::drivers::pnp::suspend_all();
            let entered = crate::acpi::enter_sleep(slp_typ);
            crate::drivers::pnp::resume_all();
            if !entered {
                return Err(SuspendError::Unsupported);
            }
            Ok(())
        }
        SleepState::S5SoftOff => {
            crate::acpi::shutdown();
        }
        SleepState::S0Working | SleepState::S1Standby => Ok(()),
    }
}

pub fn telemetry_report() -> String {
    let caps = *CAPS.lock();
    let gov = *GOVERNOR.lock();
    let temp = *LAST_TEMP_MC.lock();
    let act = *THERMAL_ACTION.lock();
    let sleep = crate::acpi::sleep_caps();
    let wd = crate::watchdog::total_trips();
    let (tf, tc, ta) = crate::timer::stats();
    let (ws, wc, wp) = crate::workqueue::stats();
    let topo = crate::arch::percpu::topology_summary();
    let (sci_on, sci_gsi, sci_irqs, pwr_btn, slp_btn) = crate::acpi::sci_stats();
    let tz_count = LAST_AML_TEMPS.lock().len();
    let bat_count = LAST_BATTERIES.lock().len();
    format!(
        "topology: cpus={} cores={} packages={} numa={} smt={}\npower: gov={:?} dts={} ptm={} turbo={} hwp={} mwait={}\nthermal: temp_mc={:?} action={:?} acpi_tz={}\nacpi_sci: active={} gsi={} irqs={} pwr_btn={} slp_btn={} batteries={}\nsleep: s3={:?} s4={:?} s5={:?}\ntimers: fired={} cancelled={} active={}\nworkqueue: submitted={} completed={} pending={}\nwatchdog_trips={} deadlock_warnings={}\n",
        topo.logical_cpus, topo.physical_cores, topo.packages, topo.numa_nodes, topo.smt_active,
        gov, caps.dts, caps.ptm, caps.turbo, caps.hwp, caps.mwait,
        temp, act, tz_count,
        sci_on, sci_gsi, sci_irqs, pwr_btn, slp_btn, bat_count,
        sleep.s3_slp_typ, sleep.s4_slp_typ, sleep.s5_slp_typ,
        tf, tc, ta, ws, wc, wp, wd,
        crate::sync::DEADLOCK_WARNINGS.load(Ordering::Relaxed)
    )
}
