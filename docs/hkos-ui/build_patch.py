#!/usr/bin/env python3
"""Deterministic cumulative ZIP patch builder for HKUX-09-10.

Packages ONLY complete modified and newly created tracked/project files since the
configured baseline commit, preserving exact project-relative POSIX paths, plus:
  - PATCH-MANIFEST.json
  - SHA256SUMS.txt
  - MIGRATION-AND-ROLLBACK.md
  - HKOS2-Desktop-Explorer-Adaptive-UI-Status.snapshot.json

Excludes build artifacts (target/, build/, dist/, etc.), secrets, and proprietary
binaries. Never mutates repository source files or .gitignore.
"""
from __future__ import annotations

import argparse
import datetime as dt
import fnmatch
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import zipfile
from collections import Counter
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_BASELINE = "2f3258939d9d3c55e66527845efd31f9a0b64907"
DEFAULT_OUTPUT = ROOT / "release" / "HKOS-UI-cumulative-patch.zip"
STATUS_PATH = ROOT / "docs" / "hkos-ui" / "HKOS2-Desktop-Explorer-Adaptive-UI-Status.json"

EXCLUDED_DIRS = {
    ".git",
    "target",
    "build",
    "dist",
    "out",
    "outputs",
    "archives",
    "release",
    "__pycache__",
    ".venv",
    "venv",
    "node_modules",
    ".cargo-home",
}

EXCLUDED_EXTENSIONS = {
    ".log",
    ".pyc",
    ".pyo",
    ".img",
    ".iso",
    ".raw",
    ".vhd",
    ".vhdx",
    ".qcow2",
    ".zip",
    ".tar",
    ".gz",
    ".7z",
    ".deb",
    ".rpm",
    ".msi",
    ".exe",
    ".dll",
    ".sys",
    ".so",
    ".ko",
    ".o",
    ".a",
    ".rlib",
    ".rmeta",
    ".pdb",
    ".pfx",
    ".key",
    ".pem",
    ".p12",
    ".kdbx",
    ".crt",
}

EXCLUDED_NAME_PATTERNS = (
    ".env",
    ".env.*",
    "~$*",
    "*secret*",
    "*credential*",
    "id_rsa*",
    "id_ed25519*",
)

FIXED_ZIP_TIME = (2026, 12, 19, 0, 0, 0)
STATUS_SNAPSHOT_ARCNAME = "HKOS2-Desktop-Explorer-Adaptive-UI-Status.snapshot.json"
MANIFEST_ARCNAME = "PATCH-MANIFEST.json"
CHECKSUMS_ARCNAME = "SHA256SUMS.txt"
MIGRATION_ARCNAME = "MIGRATION-AND-ROLLBACK.md"
META_ARCNAMES = {
    STATUS_SNAPSHOT_ARCNAME,
    MANIFEST_ARCNAME,
    CHECKSUMS_ARCNAME,
    MIGRATION_ARCNAME,
}


def run_git(args: list[str], cwd: Path = ROOT) -> str:
    proc = subprocess.run(
        ["git", *args],
        cwd=str(cwd),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} failed ({proc.returncode}): {proc.stderr.strip()}")
    return proc.stdout


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def exclusion_reason(rel_posix: str, root: Path, allow_paths: set[str]) -> str | None:
    if rel_posix in allow_paths:
        return None
    parts = Path(rel_posix).parts
    if not parts:
        return "empty_path"
    for part in parts[:-1]:
        if part in EXCLUDED_DIRS:
            return f"excluded_dir:{part}"
    if parts[0] in EXCLUDED_DIRS:
        return f"excluded_dir:{parts[0]}"
    name = parts[-1]
    lower_name = name.lower()
    for pat in EXCLUDED_NAME_PATTERNS:
        if fnmatch.fnmatch(lower_name, pat):
            return f"excluded_pattern:{pat}"
    suffix = Path(name).suffix.lower()
    if suffix in EXCLUDED_EXTENSIONS:
        return f"excluded_ext:{suffix}"
    full = root / rel_posix
    if full.is_symlink():
        return "symlink"
    return None


