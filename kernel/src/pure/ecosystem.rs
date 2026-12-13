// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Lane 14 ecosystem policies (pure, integer-only, zero-unsafe):
//! - `AdaptivePerfGovernor`: selects `PowerSaver`/`Balanced`/`Performance`/`GameMode` from telemetry.
//! - `LocalAiAssistantPolicy`: offline-first privacy boundary with explicit consent and bounded token budget.

/// System performance profile selected by `AdaptivePerfGovernor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfProfile {
    PowerSaver,
    Balanced,
    Performance,
    GameMode,
}

/// Snapshot of system resource and power telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemTelemetry {
    pub cpu_load_pct: u8,
    pub ram_used_pct: u8,
    pub thermal_c: u8,
    pub on_battery: bool,
    pub battery_pct: u8,
    pub fullscreen_game: bool,
}

/// Concrete scheduling/rendering policy hints derived from a `PerfProfile`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerfPolicy {
    pub max_cpu_pct: u8,
    pub gpu_boost: bool,
    pub bg_throttle: bool,
    pub glass_tier: u8, // 0 = Low, 1 = Balanced, 2 = Ultra
}

/// Adaptive performance governor with thermal safety floor and optional manual override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdaptivePerfGovernor {
    current: PerfProfile,
    manual_override: Option<PerfProfile>,
    thermal_throttle_c: u8,
    low_battery_pct: u8,
    transitions: u32,
}

impl Default for AdaptivePerfGovernor {
    fn default() -> Self {
        Self::new()
    }
}

impl AdaptivePerfGovernor {
    pub const DEFAULT_THERMAL_THROTTLE_C: u8 = 85;
    pub const DEFAULT_LOW_BATTERY_PCT: u8 = 20;

    pub const fn new() -> Self {
        Self {
            current: PerfProfile::Balanced,
            manual_override: None,
            thermal_throttle_c: Self::DEFAULT_THERMAL_THROTTLE_C,
            low_battery_pct: Self::DEFAULT_LOW_BATTERY_PCT,
            transitions: 0,
        }
    }

    pub fn set_override(&mut self, profile: Option<PerfProfile>) {
        self.manual_override = profile;
    }

    pub const fn current(&self) -> PerfProfile {
        self.current
    }

    pub const fn transitions(&self) -> u32 {
        self.transitions
    }

    /// Evaluate telemetry and update the active `PerfProfile`.
    /// Thermal safety (`thermal_c >= thermal_throttle_c`) always forces `PowerSaver`.
    pub fn evaluate(&mut self, t: &SystemTelemetry) -> PerfProfile {
        let next = if t.thermal_c >= self.thermal_throttle_c {
            PerfProfile::PowerSaver
        } else if let Some(ov) = self.manual_override {
            ov
        } else if t.on_battery && t.battery_pct <= self.low_battery_pct {
            PerfProfile::PowerSaver
        } else if t.fullscreen_game {
            PerfProfile::GameMode
        } else if t.cpu_load_pct >= 75 || t.ram_used_pct >= 80 {
            if t.on_battery {
                PerfProfile::Balanced
            } else {
                PerfProfile::Performance
            }
        } else {
            PerfProfile::Balanced
        };

        if next != self.current {
            self.current = next;
            self.transitions = self.transitions.saturating_add(1);
        }
        self.current
    }

    /// Derive concrete policy hints for the current profile.
    pub const fn policy(&self) -> PerfPolicy {
        match self.current {
            PerfProfile::PowerSaver => PerfPolicy {
                max_cpu_pct: 60,
                gpu_boost: false,
                bg_throttle: true,
                glass_tier: 0,
            },
            PerfProfile::Balanced => PerfPolicy {
                max_cpu_pct: 85,
                gpu_boost: false,
                bg_throttle: false,
                glass_tier: 1,
            },
            PerfProfile::Performance => PerfPolicy {
                max_cpu_pct: 100,
                gpu_boost: true,
                bg_throttle: false,
                glass_tier: 2,
            },
            PerfProfile::GameMode => PerfPolicy {
                max_cpu_pct: 100,
                gpu_boost: true,
                bg_throttle: true,
                glass_tier: 0,
            },
        }
    }
}

/// Explicit user consent flags for the opt-in local AI assistant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct AiConsent {
    pub enabled: bool,
    pub allow_local_files: bool,
    pub allow_network: bool,
}

/// Request metadata checked by `LocalAiAssistantPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AiRequest {
    pub prompt_tokens: u32,
    pub max_output_tokens: u32,
    pub needs_network: bool,
    pub includes_user_files: bool,
}

/// Reason an AI request was rejected by the privacy/budget policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiDenyReason {
    ConsentRequired,
    NetworkBlockedOfflineFirst,
    FileContextNotConsented,
    ZeroTokens,
    RequestExceedsLimit,
    SessionBudgetExhausted,
}

/// Decision returned by `LocalAiAssistantPolicy::evaluate_and_reserve`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiDecision {
    Allowed { reserved_tokens: u32 },
    Denied(AiDenyReason),
}

/// Offline-first, opt-in local AI assistant policy with bounded token budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalAiAssistantPolicy {
    consent: AiConsent,
    max_tokens_per_request: u32,
    session_token_budget: u32,
    tokens_used: u32,
}

