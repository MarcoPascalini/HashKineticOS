#!/usr/bin/env python3
"""Read-only source inventory; output to stdout, never modify repository files."""
import argparse
import hashlib
import os
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXCLUDED = {'.git', 'target', 'build', 'out', '__pycache__', '.venv', 'node_modules', 'dist'}


def inventory():
    entries = []
    paths = []
    for base, dirs, files in os.walk(ROOT):
        dirs[:] = [d for d in dirs if d not in EXCLUDED and not (Path(base) / d).is_symlink()]
        paths.extend(Path(base) / f for f in files)
    for path in sorted(paths):
        rel = path.relative_to(ROOT)
        if any(part in EXCLUDED for part in rel.parts) or path.is_symlink():
            continue
        if not path.is_file() or path.name.startswith('~$') or path.suffix.lower() in {'.log', '.pyc', '.img', '.iso', '.vhd', '.vhdx', '.qcow2'}:
            continue
        digest = hashlib.sha256()
        with path.open('rb') as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b''):
                digest.update(chunk)
        entries.append({'path': rel.as_posix(), 'sha256': digest.hexdigest()})
    return {'schema': 1, 'files': entries}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--verify', type=Path, help='Compare against an existing manifest')
    args = parser.parse_args()
    current = inventory()
    if args.verify:
        expected = json.loads(args.verify.read_text(encoding='utf-8-sig'))
        if expected != current:
            old = {x['path']: x['sha256'] for x in expected['files']}
            new = {x['path']: x['sha256'] for x in current['files']}
            for name in sorted(old.keys() | new.keys()):
                if old.get(name) != new.get(name):
                    print(('added' if name not in old else 'removed' if name not in new else 'changed') + ': ' + name)
            return 1
        print('Source manifest matches')
    else:
        print(json.dumps(current, indent=2, ensure_ascii=True))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