def collect_changes(
    baseline: str,
    root: Path = ROOT,
    allow_paths: set[str] | None = None,
) -> tuple[list[dict[str, Any]], list[str], list[dict[str, str]]]:
    """Collect modified/added files and removed files since baseline commit."""
    allow = allow_paths or set()
    # Verify baseline resolves to a valid commit
    resolved_baseline = run_git(["rev-parse", "--verify", f"{baseline}^{{commit}}"], cwd=root).strip()

    changed: dict[str, str] = {}
    removed: set[str] = set()
    excluded: list[dict[str, str]] = []

    # 1. Tracked differences between baseline commit and working tree
    diff_out = run_git(["diff", "--name-status", "--no-renames", "-z", resolved_baseline], cwd=root)
    tokens = diff_out.split("\0")
    i = 0
    while i + 1 < len(tokens):
        code = tokens[i]
        rel = tokens[i + 1].replace("\\", "/")
        i += 2
        if not code or not rel:
            continue
        reason = exclusion_reason(rel, root, allow)
        if reason:
            excluded.append({"path": rel, "reason": reason})
            continue
        if code.startswith("D"):
            removed.add(rel)
        elif code[0] in ("A", "M", "T", "U"):
            changed[rel] = "added" if code.startswith("A") else "modified"

    # 2. Newly created untracked project files (respecting .gitignore)
    untracked_out = run_git(["ls-files", "--others", "--exclude-standard", "-z"], cwd=root)
    for raw in untracked_out.split("\0"):
        rel = raw.replace("\\", "/")
        if not rel:
            continue
        reason = exclusion_reason(rel, root, allow)
        if reason:
            excluded.append({"path": rel, "reason": reason})
            continue
        if rel not in changed:
            changed[rel] = "added"

    included_files: list[dict[str, Any]] = []
    for rel in sorted(changed):
        full = root / rel
        if not full.is_file():
            excluded.append({"path": rel, "reason": "not_regular_file"})
            continue
        included_files.append(
            {
                "path": rel,
                "change_type": changed[rel],
                "size_bytes": full.stat().st_size,
                "sha256": sha256_file(full),
            }
        )

    removed_sorted = sorted(removed - set(changed))
    excluded.sort(key=lambda x: (x["path"], x["reason"]))
    return included_files, removed_sorted, excluded


def load_status_summary(status_path: Path) -> tuple[dict[str, Any], bytes]:
    if not status_path.is_file():
        return {"present": False}, b"{}\n"
    raw = status_path.read_bytes()
    data = json.loads(raw.decode("utf-8"))
    counts = Counter(row["status"] for row in data.get("tickets", {}).values())
    verified = sorted(
        tid
        for tid, row in data.get("tickets", {}).items()
        if row.get("status") in ("verified", "verified_existing")
    )
    partial = sorted(
        tid for tid, row in data.get("tickets", {}).items() if row.get("status") == "partial"
    )
    blocked = sorted(
        tid for tid, row in data.get("tickets", {}).items() if row.get("status") == "blocked"
    )
    summary = {
        "present": True,
        "schema_version": data.get("schema_version"),
        "baseline_commit": data.get("baseline_commit"),
        "last_verified_build": data.get("last_verified_build"),
        "updated_at": data.get("updated_at"),
        "status_counts": dict(sorted(counts.items())),
        "verified_tickets": verified,
        "partial_tickets": partial,
        "blocked_tickets": blocked,
        "next_ready_tickets": data.get("next_ready_tickets", []),
        "enabling_tickets_count": len(data.get("added_enabling_tickets", [])),
    }
    return summary, raw


