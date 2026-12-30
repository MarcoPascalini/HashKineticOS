use crate::*;

#[allow(dead_code)]
#[path = "../../kernel/src/pure/linux_abi.rs"]
mod elf;
#[allow(dead_code)]
#[path = "../../kernel/src/pure/pe.rs"]
mod pe;

fn word(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(offset..)?.get(..8)?.try_into().ok()?,
    ))
}

// DT_STRTAB is a virtual address. Only file-backed bytes of PT_LOAD are usable.
fn linux_dependencies(data: &[u8], deps: &mut Vec<String>) -> Option<()> {
    let image = elf::parse(data).ok()?;
    if let Some(loader) = image.interp {
        deps.push(loader.rsplit('/').next()?.into());
    }
    let headers = data.get(image.phoff as usize..)?;
    for h in headers
        .chunks_exact(image.phentsize as usize)
        .take(image.phnum as usize)
    {
        if h.get(..4)? != 2u32.to_le_bytes() {
            continue;
        }
        let dynamic = data
            .get(word(h, 8)? as usize..)?
            .get(..word(h, 32)? as usize)?;
        let entries = dynamic
            .chunks_exact(16)
            .take_while(|d| word(d, 0) != Some(0));
        let value = |tag| word(entries.clone().find(|d| word(d, 0) == Some(tag))?, 8);
        let addr = value(5)?;
        let seg = image
            .segs
            .iter()
            .find(|s| addr.checked_sub(s.vaddr).is_some_and(|off| off < s.filesz))?;
        let delta = addr - seg.vaddr;
        let size = value(10)?;
        if size > seg.filesz - delta {
            return None;
        }
        let strings = data
            .get(seg.offset.checked_add(delta)? as usize..)?
            .get(..size as usize)?;
        for d in entries.filter(|d| word(d, 0) == Some(1)) {
            let tail = strings.get(word(d, 8)? as usize..)?;
            let name = core::str::from_utf8(&tail[..tail.iter().position(|b| *b == 0)?]).ok()?;
            deps.push(name.into());
        }
    }
    Some(())
}

pub fn discover(sources: &mut Vec<String>, names: &mut Vec<String>) -> Result<(), String> {
    let Some((parent, _)) = sources[0].rsplit_once('/') else {
        return Ok(());
    };
    let parent = String::from(parent);
    let Ok(list) = readdir(if parent.is_empty() { "/" } else { &parent }) else {
        return Ok(());
    };
    let mut index = 0;
    while index < sources.len() {
        let data =
            read_file(&sources[index]).map_err(|e| format!("{} {}", sources[index], errname(e)))?;
        let mut deps = Vec::new();
        let windows = data.starts_with(b"MZ");
        if windows {
            let image = if index == 0 {
                pe::parse(&data).or_else(|_| pe::parse_pe32(&data))
            } else {
                pe::parse_library(&data).or_else(|_| pe::parse_pe32_library(&data))
            };
            if let Ok(img) = image {
                for import in img.imports {
                    if !deps.contains(&import.dll) {
                        deps.push(import.dll);
                    }
                }
            }
            // LoadLibrary plugins and managed sidecars do not appear in the import table.
            if index == 0 {
                let base = names[0].rsplit_once('.').map_or(names[0].as_str(), |v| v.0);
                if base.eq_ignore_ascii_case("7zFM") || base.eq_ignore_ascii_case("7zG") {
                    deps.push("7z.dll".into());
                    deps.push("7-zip.dll".into());
                }
                for suffix in [
                    ".dll",
                    ".deps.json",
                    ".runtimeconfig.json",
                    ".exe.config",
                    ".exe.manifest",
                ] {
                    deps.push(format!("{}{}", base, suffix));
                }
            }
        } else if data.starts_with(b"\x7fELF") {
            linux_dependencies(&data, &mut deps);
        }
        index += 1;
        for dep in deps {
            if dep.is_empty()
                || dep.starts_with('.')
                || dep.contains(['/', '\\', ':'])
                || dep.chars().any(char::is_control)
                || names.iter().any(|n| n.eq_ignore_ascii_case(&dep))
            {
                continue;
            }
            let Some(name) = list
                .lines()
                .filter_map(|line| line.split_once('\t').map(|v| v.0))
                .find(|n| *n == dep || (windows && n.eq_ignore_ascii_case(&dep)))
            else {
                continue;
            };
            println!("Discovered {}", name);
            names.push(name.into());
            sources.push(format!("{}/{}", parent, name));
        }
    }
    Ok(())
}
