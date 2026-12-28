const MODULES: &[&str] = &[
    "kernel32.dll", "ntdll.dll", "advapi32.dll", "user32.dll", "gdi32.dll", "msvcrt.dll",
    "ucrtbase.dll", "ws2_32.dll", "winmm.dll", "shell32.dll", "shlwapi.dll", "comdlg32.dll",
    "comctl32.dll", "ole32.dll", "oleaut32.dll", "bcrypt.dll", "opengl32.dll", "dxgi.dll",
    "d3d11.dll", "psapi.dll", "iphlpapi.dll", "userenv.dll", "version.dll", "dwmapi.dll",
    "uxtheme.dll", "secur32.dll", "dbghelp.dll", "msimg32.dll", "powrprof.dll", "winhttp.dll",
    "wininet.dll", "setupapi.dll", "wtsapi32.dll", "mscoree.dll", "gdiplus.dll", "imm32.dll",
    "cabinet.dll", "rpcrt4.dll", "vcruntime140.dll", "msvcp140.dll", "msacm32.dll", "dsound.dll",
    "ddraw.dll", "crypt32.dll", "netapi32.dll", "oledlg.dll", "winspool.drv", "xinput1_4.dll",
    "d3d9.dll", "d3d12.dll", "dnsapi.dll", "hid.dll", "avrt.dll",
];
const HANDLE_BASE: u32 = 0xF000_0000;

pub fn api_set_group(library: &str) -> Option<&'static str> {
    let leaf = library.rsplit(['\\', '/']).next().unwrap_or(library);
    let lower = leaf.to_ascii_lowercase();
    let dll = lower.trim_end_matches(".dll");
    let rest = dll
        .strip_prefix("api-ms-win-")
        .or_else(|| dll.strip_prefix("ext-ms-win-"))?;
    Some(if rest.starts_with("crt-") {
        "msvcrt"
    } else if rest.starts_with("ntuser-")
        || rest.starts_with("rtcore-ntuser-")
        || rest.starts_with("ui-")
        || rest.starts_with("downlevel-user32-")
    {
        "user32"
    } else if rest.starts_with("gdi-") || rest.starts_with("downlevel-gdi32-") {
        "gdi32"
    } else if rest.starts_with("winsock-") {
        "ws2_32"
    } else if rest.starts_with("mm-") {
        "winmm"
    } else if rest.starts_with("core-")
        || rest.starts_with("appmodel-")
        || rest.starts_with("security-")
        || rest.starts_with("eventing-")
    {
        "kernel32"
    } else {
        return None;
    })
}

pub fn module_handle(library: &str) -> Option<u32> {
    let leaf = library.rsplit(['\\', '/']).next().unwrap_or(library);
    let lower = leaf.to_ascii_lowercase();
    let index = if lower.starts_with("api-ms-win-crt-") {
        MODULES.iter().position(|name| *name == "msvcrt.dll")?
    } else {
        MODULES.iter().position(|name| *name == lower)?
    };
    HANDLE_BASE.checked_add((index as u32).checked_mul(4)?)
}

pub fn group_handle(group: &str) -> Option<u32> {
    let host = match group {
        "kernel32" => "kernel32.dll",
        "user32" => "user32.dll",
        "gdi32" => "gdi32.dll",
        "ws2_32" => "ws2_32.dll",
        "winmm" => "winmm.dll",
        "xinput" => "xinput1_4.dll",
        "opengl32" => "opengl32.dll",
        "version" => "version.dll",
        "dxgi" => "dxgi.dll",
        "d3d11" => "d3d11.dll",
        "d3d9" => "d3d9.dll",
        "d3d12" => "d3d12.dll",
        "iphlpapi" => "iphlpapi.dll",
        "userenv" => "userenv.dll",
        "psapi" => "psapi.dll",
        "crypt32" => "crypt32.dll",
        "dbghelp" => "dbghelp.dll",
        "secur32" => "secur32.dll",
        "dnsapi" => "dnsapi.dll",
        "dwmapi" => "dwmapi.dll",
        "uxtheme" => "uxtheme.dll",
        "winhttp" => "winhttp.dll",
        "wininet" => "wininet.dll",
        "powrprof" => "powrprof.dll",
        "hid" => "hid.dll",
        "winspool" => "winspool.drv",
        "setupapi" => "setupapi.dll",
        "wtsapi32" => "wtsapi32.dll",
        "msimg32" => "msimg32.dll",
        "avrt" => "avrt.dll",
        "mscoree" => "mscoree.dll",
        "comctl32" => "comctl32.dll",
        "oleaut32" => "oleaut32.dll",
        "shell32" => "shell32.dll",
        "comdlg32" => "comdlg32.dll",
        "gdiplus" => "gdiplus.dll",
        "imm32" => "imm32.dll",
        "shlwapi" => "shlwapi.dll",
        "cabinet" => "cabinet.dll",
        "msvcrt" => "msvcrt.dll",
        _ => return None,
    };
    module_handle(host)
}

pub fn module_name(handle: u32) -> Option<&'static str> {
    let offset = handle.checked_sub(HANDLE_BASE)?;
    if offset % 4 != 0 {
        return None;
    }
    MODULES.get((offset / 4) as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_handles_are_stable_and_distinct() {
        assert_eq!(module_handle("KERNEL32.DLL"), module_handle("kernel32.dll"));
        assert_ne!(module_handle("kernel32.dll"), module_handle("user32.dll"));
        assert_eq!(module_name(module_handle("user32.dll").unwrap()), Some("user32.dll"));
    }

    #[test]
    fn crt_api_sets_resolve_to_the_crt_module() {
        let handle = module_handle("api-ms-win-crt-stdio-l1-1-0.dll").unwrap();
        assert_eq!(module_name(handle), Some("msvcrt.dll"));
        assert_eq!(group_handle("msvcrt"), Some(handle));
    }

    #[test]
    fn unknown_libraries_do_not_receive_builtin_handles() {
        assert_eq!(module_handle("unsupported.dll"), None);
        assert_eq!(module_name(HANDLE_BASE + 2), None);
        assert_eq!(group_handle("unsupported"), None);
    }

    #[test]
    fn host_groups_produce_distinct_module_handles() {
        assert_ne!(group_handle("kernel32"), group_handle("user32"));
        assert_eq!(module_name(group_handle("d3d12").unwrap()), Some("d3d12.dll"));
    }

    #[test]
    fn api_set_contracts_resolve_only_known_families() {
        assert_eq!(api_set_group("API-MS-WIN-CORE-FILE-L1-1-0.DLL"), Some("kernel32"));
        assert_eq!(api_set_group("ext-ms-win-ntuser-window-l1-1-0.dll"), Some("user32"));
        assert_eq!(api_set_group("api-ms-win-crt-stdio-l1-1-0.dll"), Some("msvcrt"));
        assert_eq!(api_set_group("api-ms-win-unknown-l1-1-0.dll"), None);
    }
}