def render_migration_doc(
    baseline_commit: str,
    head_commit: str,
    included_files: list[dict[str, Any]],
    removed_files: list[str],
    status_summary: dict[str, Any],
) -> str:
    added_count = sum(1 for f in included_files if f["change_type"] == "added")
    mod_count = sum(1 for f in included_files if f["change_type"] == "modified")
    verified_list = ", ".join(status_summary.get("verified_tickets", [])) or "none yet"
    partial_list = ", ".join(status_summary.get("partial_tickets", [])) or "none"
    blocked_list = ", ".join(status_summary.get("blocked_tickets", [])) or "none"
    ready_list = ", ".join(status_summary.get("next_ready_tickets", [])) or "none"

    lines = [
        "# HKOS2 UI Cumulative Patch — Migration & Rollback Instructions",
        "",
        "## 1. Provenance & Scope",
        f"- **Baseline commit:** `{baseline_commit}`",
        f"- **Source HEAD when packaged:** `{head_commit}`",
        f"- **Packaged project files:** {len(included_files)} ({added_count} added, {mod_count} modified)",
        f"- **Removed files since baseline:** {len(removed_files)}",
        f"- **Verified HKUX tickets:** {verified_list}",
        f"- **Partial HKUX tickets:** {partial_list}",
        f"- **Blocked HKUX tickets:** {blocked_list}",
        f"- **Next ready HKUX tickets:** {ready_list}",
        "",
        "## 2. Pre-Apply Verification (Windows PowerShell 5.1)",
        "1. Confirm your repository is clean and at the exact baseline commit:",
        "   ```powershell",
        f"   git rev-parse HEAD  # Expected: {baseline_commit}",
        "   git status --short  # Expected: empty",
        "   ```",
        "2. Extract this archive into a temporary staging folder and verify `SHA256SUMS.txt`:",
        "   ```powershell",
        "   python docs/hkos-ui/build_patch.py --verify release/HKOS-UI-cumulative-patch.zip",
        "   ```",
        "",
        "## 3. Applying the Cumulative Patch",
        "1. Copy every project-relative file listed in `PATCH-MANIFEST.json` (`files[]`) over the repository root.",
        "   Do NOT copy top-level archive metadata files (`PATCH-MANIFEST.json`, `SHA256SUMS.txt`, `MIGRATION-AND-ROLLBACK.md`, `HKOS2-Desktop-Explorer-Adaptive-UI-Status.snapshot.json`) into the repository root.",
    ]

    if removed_files:
        lines.append("2. Remove the following files deleted since baseline:")
        for rel in removed_files:
            lines.append(f"   - `{rel}`")
    else:
        lines.append("2. No tracked files were deleted since baseline (no removals required).")

    lines.extend(
        [
            "3. Rebuild and verify using the Windows-native toolchain:",
            "   ```powershell",
            "   .\\scripts\\build.ps1 -Profile debug",
            "   python scripts/hkux-state.py",
            "   .\\test-boot.ps1 -NoBuild",
            "   ```",
            "",
            "## 4. Rollback Procedure",
            "If any regression or unexpected issue occurs, restore the repository cleanly to baseline:",
            "```powershell",
            f"git reset --hard {baseline_commit}",
            "```",
            "To remove untracked files that were added by this patch (review `--dry-run` first!):",
            "```powershell",
            "git clean -fd --dry-run",
            "# After reviewing the list, delete only the added paths listed in PATCH-MANIFEST.json.",
            "```",
            "",
            "## 5. Notes & Excluded Artifacts",
            "- This archive contains ONLY complete modified/new project files (no partial unified diffs).",
            "- Excluded by policy: `target/`, `build/`, `dist/`, `release/`, disk images, logs, secrets, and proprietary binaries.",
            "- Unfinished/unverified work is tracked honestly in `HKOS2-Desktop-Explorer-Adaptive-UI-Status.snapshot.json` and `docs/hkos-ui/known-limitations.md`.",
            "",
        ]
    )
    return "\n".join(lines)


def write_zip_entry(zf: zipfile.ZipFile, arcname: str, data: bytes) -> None:
    info = zipfile.ZipInfo(filename=arcname, date_time=FIXED_ZIP_TIME)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.create_system = 3  # Unix permissions for deterministic cross-platform zip
    info.external_attr = 0o100644 << 16
    zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)


