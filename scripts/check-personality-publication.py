"""Static guard for known personality publication sites; not a runtime test."""
from pathlib import Path
import re
root = Path(__file__).resolve().parents[1] / 'kernel/src'
for name, expected in [('linux',4),('windows',1),('windows32',1)]:
    setter = f'set_{name}_personality'
    source = (root / f'{name}.rs').read_text()
    count = len(re.findall(r'\.' + setter + r'\s*\(', source))
    assert count == expected, (name, count, expected)
    process = (root / 'process.rs').read_text()
    body = process.split(f'fn {setter}(',1)[1].split('\n    }',1)[0]
    assert body.index('self.pipeline_closed.lock()') < body.index(f'self.{name}.lock()') < body.index('gate.admission = gate.admission.wrapping_add(1)')
    for path in root.rglob('*.rs'):
        if path.name == 'process.rs':
            continue
        assert not re.search(r'\*\s*\w+\.' + name + r'\.lock\(\)\s*=', path.read_text()), f'direct publication: {path}'
    print(f'PASS {name}: {count} known publication sites and admission update')
print('Static checks only; indirect writes and runtime races are not certified.')
