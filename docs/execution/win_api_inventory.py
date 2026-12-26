#!/usr/bin/env python3
"""Automated Windows API compatibility inventory comparing windows_exports.rs (Win64) and windows32.rs (Win32),
including implemented vs stubbed/deferred classification."""
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WIN64_EXPORTS_FILE = ROOT / "kernel" / "src" / "windows_exports.rs"
WIN64_IMPL_FILE = ROOT / "kernel" / "src" / "windows.rs"
WIN32_FILE = ROOT / "kernel" / "src" / "windows32.rs"
OUT_FILE = ROOT / "docs" / "execution" / "WIN_API_INVENTORY.json"


def extract_win64_exports(text: str) -> dict[str, list[str]]:
    by_dll: dict[str, set[str]] = {}
    for dll, sym in re.findall(r'\(\s*"([a-z0-9_.-]+)"\s*,\s*"([^"]+)"\s*\)', text):
        by_dll.setdefault(dll.lower(), set()).add(sym)
    return {k: sorted(v) for k, v in sorted(by_dll.items())}


def extract_win32_apis(text: str) -> list[str]:
    m = re.search(r'const\s+APIS\s*:\s*\[[^\]]+\]\s*=\s*\[(.*?)\];', text, re.S)
    if not m:
        return []
    return sorted(set(re.findall(r'\(\s*"([^"]+)"\s*,\s*\d+\s*\)', m.group(1))))


def classify_win64(w64_syms: set[str], impl_text: str) -> tuple[int, int]:
    # Heuristic: symbols referenced in windows.rs dispatch arms vs deferred/stubbed
    implemented = sum(1 for s in w64_syms if f'"{s}"' in impl_text)
    stubbed_or_other = len(w64_syms) - implemented
    return implemented, stubbed_or_other


def main() -> None:
    w64_text = WIN64_EXPORTS_FILE.read_text(encoding="utf-8", errors="replace")
    w64_impl_text = WIN64_IMPL_FILE.read_text(encoding="utf-8", errors="replace")
    w32_text = WIN32_FILE.read_text(encoding="utf-8", errors="replace")

    w64 = extract_win64_exports(w64_text)
    w32_apis = extract_win32_apis(w32_text)

    w64_syms = {sym for syms in w64.values() for sym in syms}
    w32_set = set(w32_apis)

    w64_impl_count, w64_stub_count = classify_win64(w64_syms, w64_impl_text)
    w32_impl_count = sum(1 for s in w32_set if f'"{s}"' in w32_text)

    report = {
        "schema_version": 1,
        "win64_exports_file": "kernel/src/windows_exports.rs",
        "win64_impl_file": "kernel/src/windows.rs",
        "win32_exports_file": "kernel/src/windows32.rs",
        "win64_dll_count": len(w64),
        "win64_export_count": sum(len(v) for v in w64.values()),
        "win64_unique_symbols": len(w64_syms),
        "win64_implemented_in_windows_rs": w64_impl_count,
        "win64_other_or_stubbed": w64_stub_count,
        "win32_api_count": len(w32_apis),
        "win32_implemented_in_windows32_rs": w32_impl_count,
        "shared_symbol_count": len(w64_syms & w32_set),
        "win32_only_count": len(w32_set - w64_syms),
        "win64_by_dll": {k: len(v) for k, v in w64.items()},
    }
    OUT_FILE.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(
        f"Wrote {OUT_FILE}: Win64={report['win64_export_count']} ({w64_impl_count} in windows.rs, "
        f"{w64_stub_count} other/stubbed), Win32={report['win32_api_count']} ({w32_impl_count} in windows32.rs)"
    )


if __name__ == "__main__":
    main()
