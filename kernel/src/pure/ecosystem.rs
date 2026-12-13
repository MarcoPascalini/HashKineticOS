// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Lane 14 ecosystem policies (pure, integer-only, zero-unsafe):
//! - `AdaptivePerfGovernor`: selects `PowerSaver`/`Balanced`/`Performance`/`GameMode` from telemetry.
//! - `LocalAiAssistantPolicy`: offline-first privacy boundary with explicit consent and bounded token budget.
//! - `TimeSyncState` / SNTP: internet NTPv4 clock sync with offline RTC fallback.
//! - `WeatherReport` / `parse_weather_summary`: internet weather parsing.
//! - `AiProvider` / `AiProviderConfig`: ChatGPT, Claude, Gemini, and local offline AI configuration.

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;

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

/// Seconds between NTP epoch (1900-01-01) and Unix epoch (1970-01-01).
pub const NTP_UNIX_EPOCH_DELTA: u64 = 2_208_988_800;
/// Minimum accepted Unix timestamp (2025-01-01 00:00:00 UTC).
pub const MIN_VALID_UNIX_TIME: u64 = 1_735_689_600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SntpSyncError {
    PacketTooShort,
    InvalidMode,
    InvalidStratum,
    TimestampBeforeEpoch,
    TimestampTooOld,
}

/// Build a 48-byte NTPv4 client request packet (LI=0, VN=4, Mode=3).
pub const fn build_sntp_request() -> [u8; 48] {
    let mut pkt = [0u8; 48];
    pkt[0] = (4 << 3) | 3;
    pkt
}

