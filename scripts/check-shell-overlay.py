"""Static overlay checks only; does not compile or boot HKOS."""
from pathlib import Path
import re
root = Path(__file__).resolve().parents[1]
shell = root / 'user/src/bin/sh.rs'
source = shell.read_text(encoding='utf-8')
paths = re.findall(r'#\[path\s*=\s*"([^"]+)"\]', source)
missing = [p for p in paths if not (shell.parent / p).is_file()]
assert not missing, f'Missing shell modules: {missing}'
assert 'shellselftest' in source
assert 'shellselftest' in (root/'kernel/src/ui/desktop.rs').read_text(encoding='utf-8')
print(f'PASS: {len(paths)} module paths and terminal self-test discovery markers; no runtime certification')
