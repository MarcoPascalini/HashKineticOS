#!/usr/bin/env python3
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Repeatable HOST nonresident suite. No physical devices or native-write claims."""
import argparse
import json
import os
import pathlib
import shutil
import struct
import subprocess
import tarfile
import urllib.request
import interoperability
import run as common


def wrap(volume, output):
    common.regular(volume)
    size = volume.stat().st_size
    if size % 512 or size > 256 * 1024 * 1024:
        raise ValueError('bounded sector-aligned volume required')
    with volume.open('rb') as src:
        if src.read(512)[3:11] != b'NTFS    ': raise ValueError('NTFS boot signature required')
    header = bytearray(512)
    header[446:462] = struct.pack('<B3sB3sII', 0, b'\xfe\xff\xff', 7, b'\xfe\xff\xff', 2048, size // 512)
    header[510:512] = b'\x55\xaa'
    with output.open('xb') as dst, volume.open('rb') as src:
        dst.write(header); dst.write(bytes(1048576 - 512)); shutil.copyfileobj(src, dst)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('image', type=pathlib.Path)
    p.add_argument('output', type=pathlib.Path, help='new disposable evidence directory')
    p.add_argument('--creator', required=True, choices=['Windows', 'Linux', 'HKOS', 'other'])
    p.add_argument('--volume', action='store_true', help='input is a bare NTFS volume, not GPT/VHDX')
    p.add_argument('--full-cuts', action='store_true', help='all sector/flush/half-sector cuts, not 36 sampled cuts')
    p.add_argument('--linux-tools', action='store_true', help='run fdisk, sfdisk and NTFS-3G tools from PATH')
    p.add_argument('--vhdx', action='store_true', help='also generate Windows test containers')
    p.add_argument('--qemu-img', default='qemu-img')
    a = p.parse_args(); common.regular(a.image)
    before = common.digest(a.image)
    a.output.mkdir(parents=True, exist_ok=False); work = a.output.resolve()
    summary = {'creator': a.creator, 'writer': 'HKOS-host-experimental', 'source_sha256': before,
               'operations': 'failed', 'windows_chkdsk': 'not-run', 'native_certification': False}
    try:
        target = common.ROOT / 'target' / 'ntfs-evaluation'; target.mkdir(parents=True, exist_ok=True)
        archive = target / (common.REV + '.tar.gz')
        if not archive.exists():
            urllib.request.urlretrieve('https://api.github.com/repos/antimatter-studios/rust-fs-ntfs/tarball/' + common.REV, archive)
        if common.digest(archive) != common.ARCHIVE_SHA256: raise ValueError('pinned upstream hash mismatch')
        upstream = work / 'upstream'; upstream.mkdir()
        with tarfile.open(archive) as t: t.extractall(upstream, filter='data')
        roots = list(upstream.iterdir())
        if len(roots) != 1: raise ValueError('unexpected upstream archive')
        common.run(['cargo', 'build', '--locked', '--manifest-path', roots[0] / 'Cargo.toml', '--target-dir', target,
                    '--features', 'harness,cli', '-j', '2'], work / 'upstream-build.log')
        sha = list((target / 'debug' / 'deps').glob('libsha2-*.rlib'))
        if len(sha) != 1: raise ValueError('ambiguous SHA library')
        tests = work / ('tests.exe' if os.name == 'nt' else 'tests')
        common.run(['rustc', '-O', '--edition=2021', '--test', common.ROOT / 'tools/ntfs-eval/main.rs',
                    '--extern', 'fs_ntfs=' + str(target / 'debug/libfs_ntfs.rlib'), '--extern', 'sha2=' + str(sha[0]),
                    '-L', 'dependency=' + str(target / 'debug/deps'), '-o', tests], work / 'compile.log')
        volume = work / 'input.volume.raw'
        if a.volume:
            if a.image.stat().st_size > 256 * 1024 * 1024: raise ValueError('input exceeds test budget')
            with a.image.open('rb') as src, volume.open('xb') as dst: shutil.copyfileobj(src, dst)
        else:
            raw = a.image
            if a.image.suffix.lower() == '.vhdx':
                raw = work / 'input.disk.raw'
                common.run([a.qemu_img, 'convert', '-f', 'vhdx', '-O', 'raw', a.image, raw], work / 'convert.log')
            common.partition(raw, volume)
        with volume.open('rb') as src:
            if src.read(512)[3:11] != b'NTFS    ': raise ValueError('invalid NTFS fixture')
        env = dict(os.environ, HKOS_NONRESIDENT_FIXTURE=str(volume), RUST_BACKTRACE='0',
                   HKOS_FIXTURE_CREATOR=a.creator, HKOS_NONRESIDENT_OUTPUT=str(work / 'phases'))
        env.pop('HKOS_FULL_NONRESIDENT_SWEEP', None)
        if a.full_cuts: env['HKOS_FULL_NONRESIDENT_SWEEP'] = '1'
        with (work / 'operations.log').open('wb') as log:
            subprocess.run([str(tests), 'nonresident_tests', '--ignored', '--nocapture', '--test-threads=1'],
                           env=env, stdout=log, stderr=log, check=True)
        summary.update(operations='passed', interruption_mode='exhaustive' if a.full_cuts else 'sampled')
        for phase in ['created', 'extended', 'deleted']:
            disk = work / (phase + '.disk.raw'); wrap(work / 'phases' / (phase + '.volume.raw'), disk)
            manifest = work / 'phases' / (phase + '.manifest.json')
            if a.linux_tools:
                interoperability.check(disk, manifest, work / (phase + '-linux'))
            if a.vhdx:
                common.run([a.qemu_img, 'convert', '-f', 'raw', '-O', 'vhdx', disk, work / (phase + '.vhdx')], work / (phase + '-convert.log'))
        summary['linux'] = 'passed' if a.linux_tools else 'not-run'
    finally:
        summary['original_unchanged'] = common.digest(a.image) == before
        (work / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
        if not summary['original_unchanged']: raise RuntimeError('original changed')
    print(json.dumps(summary, indent=2))


if __name__ == '__main__': main()