/// Parse a 48-byte SNTP server response and return Unix seconds.
pub fn parse_sntp_response(pkt: &[u8]) -> Result<u64, SntpSyncError> {
    if pkt.len() < 48 {
        return Err(SntpSyncError::PacketTooShort);
    }
    let mode = pkt[0] & 0x07;
    if mode != 4 {
        return Err(SntpSyncError::InvalidMode);
    }
    let stratum = pkt[1];
    if stratum == 0 || stratum > 15 {
        return Err(SntpSyncError::InvalidStratum);
    }
    let ntp_secs = u32::from_be_bytes([pkt[40], pkt[41], pkt[42], pkt[43]]) as u64;
    let unix_secs = ntp_secs.checked_sub(NTP_UNIX_EPOCH_DELTA).ok_or(SntpSyncError::TimestampBeforeEpoch)?;
    if unix_secs < MIN_VALID_UNIX_TIME {
        return Err(SntpSyncError::TimestampTooOld);
    }
    Ok(unix_secs)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeSource {
    RtcFallback,
    InternetSntp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeSyncState {
    pub unix_seconds: u64,
    pub source: TimeSource,
    pub last_sync_uptime_ms: u64,
}

impl TimeSyncState {
    pub const fn from_rtc(rtc_unix: u64) -> Self {
        Self { unix_seconds: rtc_unix, source: TimeSource::RtcFallback, last_sync_uptime_ms: 0 }
    }

    pub fn apply_sntp(&mut self, pkt: &[u8], uptime_ms: u64) -> Result<u64, SntpSyncError> {
        let secs = parse_sntp_response(pkt)?;
        self.unix_seconds = secs;
        self.source = TimeSource::InternetSntp;
        self.last_sync_uptime_ms = uptime_ms;
        Ok(secs)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeatherCondition {
    Clear,
    PartlyCloudy,
    Cloudy,
    Rain,
    Snow,
    Storm,
    Fog,
}

impl WeatherCondition {
    pub const fn from_wmo_code(code: u16) -> Self {
        match code {
            0 => Self::Clear,
            1 | 2 => Self::PartlyCloudy,
            3 => Self::Cloudy,
            45 | 48 => Self::Fog,
            71 | 73 | 75 | 77 | 85 | 86 => Self::Snow,
            95 | 96 | 99 => Self::Storm,
            _ => Self::Rain,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeatherReport {
    pub location: String,
    pub temp_c_x10: i32,
    pub humidity_pct: u8,
    pub wind_kmh: u16,
    pub condition: WeatherCondition,
    pub updated_unix: u64,
}

fn extract_json_int(json: &str, key: &str) -> Option<i64> {
    let idx = json.find(key)?;
    let rest = &json[idx + key.len()..];
    let colon = rest.find(':')?;
    let mut s = rest[colon + 1..].trim_start();
    let neg = s.starts_with('-');
    if neg { s = &s[1..]; }
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() { return None; }
    let val = digits.parse::<i64>().ok()?;
    Some(if neg { -val } else { val })
}

/// Parse a compact weather JSON payload (`"temp_c_x10"`, `"humidity"`, `"wind_kmh"`, `"code"`).
pub fn parse_weather_summary(json: &str, location: &str, now_unix: u64) -> Option<WeatherReport> {
    if location.is_empty() || json.len() > 16_384 {
        return None;
    }
    let temp = extract_json_int(json, "\"temp_c_x10\"")? as i32;
    let hum = extract_json_int(json, "\"humidity\"").unwrap_or(50).clamp(0, 100) as u8;
    let wind = extract_json_int(json, "\"wind_kmh\"").unwrap_or(0).clamp(0, 500) as u16;
    let code = extract_json_int(json, "\"code\"").unwrap_or(0).clamp(0, 99) as u16;
    Some(WeatherReport {
        location: String::from(location),
        temp_c_x10: temp,
        humidity_pct: hum,
        wind_kmh: wind,
        condition: WeatherCondition::from_wmo_code(code),
        updated_unix: now_unix,
    })
}

/// Supported AI assistant providers (offline local or user-keyed cloud models).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiProvider {
    LocalOffline,
    OpenAiChatGpt,
    AnthropicClaude,
    GoogleGemini,
}

impl AiProvider {
    pub const fn endpoint_url(self) -> Option<&'static str> {
        match self {
            Self::LocalOffline => None,
            Self::OpenAiChatGpt => Some("https://api.openai.com/v1/chat/completions"),
            Self::AnthropicClaude => Some("https://api.anthropic.com/v1/messages"),
            Self::GoogleGemini => Some("https://generativelanguage.googleapis.com/v1beta/models"),
        }
    }

    pub const fn auth_header_name(self) -> Option<&'static str> {
        match self {
            Self::LocalOffline => None,
            Self::OpenAiChatGpt => Some("Authorization"),
            Self::AnthropicClaude => Some("x-api-key"),
            Self::GoogleGemini => Some("x-goog-api-key"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiProviderConfig {
    pub provider: AiProvider,
    pub model: String,
    api_key: String,
    pub user_consented: bool,
}

impl AiProviderConfig {
    pub fn new(provider: AiProvider, model: &str, api_key: &str, user_consented: bool) -> Self {
        Self {
            provider,
            model: String::from(model),
            api_key: String::from(api_key.trim()),
            user_consented,
        }
    }

    pub fn is_ready(&self) -> bool {
        if !self.user_consented || self.model.is_empty() {
            return false;
        }
        match self.provider {
            AiProvider::LocalOffline => true,
            AiProvider::OpenAiChatGpt | AiProvider::AnthropicClaude | AiProvider::GoogleGemini => {
                !self.api_key.is_empty()
            }
        }
    }

    pub fn redacted_key(&self) -> String {
        if self.api_key.is_empty() {
            return String::from("<unset>");
        }
        let suffix: String = self.api_key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
        let mut out = String::from("***");
        out.push_str(&suffix);
        out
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

    #[test]
    fn sntp_time_sync_validates_packets_and_preserves_rtc_on_error() {
        let req = build_sntp_request();
        assert_eq!(req[0], (4 << 3) | 3);

        let mut st = TimeSyncState::from_rtc(1_740_000_000);
        assert_eq!(st.source, TimeSource::RtcFallback);

        let mut bad = [0u8; 48];
        bad[0] = (4 << 3) | 4;
        bad[1] = 0; // KoD / invalid stratum
        assert_eq!(st.apply_sntp(&bad, 100), Err(SntpSyncError::InvalidStratum));
        assert_eq!(st.source, TimeSource::RtcFallback);

        let mut good = [0u8; 48];
        good[0] = (4 << 3) | 4;
        good[1] = 2;
        let unix_target = 1_797_120_000u64;
        let ntp_secs = (unix_target + NTP_UNIX_EPOCH_DELTA) as u32;
        good[40..44].copy_from_slice(&ntp_secs.to_be_bytes());
        assert_eq!(st.apply_sntp(&good, 500), Ok(unix_target));
        assert_eq!(st.source, TimeSource::InternetSntp);
    }

    #[test]
    fn weather_parser_and_multi_provider_ai_config() {
        let w = parse_weather_summary(
            r#"{"temp_c_x10": 185, "humidity": 62, "wind_kmh": 14, "code": 2}"#,
            "Bucharest",
            1_797_120_000,
        ).unwrap();
        assert_eq!(w.temp_c_x10, 185);
        assert_eq!(w.humidity_pct, 62);
        assert_eq!(w.condition, WeatherCondition::PartlyCloudy);

        let gpt = AiProviderConfig::new(AiProvider::OpenAiChatGpt, "gpt-4o", "sk-secret-1234", true);
        let claude = AiProviderConfig::new(AiProvider::AnthropicClaude, "claude-3-7-sonnet", "sk-ant-9876", true);
        let gemini = AiProviderConfig::new(AiProvider::GoogleGemini, "gemini-2.5-pro", "AIza-abcd", true);
        assert!(gpt.is_ready() && claude.is_ready() && gemini.is_ready());
        assert_eq!(gpt.redacted_key(), "***1234");
        assert_eq!(claude.provider.auth_header_name(), Some("x-api-key"));
        assert!(gemini.provider.endpoint_url().unwrap().starts_with("https://generativelanguage.googleapis.com"));

        let missing_key = AiProviderConfig::new(AiProvider::OpenAiChatGpt, "gpt-4o", "", true);
        assert!(!missing_key.is_ready());
    }
}
