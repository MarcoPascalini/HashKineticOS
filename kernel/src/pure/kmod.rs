// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! Kernel module dependency graph, lifecycle state machine, and ELF64 relocatable validation.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleState {
    Registered,
    Active,
    Unloaded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleRecord {
    pub name: String,
    pub version: String,
    pub deps: Vec<String>,
    pub builtin: bool,
    pub state: ModuleState,
    pub refcount: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KmodError {
    Duplicate,
    NotFound,
    MissingDep,
    Cycle,
    InUse,
    InvalidElf,
    UnsupportedArch,
    NotRelocatable,
}

#[derive(Default)]
pub struct ModuleTable {
    modules: BTreeMap<String, ModuleRecord>,
}

impl ModuleTable {
    pub const fn new() -> Self {
        Self { modules: BTreeMap::new() }
    }

    pub fn register(&mut self, name: &str, version: &str, deps: &[&str], builtin: bool) -> Result<(), KmodError> {
        if name.is_empty() || self.modules.contains_key(name) {
            return Err(KmodError::Duplicate);
        }
        for &d in deps {
            if d == name {
                return Err(KmodError::Cycle);
            }
            if !self.modules.get(d).is_some_and(|m| m.state == ModuleState::Active || m.state == ModuleState::Registered) {
                return Err(KmodError::MissingDep);
            }
        }
        if self.would_cycle(name, deps) {
            return Err(KmodError::Cycle);
        }
        let dep_vec: Vec<String> = deps.iter().map(|s| String::from(*s)).collect();
        for d in &dep_vec {
            if let Some(m) = self.modules.get_mut(d) {
                m.refcount = m.refcount.saturating_add(1);
            }
        }
        self.modules.insert(
            String::from(name),
            ModuleRecord {
                name: String::from(name),
                version: String::from(version),
                deps: dep_vec,
                builtin,
                state: ModuleState::Active,
                refcount: 0,
            },
        );
        Ok(())
    }

    fn would_cycle(&self, target: &str, deps: &[&str]) -> bool {
        let mut stack: Vec<String> = deps.iter().map(|s| String::from(*s)).collect();
        let mut seen: Vec<String> = Vec::new();
        while let Some(cur) = stack.pop() {
            if cur == target {
                return true;
            }
            if seen.contains(&cur) {
                continue;
            }
            seen.push(cur.clone());
            if let Some(m) = self.modules.get(&cur) {
                for d in &m.deps {
                    stack.push(d.clone());
                }
            }
        }
        false
    }

    pub fn unload(&mut self, name: &str) -> Result<(), KmodError> {
        let (builtin, refcount, state, deps) = {
            let m = self.modules.get(name).ok_or(KmodError::NotFound)?;
            (m.builtin, m.refcount, m.state, m.deps.clone())
        };
        if builtin || refcount > 0 || state != ModuleState::Active {
            return Err(KmodError::InUse);
        }
        for d in deps {
            if let Some(dep) = self.modules.get_mut(&d) {
                dep.refcount = dep.refcount.saturating_sub(1);
            }
        }
        if let Some(m) = self.modules.get_mut(name) {
            m.state = ModuleState::Unloaded;
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&ModuleRecord> {
        self.modules.get(name)
    }

    pub fn list(&self) -> Vec<&ModuleRecord> {
        self.modules.values().collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleElfSummary {
    pub sections: u16,
    pub total_bytes: usize,
}

/// Validate a relocatable ELF64 x86-64 object (`ET_REL`) before module binding.
pub fn validate_elf64_module(bytes: &[u8]) -> Result<ModuleElfSummary, KmodError> {
    if bytes.len() < 64 || &bytes[0..4] != b"\x7fELF" {
        return Err(KmodError::InvalidElf);
    }
    if bytes[4] != 2 || bytes[5] != 1 || bytes[6] != 1 {
        return Err(KmodError::InvalidElf);
    }
    let e_type = u16::from_le_bytes([bytes[16], bytes[17]]);
    if e_type != 1 {
        return Err(KmodError::NotRelocatable);
    }
    let e_machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    if e_machine != 0x3E {
        return Err(KmodError::UnsupportedArch);
    }
    let e_shoff = u64::from_le_bytes(bytes[40..48].try_into().map_err(|_| KmodError::InvalidElf)?) as usize;
    let e_shentsize = u16::from_le_bytes([bytes[58], bytes[59]]) as usize;
    let e_shnum = u16::from_le_bytes([bytes[60], bytes[61]]);
    if e_shentsize < 64 || e_shnum == 0 || e_shnum > 256 {
        return Err(KmodError::InvalidElf);
    }
    let sh_end = e_shoff
        .checked_add((e_shnum as usize).checked_mul(e_shentsize).ok_or(KmodError::InvalidElf)?)
        .ok_or(KmodError::InvalidElf)?;
    if sh_end > bytes.len() {
        return Err(KmodError::InvalidElf);
    }
    Ok(ModuleElfSummary { sections: e_shnum, total_bytes: bytes.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_deps_and_refcounts() {
        let mut t = ModuleTable::new();
        assert_eq!(t.register("nvme", "1.0", &["pci"], false), Err(KmodError::MissingDep));
        t.register("pci", "1.0", &[], true).unwrap();
        t.register("nvme", "1.0", &["pci"], false).unwrap();
        t.register("nvme_test", "1.0", &["nvme"], false).unwrap();
        assert_eq!(t.unload("nvme"), Err(KmodError::InUse));
        t.unload("nvme_test").unwrap();
        t.unload("nvme").unwrap();
        assert_eq!(t.unload("pci"), Err(KmodError::InUse));
    }

    #[test]
    fn validates_relocatable_elf64() {
        let mut elf = alloc::vec![0u8; 64 + 64];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; elf[5] = 1; elf[6] = 1;
        elf[16..18].copy_from_slice(&1u16.to_le_bytes()); // ET_REL
        elf[18..20].copy_from_slice(&0x3Eu16.to_le_bytes()); // EM_X86_64
        elf[40..48].copy_from_slice(&64u64.to_le_bytes());
        elf[58..60].copy_from_slice(&64u16.to_le_bytes());
        elf[60..62].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(validate_elf64_module(&elf), Ok(ModuleElfSummary { sections: 1, total_bytes: 128 }));
        elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC rejected
        assert_eq!(validate_elf64_module(&elf), Err(KmodError::NotRelocatable));
    }
}
