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
    let mut resource_dirs=Vec::<String>::new();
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
                    resource_dirs.push("Lang".into());
                }
                if deps.iter().any(|d|d.eq_ignore_ascii_case("libvlc.dll")) ||
                    base.eq_ignore_ascii_case("vlc") || base.eq_ignore_ascii_case("vlc-cache-gen") {
                    for directory in ["plugins","locale","lua","skins","hrtfs"] {
                        resource_dirs.push(directory.into());
                    }
                    deps.push("libvlc.dll".into());
                    deps.push("libvlccore.dll".into());
                }
                resource_dirs.push(format!("{}.exe.local",base));
                resource_dirs.push(format!("{}.resources",base));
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
    // Keep resource paths relative to the application. Do not copy arbitrary
    // siblings of an executable selected from a downloads folder.
    let mut pending=Vec::new();
    for dir in list.lines().filter_map(|line|line.split_once('\t')?.0.strip_suffix('/')) {
        if resource_dirs.iter().any(|d|d.eq_ignore_ascii_case(dir)) {
            pending.push(String::from(dir));
        }
    }
    while let Some(dir)=pending.pop() {
        let path=format!("{}/{}",parent,dir);
        let entries=readdir(&path).map_err(|e|format!("{} {}",path,errname(e)))?;
        for entry in entries.lines() {
            let (raw,_)=entry.split_once('\t').ok_or("invalid resource entry")?;
            let part=raw.strip_suffix('/').unwrap_or(raw);
            if part.is_empty() || matches!(part,"."|"..") || part.contains(['/', '\\', ':']) || part.chars().any(char::is_control) {
                return Err(format!("invalid resource path in {}",dir));
            }
            let relative=format!("{}/{}",dir,part);
            if raw.ends_with('/') {pending.push(relative);continue;}
            sources.push(format!("{}/{}",parent,relative));
            names.push(relative);
        }
    }
    Ok(())
}