def verify_patch_zip(zip_path: Path) -> int:
    if not zip_path.is_file():
        print(f"ERROR: patch archive not found: {zip_path}", file=sys.stderr)
        return 1
    with zipfile.ZipFile(zip_path, "r") as zf:
        bad = zf.testzip()
        if bad is not None:
            print(f"ERROR: corrupt zip entry: {bad}", file=sys.stderr)
            return 1
        names = set(zf.namelist())
        for req in META_ARCNAMES:
            if req not in names:
                print(f"ERROR: missing required metadata entry: {req}", file=sys.stderr)
                return 1
        manifest = json.loads(zf.read(MANIFEST_ARCNAME).decode("utf-8"))
        sums_text = zf.read(CHECKSUMS_ARCNAME).decode("utf-8")

        manifest_files = {f["path"]: f for f in manifest["files"]}
        # Verify every manifest file exists in archive and matches sha256 + size
        for rel, entry in manifest_files.items():
            if rel not in names:
                print(f"ERROR: manifest file missing from zip: {rel}", file=sys.stderr)
                return 1
            data = zf.read(rel)
            if len(data) != entry["size_bytes"] or sha256_bytes(data) != entry["sha256"]:
                print(f"ERROR: hash/size mismatch for {rel}", file=sys.stderr)
                return 1

        # Verify no extra unexpected entries
        expected_names = set(manifest_files) | META_ARCNAMES
        if names != expected_names:
            print(
                f"ERROR: archive entries differ from manifest: extra={sorted(names - expected_names)}, "
                f"missing={sorted(expected_names - names)}",
                file=sys.stderr,
            )
            return 1

        # Verify SHA256SUMS.txt
        checked = 0
        for line in sums_text.splitlines():
            line = line.strip()
            if not line:
                continue
            expected_hash, arc = line.split(None, 1)
            arc = arc.strip()
            if arc not in names:
                print(f"ERROR: SHA256SUMS references missing entry: {arc}", file=sys.stderr)
                return 1
            actual_hash = sha256_bytes(zf.read(arc))
            if actual_hash != expected_hash.lower():
                print(f"ERROR: SHA256SUMS mismatch for {arc}: {actual_hash} != {expected_hash}", file=sys.stderr)
                return 1
            checked += 1

        expected_sum_targets = names - {CHECKSUMS_ARCNAME}
        if checked != len(expected_sum_targets):
            print(f"ERROR: SHA256SUMS count {checked} != expected {len(expected_sum_targets)}", file=sys.stderr)
            return 1

        print(
            f"VERIFIED: {zip_path} | baseline={manifest['baseline_commit'][:12]} | "
            f"project_files={len(manifest_files)} | removed={len(manifest['removed_files'])} | "
            f"checksums_ok={checked}"
        )
        return 0


