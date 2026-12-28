"""Index local kernel declarations and compare explicit ACPI behavior mappings.
Lexical matches never promote a ticket to verified. No source bodies are exported.
"""
from pathlib import Path
import hashlib
import json
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "build" / "kernel-audit"
DECL = re.compile(r"^\s*(?:(?:pub(?:\([^)]*\))?|unsafe|async|extern \"C\")\s+)*(fn|struct|enum|trait|const|static|mod|type)\s+(\w+)|^\s*#define\s+(\w+)|^(Acpi\w+)\s*\(", re.M)
REFERENCES = {
    "reactos": ["drivers/bus/acpi/acpica/tables"],
    "linux": ["drivers/acpi/acpica/tables", "drivers/acpi/acpica"],
    "freebsd-src": ["sys/contrib/dev/acpica/components/tables"],
    "redox-kernel": ["src/acpi"],
}


def index(base, files):
    for path in sorted(set(files)):
        raw = path.read_bytes()
        source = raw.decode("utf8", errors="replace")
        symbols = []
        line, pos = 1, 0
        for match in DECL.finditer(source):
            kind, ident, macro, function = match.groups()
            offset = match.start(2 if ident else 3 if macro else 4)
            line += source.count("\n", pos, offset)
            pos = offset
            symbols.append([kind or ("macro" if macro else "function"), ident or macro or function, line])
        yield dict(path=path.relative_to(base).as_posix(), sha256=hashlib.sha256(raw).hexdigest(), symbols=symbols)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    inventories = {"hkos": list(index(ROOT, (ROOT / "kernel/src").rglob("*.rs")))}
    manifest = {}
    for name, dirs in REFERENCES.items():
        repo = ROOT / "upstream" / name
        if not (repo / ".git").exists():
            manifest[name] = {"status": "BLOCKED_EXTERNAL", "reason": "local checkout missing"}
            continue
        commit = subprocess.check_output(["git", "-c", "safe.directory=" + repo.as_posix(), "-C", str(repo), "rev-parse", "HEAD"], text=True).strip()
        paths = [p for d in dirs for p in (repo / d).rglob("*") if p.suffix in {".rs", ".c", ".h"} and p.is_file()]
        inventories[name] = list(index(repo, paths))
        manifest[name] = {"head": commit, "files_indexed": len(inventories[name])}
    def locate(name, symbol):
        return [f"{f['path']}:{line}" for f in inventories.get(name, []) for _, ident, line in f["symbols"] if ident == symbol]
    comparisons = []
    for upstream, local in [("AcpiTbValidateRsdp", "discover_root"), ("AcpiTbParseRootTable", "init"), ("AcpiTbVerifyChecksum", "checksum_ok")]:
        matches = [p for p in locate("hkos", local) if p.startswith(("kernel/src/acpi.rs:", "kernel/src/pure/madt.rs:"))]
        comparisons.append(dict(reference=upstream, reactos=locate("reactos", upstream), hkos=matches,
                                review="inspect semantics" if matches else "missing declaration", ticket="S1-BOOT-01"))
    for name, data in inventories.items():
        (OUT / (name + ".json")).write_text(json.dumps(data, indent=2))
    report = dict(scope="ACPI root discovery only", sources=manifest, comparisons=comparisons, kernel_files=len(inventories["hkos"]))
    (OUT / "comparison.json").write_text(json.dumps(report, indent=2))
    print(json.dumps(report))


if __name__ == "__main__":
    main()
