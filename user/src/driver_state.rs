//! Persistent driver configuration and catalog high-water / revocation state.
use crate::driver_pkg as pkg;
use alloc::{format, string::String, vec::Vec};

pub const MAX_PINS: usize = 256;
pub const MAX_REVOKED: usize = 2048;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriverConfig {
    pub repository: Option<String>,
    pub auto_online: bool,
    pub allow_metered: bool,
    pub metered_network: bool,
    pub pins: Vec<(String, u64)>,
}

fn valid_repo(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && (s.starts_with("https://") || s.starts_with('/'))
        && !s.bytes().any(|b| b < 0x20 || b == 0x7f)
}

impl DriverConfig {
    pub fn parse(data: &[u8]) -> Result<Self, &'static str> {
        let text = core::str::from_utf8(data).map_err(|_| "invalid driver config encoding")?;
        let mut lines = text.lines();
        if lines.next() != Some("HKDRVCFG1") {
            return Err("invalid driver config header");
        }
        let mut cfg = Self::default();
        for line in lines {
            if line.is_empty() {
                continue;
            }
            if let Some(repo) = line.strip_prefix("repo ") {
                if !valid_repo(repo) {
                    return Err("invalid driver repository");
                }
                cfg.repository = Some(String::from(repo));
            } else if let Some(v) = line.strip_prefix("auto_online ") {
                cfg.auto_online = match v {
                    "1" => true,
                    "0" => false,
                    _ => return Err("invalid auto_online value"),
                };
            } else if let Some(v) = line.strip_prefix("allow_metered ") {
                cfg.allow_metered = match v {
                    "1" => true,
                    "0" => false,
                    _ => return Err("invalid allow_metered value"),
                };
            } else if let Some(v) = line.strip_prefix("metered_network ") {
                cfg.metered_network = match v {
                    "1" => true,
                    "0" => false,
                    _ => return Err("invalid metered_network value"),
                };
            } else if let Some(rest) = line.strip_prefix("pin ") {
                let Some((name, ver)) = rest.split_once(' ') else {
                    return Err("invalid driver pin");
                };
                let version = ver.parse::<u64>().map_err(|_| "invalid pin version")?;
                if !pkg::valid(name) || version == 0 || cfg.pins.len() >= MAX_PINS {
                    return Err("invalid driver pin entry");
                }
                if !cfg.pins.iter().any(|(n, _)| n == name) {
                    cfg.pins.push((String::from(name), version));
                }
            } else {
                return Err("unknown driver config directive");
            }
        }
        Ok(cfg)
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = String::from("HKDRVCFG1\n");
        if let Some(ref repo) = self.repository {
            out.push_str(&format!("repo {}\n", repo));
        }
        out.push_str(&format!("auto_online {}\n", if self.auto_online { 1 } else { 0 }));
        out.push_str(&format!("allow_metered {}\n", if self.allow_metered { 1 } else { 0 }));
        out.push_str(&format!("metered_network {}\n", if self.metered_network { 1 } else { 0 }));
        for (name, ver) in &self.pins {
            out.push_str(&format!("pin {} {}\n", name, ver));
        }
        out.into_bytes()
    }

    pub fn set_repository(&mut self, repo: Option<&str>) -> Result<(), &'static str> {
        match repo {
            None => {
                self.repository = None;
                Ok(())
            }
            Some(r) if valid_repo(r) => {
                self.repository = Some(String::from(r));
                Ok(())
            }
            Some(_) => Err("driver repository requires https:// or absolute directory"),
        }
    }

    pub fn pinned_version(&self, name: &str) -> Option<u64> {
        self.pins.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    pub fn pin(&mut self, name: &str, version: u64) -> Result<(), &'static str> {
        if !pkg::valid(name) || version == 0 {
            return Err("invalid driver pin");
        }
        if let Some(entry) = self.pins.iter_mut().find(|(n, _)| n == name) {
            entry.1 = version;
            return Ok(());
        }
        if self.pins.len() >= MAX_PINS {
            return Err("too many driver pins");
        }
        self.pins.push((String::from(name), version));
        Ok(())
    }

    pub fn unpin(&mut self, name: &str) -> bool {
        let before = self.pins.len();
        self.pins.retain(|(n, _)| n != name);
        self.pins.len() != before
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriverState {
    pub catalog_serial: u64,
    pub revoked: Vec<[u8; 32]>,
}

impl DriverState {
    pub fn parse(data: &[u8]) -> Result<Self, &'static str> {
        let text = core::str::from_utf8(data).map_err(|_| "invalid driver state encoding")?;
        let mut lines = text.lines();
        if lines.next() != Some("HKDRVSTATE1") {
            return Err("invalid driver state header");
        }
        let mut st = Self::default();
        for line in lines {
            if line.is_empty() {
                continue;
            }
            if let Some(s) = line.strip_prefix("serial ") {
                st.catalog_serial = s.parse::<u64>().map_err(|_| "invalid catalog serial")?;
            } else if let Some(h) = line.strip_prefix("revoke ") {
                let hash = pkg::key(h)?;
                if st.revoked.len() < MAX_REVOKED && !st.revoked.contains(&hash) {
                    st.revoked.push(hash);
                }
            } else {
                return Err("unknown driver state directive");
            }
        }
        Ok(st)
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = format!("HKDRVSTATE1\nserial {}\n", self.catalog_serial);
        for h in &self.revoked {
            out.push_str("revoke ");
            for b in h {
                out.push_str(&format!("{:02x}", b));
            }
            out.push('\n');
        }
        out.into_bytes()
    }

    pub fn is_revoked(&self, hash: &[u8; 32]) -> bool {
        self.revoked.contains(hash)
    }

    pub fn merge_catalog(&mut self, serial: u64, revocations: &[[u8; 32]]) -> bool {
        let mut changed = false;
        if serial > self.catalog_serial {
            self.catalog_serial = serial;
            changed = true;
        }
        for h in revocations {
            if self.revoked.len() >= MAX_REVOKED {
                break;
            }
            if !self.revoked.contains(h) {
                self.revoked.push(*h);
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_pins() {
        let mut cfg = DriverConfig::default();
        cfg.set_repository(Some("https://drivers.example.invalid/hkos")).unwrap();
        cfg.auto_online = true;
        cfg.allow_metered = false;
        cfg.metered_network = true;
        cfg.pin("sample.sys", 2).unwrap();
        let bytes = cfg.serialize();
        let parsed = DriverConfig::parse(&bytes).unwrap();
        assert_eq!(parsed, cfg);
        assert_eq!(parsed.pinned_version("sample.sys"), Some(2));
        let mut cfg2 = parsed;
        assert!(cfg2.unpin("sample.sys"));
        assert!(!cfg2.unpin("sample.sys"));
        assert!(cfg2.set_repository(Some("http://insecure.invalid")).is_err());
        assert!(DriverConfig::parse(b"BADHDR\n").is_err());
    }

    #[test]
    fn state_monotonic_serial_and_revocations() {
        let mut st = DriverState::default();
        let h1 = [0xaa; 32];
        let h2 = [0xbb; 32];
        assert!(st.merge_catalog(5, &[h1]));
        assert!(!st.merge_catalog(3, &[h1]));
        assert_eq!(st.catalog_serial, 5);
        assert!(st.merge_catalog(5, &[h2]));
        assert!(st.is_revoked(&h1));
        assert!(st.is_revoked(&h2));
        let parsed = DriverState::parse(&st.serialize()).unwrap();
        assert_eq!(parsed, st);
    }
}