def build_patch(args: argparse.Namespace) -> int:
    resolved_baseline = run_git(["rev-parse", "--verify", f"{args.baseline}^{{commit}}"]).strip()
    head_commit = run_git(["rev-parse", "HEAD"]).strip()
    allow_paths = {p.replace("\\", "/") for p in (args.allow_path or [])}

    included_files, removed_files, excluded = collect_changes(resolved_baseline, ROOT, allow_paths)
    status_summary, status_raw = load_status_summary(Path(args.status))
    total_bytes = sum(f["size_bytes"] for f in included_files)

    manifest = {
        "schema_version": 1,
        "generated_at": None if args.deterministic else dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
        "baseline_commit": resolved_baseline,
        "head_commit": head_commit,
        "output_archive": (
            Path(args.output).resolve().relative_to(ROOT).as_posix()
            if Path(args.output).resolve().is_relative_to(ROOT)
            else Path(args.output).name
        ),
        "summary": {
            "total_files": len(included_files),
            "added_files": sum(1 for f in included_files if f["change_type"] == "added"),
            "modified_files": sum(1 for f in included_files if f["change_type"] == "modified"),
            "removed_files": len(removed_files),
            "excluded_candidates": len(excluded),
            "total_bytes": total_bytes,
        },
        "status_summary": status_summary,
        "files": included_files,
        "removed_files": removed_files,
        "excluded_candidates": excluded,
    }

    if args.dry_run:
        if args.json:
            print(json.dumps({"dry_run": True, "manifest": manifest}, indent=2))
        else:
            print(f"DRY-RUN cumulative patch since {resolved_baseline[:12]} (HEAD={head_commit[:12]}):")
            print(f"  Output target : {args.output}")
            print(
                f"  Project files : {manifest['summary']['total_files']} "
                f"(+{manifest['summary']['added_files']} added, ~{manifest['summary']['modified_files']} modified, "
                f"-{manifest['summary']['removed_files']} removed, {total_bytes} bytes)"
            )
            for f in included_files:
                print(f"    [{f['change_type'][0].upper()}] {f['path']} ({f['size_bytes']} B)")
            for rel in removed_files:
                print(f"    [D] {rel}")
            if excluded:
                print(f"  Excluded ({len(excluded)}):")
                for ex in excluded[:20]:
                    print(f"    [X] {ex['path']} ({ex['reason']})")
                if len(excluded) > 20:
                    print(f"    ... and {len(excluded) - 20} more")
        return 0

    migration_bytes = render_migration_doc(
        resolved_baseline, head_commit, included_files, removed_files, status_summary
    ).encode("utf-8")
    manifest_bytes = (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode("utf-8")

    # Compute SHA256SUMS over all project files + metadata files (excluding SHA256SUMS.txt itself)
    sum_entries: list[tuple[str, str]] = [
        (f["path"], f["sha256"]) for f in included_files
    ]
    sum_entries.append((STATUS_SNAPSHOT_ARCNAME, sha256_bytes(status_raw)))
    sum_entries.append((MANIFEST_ARCNAME, sha256_bytes(manifest_bytes)))
    sum_entries.append((MIGRATION_ARCNAME, sha256_bytes(migration_bytes)))
    sum_entries.sort(key=lambda x: x[0])
    sums_bytes = ("\n".join(f"{digest}  {name}" for name, digest in sum_entries) + "\n").encode("utf-8")

    out_path = Path(args.output)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".patch_", suffix=".zip.tmp", dir=str(out_path.parent))
    os.close(fd)
    try:
        with zipfile.ZipFile(tmp_name, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            for f in included_files:
                write_zip_entry(zf, f["path"], (ROOT / f["path"]).read_bytes())
            write_zip_entry(zf, STATUS_SNAPSHOT_ARCNAME, status_raw)
            write_zip_entry(zf, MIGRATION_ARCNAME, migration_bytes)
            write_zip_entry(zf, MANIFEST_ARCNAME, manifest_bytes)
            write_zip_entry(zf, CHECKSUMS_ARCNAME, sums_bytes)
        os.replace(tmp_name, out_path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise

    zip_sha = sha256_file(out_path)
    print(
        f"BUILT: {out_path} ({out_path.stat().st_size} bytes, sha256={zip_sha}) | "
        f"files={len(included_files)} removed={len(removed_files)}"
    )
    return verify_patch_zip(out_path)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Build or verify deterministic HKOS2 UI cumulative ZIP patch (HKUX-09-10)."
    )
    parser.add_argument("--baseline", default=DEFAULT_BASELINE, help="Baseline git commit SHA")
    parser.add_argument("--output", default=str(DEFAULT_OUTPUT), help="Output ZIP path")
    parser.add_argument("--status", default=str(STATUS_PATH), help="Path to HKUX Status JSON")
    parser.add_argument("--allow-path", action="append", help="Explicitly allow an excluded relative path")
    parser.add_argument("--deterministic", action="store_true", help="Omit wall-clock generated_at for bit-identical zips")
    parser.add_argument("--dry-run", action="store_true", help="List files and manifest without writing ZIP")
    parser.add_argument("--json", action="store_true", help="Emit JSON summary on --dry-run")
    parser.add_argument("--verify", type=Path, help="Verify an existing patch ZIP instead of building")
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        if args.verify:
            return verify_patch_zip(args.verify)
        return build_patch(args)
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
