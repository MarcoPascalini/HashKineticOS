#!/usr/bin/env python3
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Reproducible HOST evaluation, never a kernel driver or physical-drive tool."""
import argparse
import gzip
import hashlib
import json
import pathlib
import shutil
import struct
import subprocess
import tarfile
import urllib.request
import zlib

REV = "143ee2a723f6d8f9c97d7b323cd85d6a7b3463aa"
ARCHIVE_SHA256 = "7e053e3242132b3cd48cf01d050d9d8c7514ba778e50620174fa5c55e0a526ef"
ROOT = pathlib.Path(__file__).resolve().parents[2]

def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for b in iter(lambda: f.read(1024 * 1024), b""):
            h.update(b)
    return h.hexdigest()

def regular(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError("offline regular file required; no symlinks or devices")

def run(args, log):
    with log.open("w") as f:
        subprocess.run([str(a) for a in args], stdout=f, stderr=subprocess.STDOUT, check=True)

def partition(raw, dest):
    regular(raw)
    with raw.open("rb") as f:
        boot = f.read(512)
        if boot[3:11] == b"NTFS    ":
            shutil.copyfile(raw, dest)
            return
        f.seek(512)
        h = f.read(512)
        if h[:8] != b"EFI PART":
            raise ValueError("raw NTFS or GPT disk expected")
        size, crc = struct.unpack_from("<II", h, 12)
        if not 92 <= size <= 512:
            raise ValueError("GPT header size")
        checked = bytearray(h[:size]); checked[16:20] = bytes(4)
        if zlib.crc32(checked) != crc:
            raise ValueError("GPT header CRC")
        offset, count, stride, table_crc = struct.unpack_from("<QIII", h, 72)
        if not 0 < count <= 4096 or not 128 <= stride <= 4096:
            raise ValueError("GPT table bounds")
        f.seek(offset * 512); table = f.read(count * stride)
        if len(table) != count * stride or zlib.crc32(table) != table_crc:
            raise ValueError("GPT table CRC")
        matches = []
        for i in range(count):
            e = table[i * stride:(i + 1) * stride]
            if e[:16] == bytes(16): continue
            first, last = struct.unpack_from("<QQ", e, 32)
            if first > last or (last + 1) * 512 > raw.stat().st_size:
                raise ValueError("partition exceeds disk")
            f.seek(first * 512); b = f.read(512)
            if b[3:11] == b"NTFS    ": matches.append((first, last))
        if len(matches) != 1:
            raise ValueError("exactly one NTFS partition required")
        first, last = matches[0]
        if (last - first + 1) * 512 > 256 * 1024 * 1024:
            raise ValueError("test partition exceeds 256 MiB budget")
        f.seek(first * 512)
        with dest.open("xb") as out:
            remaining = (last - first + 1) * 512
            while remaining:
                b = f.read(min(remaining, 1024 * 1024))
                if not b: raise ValueError("truncated partition")
                out.write(b); remaining -= len(b)

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("image", type=pathlib.Path)
    p.add_argument("work_dir", type=pathlib.Path, help="new disposable directory; retained for inspection")
    p.add_argument("--qemu-img", default="qemu-img")
    p.add_argument("--journal", action="store_true", help="qualify HKOS operation journaling; any fault failure exits nonzero")
    p.add_argument("--ntfs-tools-dir", type=pathlib.Path)
    a = p.parse_args(); regular(a.image)
    original_hash = digest(a.image)
    a.work_dir.mkdir(parents=True, exist_ok=False)
    work = a.work_dir.resolve()
    target = ROOT / "target" / "ntfs-evaluation"
    target.mkdir(parents=True, exist_ok=True)
    archive = target / f"{REV}.tar.gz"
    if not archive.exists():
        urllib.request.urlretrieve(f"https://api.github.com/repos/antimatter-studios/rust-fs-ntfs/tarball/{REV}", archive)
    if digest(archive) != ARCHIVE_SHA256:
        raise ValueError("upstream archive hash mismatch; refusing changed source")
    upstream = work / "upstream"; upstream.mkdir()
    with tarfile.open(archive) as t:
        t.extractall(upstream, filter="data")
    roots = list(upstream.iterdir())
    if len(roots) != 1: raise ValueError("unexpected upstream archive root")
    upstream = roots[0]
    run(["cargo", "build", "--locked", "--manifest-path", upstream / "Cargo.toml", "--target-dir", target,
         "--features", "harness,cli", "-j", "2"], work / "build.log")
    debug = target / "debug"; suffix = ".exe" if __import__("os").name == "nt" else ""
    sha = list((debug / "deps").glob("libsha2-*.rlib"))
    if len(sha) != 1: raise ValueError("ambiguous SHA-256 build artifact")
    link = ["--extern", f"fs_ntfs={debug / 'libfs_ntfs.rlib'}", "--extern", f"sha2={sha[0]}", "-L", f"dependency={debug / 'deps'}"]
    harness = debug / f"hkos-ntfs-eval{suffix}"; tests = debug / f"hkos-ntfs-eval-tests{suffix}"
    run(["rustc", "--edition=2021", ROOT / "tools/ntfs-eval/main.rs", *link, "-o", harness], work / "harness-build.log")
    run(["rustc", "--edition=2021", "--test", ROOT / "tools/ntfs-eval/main.rs", *link, "-o", tests], work / "test-build.log")
    run([tests, "--test-threads=1"], work / "unit-tests.log")
    raw = a.image
    if a.image.suffix.lower() == ".vhdx":
        raw = work / "disk.raw"
        run([a.qemu_img, "convert", "-f", "vhdx", "-O", "raw", a.image, raw], work / "convert.log")
    ntfs = work / "ntfs.raw"; partition(raw, ntfs)
    run([harness, ntfs, work / "fault-images", *(["--journal"] if a.journal else [])], work / "results.jsonl")
    sha = list((debug / "deps").glob("libsha2-*.rlib"))
    if len(sha) != 1: raise ValueError("ambiguous SHA-256 build artifact")
    replay = debug / f"hkos-ntfs-replay{suffix}"
    run(["rustc", "--edition=2021", ROOT / "tools/ntfs-eval/replay.rs", *link,
         "-o", replay], work / "replay-build.log")
    fixtures = []
    for gz in sorted((upstream / "test-disks").glob("windows-interrupted-*.img.gz")):
        if ".recovered." in gz.name: continue
        image = work / gz.name[:-3]
        with gzip.open(gz, "rb") as source, image.open("xb") as out:
            shutil.copyfileobj(source, out)
        manifest = gz.with_name(gz.name.replace(".img.gz", ".recovered.manifest"))
        log = work / (image.name + ".jsonl")
        run([replay, image, manifest], log)
        fixtures.append(json.loads(log.read_text()))
        image.unlink()
    references = []
    if a.ntfs_tools_dir:
        for image in sorted((work / "fault-images").glob("*.raw")):
            result = subprocess.run([str(a.ntfs_tools_dir / f"ntfsfix{suffix}"), "--no-action", str(image)], capture_output=True, text=True)
            references.append({"image": image.name, "exit": result.returncode, "output": result.stdout + result.stderr})
        result = subprocess.run([str(a.ntfs_tools_dir / f"ntfscat{suffix}"), str(work / "fault-images/completed-grow.raw"), "/HKOS-EVAL.txt"], capture_output=True, check=True)
        if result.stdout != bytes([0x5a]) * 8192: raise ValueError("independent nonresident readback failed")
    if digest(a.image) != original_hash: raise ValueError("original image hash changed")
    results = [json.loads(line) for line in (work / "results.jsonl").read_text().splitlines()]
    summary = {"upstream_revision": REV, "archive_sha256": ARCHIVE_SHA256,
               "original_preserved": True, "summary": results[-1], "replay_fixtures": fixtures,
               "reference_checks": references, "real_drive_writes_enabled": False}
    (work / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps({"summary": results[-1], "windows_replay_fixtures": len(fixtures),
                      "replayed": sum(f["result"] == "replayed" for f in fixtures),
                      "refused": sum(f["result"] == "refused" for f in fixtures), "original_preserved": True}))

if __name__ == "__main__": main()