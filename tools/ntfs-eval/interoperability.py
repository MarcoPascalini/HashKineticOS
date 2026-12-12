#!/usr/bin/env python3
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Read-only Linux checks of disposable copies. Never a native-write certificate."""
import argparse
import hashlib
import json
import pathlib
import shutil
import subprocess
from run import regular, digest


def validate_manifest(m):
    if m.get('creator') not in ('HKOS', 'Windows', 'Linux', 'other'):
        raise ValueError('manifest must identify the volume creator')
    if m.get('writer') not in ('HKOS-native', 'HKOS-host-experimental', 'foreign-baseline'):
        raise ValueError('manifest must identify the actual writer')
    files = m.get('files')
    absent = m.get('absent', [])
    if not isinstance(files, dict) or not files or not isinstance(absent, list):
        raise ValueError('files must contain expected SHA256 values; absent must be a list')
    for name in list(files) + absent:
        if not isinstance(name, str) or not name.startswith('/') or any(p in ('.', '..') for p in name.split('/')):
            raise ValueError('file paths must be absolute and canonical')
    for value in files.values():
        if not isinstance(value, str) or len(value) != 64 or any(c not in '0123456789abcdef' for c in value):
            raise ValueError('expected hashes must be lowercase SHA256')
    if set(files) & set(absent):
        raise ValueError('a file cannot be both present and deleted')


def ntfs_range(layout, size):
    table = layout['partitiontable']
    if table.get('unit') != 'sectors' or table.get('sectorsize', 512) != 512:
        raise ValueError('only explicitly qualified 512-byte partition tables are supported')
    parts = table.get('partitions', [])
    ranges = []
    for part in parts:
        start, count = part['start'], part['size']
        if not isinstance(start, int) or not isinstance(count, int) or start < 1 or count < 1 or (start + count) * 512 > size:
            raise ValueError('invalid partition bounds')
        for a, b in ranges:
            if start < b and a < start + count:
                raise ValueError('overlapping partitions')
        ranges.append((start, start + count))
    return ranges


def check(image, manifest, output, tool_dir=None, qemu_img='qemu-img'):
    regular(image); regular(manifest)
    m = json.loads(manifest.read_text()); validate_manifest(m)
    before = digest(image)
    output.mkdir(parents=True, exist_ok=False)
    result = {'creator': m['creator'], 'writer': m['writer'], 'source_sha256': before,
              'linux': 'failed', 'windows_chkdsk': 'not-run', 'native_certification': False}
    def run(tool, args):
        binary = str(tool_dir / tool) if tool_dir else tool
        p = subprocess.run([binary, *map(str, args)], capture_output=True, timeout=180)
        with (output / (tool + '.log')).open('ab') as log:
            log.write(p.stdout); log.write(p.stderr)
        if p.returncode:
            raise RuntimeError(f'{tool} failed with exit {p.returncode}; see retained log')
        return p.stdout
    try:
        copy = output / ('input' + image.suffix)
        with image.open('rb') as src, copy.open('xb') as dst:
            shutil.copyfileobj(src, dst)
        disk = copy
        if image.suffix.lower() in ('.vhdx', '.vhd'):
            disk = output / 'disk.raw'
            subprocess.run([qemu_img, 'convert', '-f', 'vhdx' if image.suffix.lower() == '.vhdx' else 'vpc',
                            '-O', 'raw', str(copy), str(disk)], check=True, timeout=180)
        disk_before = digest(disk)
        run('fdisk', ['--list', disk])
        layout = json.loads(run('sfdisk', ['--json', disk]))
        ranges = ntfs_range(layout, disk.stat().st_size)
        matches = []
        with disk.open('rb') as src:
            for a, b in ranges:
                src.seek(a * 512); boot = src.read(512)
                if boot[3:11] == b'NTFS    ': matches.append((a, b))
        if len(matches) != 1:
            raise ValueError('exactly one NTFS partition is required')
        a, b = matches[0]
        if (b - a) * 512 > 256 * 1024 * 1024:
            raise ValueError('experimental partition exceeds 256 MiB budget')
        volume = output / 'volume.raw'
        with disk.open('rb') as src, volume.open('xb') as dst:
            src.seek(a * 512); remaining = (b - a) * 512
            while remaining:
                chunk = src.read(min(remaining, 1024 * 1024))
                if not chunk: raise ValueError('truncated partition')
                dst.write(chunk); remaining -= len(chunk)
        volume_before = digest(volume)
        run('ntfsfix', ['--no-action', volume])
        for name, expected in m['files'].items():
            contents = run('ntfscat', [volume, name])
            if hashlib.sha256(contents).hexdigest() != expected:
                raise ValueError(f'file hash mismatch: {name}')
        for name in m.get('absent', []):
            parent, leaf = name.rsplit('/', 1)
            listing = run('ntfsls', ['--path', parent or '/', volume]).decode('utf-8', errors='strict').splitlines()
            if leaf in listing: raise ValueError(f'deleted file still exists: {name}')
        if digest(volume) != volume_before or digest(disk) != disk_before:
            raise ValueError('read-only checker changed an image')
        result.update(linux='passed', partition_offset=a * 512, partition_bytes=(b - a) * 512,
                      files_checked=len(m['files']), absent_checked=len(m.get('absent', [])), partitiontable=layout)
    finally:
        result['original_unchanged'] = digest(image) == before
        (output / 'results.json').write_text(json.dumps(result, indent=2) + '\n')
        if not result['original_unchanged']: raise RuntimeError('original image changed')
    return result


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('image', type=pathlib.Path)
    p.add_argument('manifest', type=pathlib.Path)
    p.add_argument('output', type=pathlib.Path, help='new evidence directory')
    p.add_argument('--tool-dir', type=pathlib.Path)
    p.add_argument('--qemu-img', default='qemu-img')
    a = p.parse_args()
    print(json.dumps(check(a.image, a.manifest, a.output, a.tool_dir, a.qemu_img), indent=2))