impl Default for LocalAiAssistantPolicy {
    fn default() -> Self {
        Self::new(2_048, 16_384)
    }
}

impl LocalAiAssistantPolicy {
    pub const fn new(max_tokens_per_request: u32, session_token_budget: u32) -> Self {
        Self {
            consent: AiConsent {
                enabled: false,
                allow_local_files: false,
                allow_network: false,
            },
            max_tokens_per_request,
            session_token_budget,
            tokens_used: 0,
        }
    }

    pub fn set_consent(&mut self, consent: AiConsent) {
        self.consent = consent;
    }

    pub const fn consent(&self) -> AiConsent {
        self.consent
    }

    pub const fn remaining_budget(&self) -> u32 {
        self.session_token_budget.saturating_sub(self.tokens_used)
    }

    pub fn reset_session_budget(&mut self) {
        self.tokens_used = 0;
    }

    /// Validate privacy consent and reserve tokens from the bounded session budget.
    pub fn evaluate_and_reserve(&mut self, req: &AiRequest) -> AiDecision {
        if !self.consent.enabled {
            return AiDecision::Denied(AiDenyReason::ConsentRequired);
        }
        if req.needs_network && !self.consent.allow_network {
            return AiDecision::Denied(AiDenyReason::NetworkBlockedOfflineFirst);
        }
        if req.includes_user_files && !self.consent.allow_local_files {
            return AiDecision::Denied(AiDenyReason::FileContextNotConsented);
        }
        let Some(total) = req.prompt_tokens.checked_add(req.max_output_tokens) else {
            return AiDecision::Denied(AiDenyReason::RequestExceedsLimit);
        };
        if total == 0 {
            return AiDecision::Denied(AiDenyReason::ZeroTokens);
        }
        if total > self.max_tokens_per_request {
            return AiDecision::Denied(AiDenyReason::RequestExceedsLimit);
        }
        let Some(next_used) = self.tokens_used.checked_add(total) else {
            return AiDecision::Denied(AiDenyReason::SessionBudgetExhausted);
        };
        if next_used > self.session_token_budget {
            return AiDecision::Denied(AiDenyReason::SessionBudgetExhausted);
        }
        self.tokens_used = next_used;
        AiDecision::Allowed { reserved_tokens: total }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn governor_selects_profiles_and_enforces_thermal_safety() {
        let mut gov = AdaptivePerfGovernor::new();
        let idle = SystemTelemetry {
            cpu_load_pct: 20,
            ram_used_pct: 30,
            thermal_c: 55,
            on_battery: false,
            battery_pct: 100,
            fullscreen_game: false,
        };
        assert_eq!(gov.evaluate(&idle), PerfProfile::Balanced);

        let game = SystemTelemetry { fullscreen_game: true, ..idle };
        assert_eq!(gov.evaluate(&game), PerfProfile::GameMode);
        assert!(gov.policy().gpu_boost && gov.policy().bg_throttle);

        let hot = SystemTelemetry { thermal_c: 90, ..game };
        gov.set_override(Some(PerfProfile::Performance));
        assert_eq!(gov.evaluate(&hot), PerfProfile::PowerSaver);
        assert_eq!(gov.policy().max_cpu_pct, 60);

        gov.set_override(None);
        let low_bat = SystemTelemetry { on_battery: true, battery_pct: 15, ..idle };
        assert_eq!(gov.evaluate(&low_bat), PerfProfile::PowerSaver);

        let heavy_ac = SystemTelemetry { cpu_load_pct: 85, ..idle };
        assert_eq!(gov.evaluate(&heavy_ac), PerfProfile::Performance);
        assert_eq!(gov.transitions(), 3);
    }

    #[test]
    fn ai_policy_enforces_offline_first_consent_and_token_budget() {
        let mut ai = LocalAiAssistantPolicy::new(1000, 1500);
        let local_req = AiRequest {
            prompt_tokens: 300,
            max_output_tokens: 500,
            needs_network: false,
            includes_user_files: false,
        };
        assert_eq!(ai.evaluate_and_reserve(&local_req), AiDecision::Denied(AiDenyReason::ConsentRequired));

        ai.set_consent(AiConsent { enabled: true, allow_local_files: false, allow_network: false });
        let net_req = AiRequest { needs_network: true, ..local_req };
        assert_eq!(ai.evaluate_and_reserve(&net_req), AiDecision::Denied(AiDenyReason::NetworkBlockedOfflineFirst));

        let file_req = AiRequest { includes_user_files: true, ..local_req };
        assert_eq!(ai.evaluate_and_reserve(&file_req), AiDecision::Denied(AiDenyReason::FileContextNotConsented));

        assert_eq!(ai.evaluate_and_reserve(&local_req), AiDecision::Allowed { reserved_tokens: 800 });
        assert_eq!(ai.remaining_budget(), 700);
        assert_eq!(ai.evaluate_and_reserve(&local_req), AiDecision::Denied(AiDenyReason::SessionBudgetExhausted));

        ai.reset_session_budget();
        assert_eq!(ai.remaining_budget(), 1500);
    }
}
