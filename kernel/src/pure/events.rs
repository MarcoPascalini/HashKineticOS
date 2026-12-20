// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel event notification ring and per-CPU watchdog state machine.
use alloc::{collections::VecDeque, string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventTopic {
    ProcessSpawn,
    ProcessExit,
    ThreadFault,
    MemoryPressure,
    ThermalAlert,
    PowerTransition,
    WatchdogAlert,
    DeadlockAlert,
    DeviceChange,
    ModuleLifecycle,
    UiAction,
    UiService,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelEvent {
    pub seq: u64,
    pub time_ms: u64,
    pub topic: EventTopic,
    pub code: u64,
    pub message: String,
}

pub const MAX_EVENTS: usize = 256;

pub struct EventBus {
    next_seq: u64,
    ring: VecDeque<KernelEvent>,
}

impl EventBus {
    pub const fn new() -> Self {
        Self { next_seq: 1, ring: VecDeque::new() }
    }

    pub fn publish(&mut self, time_ms: u64, topic: EventTopic, code: u64, message: String) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        if self.ring.len() >= MAX_EVENTS {
            self.ring.pop_front();
        }
        self.ring.push_back(KernelEvent { seq, time_ms, topic, code, message });
        seq
    }

    pub fn since(&self, after_seq: u64, topic: Option<EventTopic>, max: usize) -> Vec<KernelEvent> {
        self.ring
            .iter()
            .filter(|e| e.seq > after_seq && topic.map_or(true, |t| t == e.topic))
            .take(max)
            .cloned()
            .collect()
    }

    pub fn latest_seq(&self) -> u64 {
        self.next_seq.saturating_sub(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatchdogAlert {
    pub cpu: usize,
    pub stalled_ms: u64,
    pub hard_lockup: bool,
}

pub struct WatchdogState {
    pub soft_threshold_ms: u64,
    pub hard_threshold_ms: u64,
    last_pet_ms: [u64; 64],
    tripped: [bool; 64],
    pub total_trips: u64,
}

impl WatchdogState {
    pub const fn new(soft_threshold_ms: u64, hard_threshold_ms: u64) -> Self {
        Self {
            soft_threshold_ms,
            hard_threshold_ms,
            last_pet_ms: [0; 64],
            tripped: [false; 64],
            total_trips: 0,
        }
    }

    pub fn pet(&mut self, cpu: usize, now_ms: u64) {
        if cpu < 64 {
            self.last_pet_ms[cpu] = now_ms;
            self.tripped[cpu] = false;
        }
    }

    pub fn check(&mut self, now_ms: u64, online_mask: u64) -> Vec<WatchdogAlert> {
        let mut alerts = Vec::new();
        for cpu in 0..64 {
            if (online_mask & (1u64 << cpu)) == 0 {
                continue;
            }
            let last = self.last_pet_ms[cpu];
            if last == 0 {
                self.last_pet_ms[cpu] = now_ms;
                continue;
            }
            let elapsed = now_ms.saturating_sub(last);
            if elapsed >= self.soft_threshold_ms && !self.tripped[cpu] {
                self.tripped[cpu] = true;
                self.total_trips += 1;
                alerts.push(WatchdogAlert {
                    cpu,
                    stalled_ms: elapsed,
                    hard_lockup: elapsed >= self.hard_threshold_ms,
                });
            }
        }
        alerts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_bus_bounds_and_filters() {
        let mut bus = EventBus::new();
        for i in 0..300u64 {
            let t = if i % 2 == 0 { EventTopic::ProcessSpawn } else { EventTopic::ThermalAlert };
            bus.publish(i * 10, t, i, String::from("ev"));
        }
        assert_eq!(bus.latest_seq(), 300);
        let all = bus.since(0, None, 512);
        assert_eq!(all.len(), MAX_EVENTS);
        assert_eq!(all[0].seq, 45);
        let therm = bus.since(290, Some(EventTopic::ThermalAlert), 10);
        assert_eq!(therm.len(), 5);
    }

    #[test]
    fn watchdog_trips_and_recovers_on_pet() {
        let mut wd = WatchdogState::new(5_000, 15_000);
        wd.pet(0, 1_000);
        wd.pet(1, 1_000);
        assert!(wd.check(5_500, 0b11).is_empty());
        let alerts = wd.check(6_500, 0b11);
        assert_eq!(alerts.len(), 2);
        assert!(!alerts[0].hard_lockup);
        assert_eq!(wd.total_trips, 2);
        // Repeated check without pet does not re-spam until reset.
        assert!(wd.check(17_000, 0b11).is_empty());
        wd.pet(0, 17_500);
        assert_eq!(wd.check(33_000, 0b01), alloc::vec![WatchdogAlert { cpu: 0, stalled_ms: 15_500, hard_lockup: true }]);
    }
}
