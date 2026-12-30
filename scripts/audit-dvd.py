"""Audit DVD payload integrity and enumerate executable targets without running them."""
import io, json, zipfile, tarfile
from pathlib import Path
from gui_deps import elf

def deb_payload(stream):
    if stream.read(8)!=b'!<arch>\n':
        raise ValueError('bad ar header')
    while header:=stream.read(60):
        size=int(header[48:58])
        if header.startswith(b'data.tar'):
            return tarfile.open(fileobj=stream,mode='r|*')
        stream.read(size+(size&1))
    raise ValueError('no data.tar')

def inventory(path):
    report={}
    with zipfile.ZipFile(path) as z:
        bad=z.testzip()
        if bad: raise ValueError(bad)
        for n in z.namelist():
            row=report[n]={'bytes':z.getinfo(n).file_size,'executables':[]}
            if n.lower().endswith('.exe'):
                with z.open(n) as f:
                    if f.read(2)!=b'MZ': raise ValueError(n)
                row['executables'].append(n)
            elif n.lower().endswith('.zip'):
                with zipfile.ZipFile(io.BytesIO(z.read(n))) as inner:
                    bad=inner.testzip()
                    if bad: raise ValueError(bad)
                    row['executables']=[p for p in inner.namelist() if p.lower().endswith('.exe')]
            elif n.endswith('.deb'):
                with z.open(n) as f, deb_payload(f) as tar:
                    for m in tar:
                        if not m.isfile() or not (m.mode & 0o111): continue
                        reader=tar.extractfile(m)
                        prefix=reader.read(64)
                        if prefix.startswith(b'#!'):
                            row['executables'].append(m.name)
                        elif prefix.startswith(b'\x7fELF') and '.so' not in Path(m.name).name:
                            meta=elf(prefix+reader.read())
                            if meta and meta[2]:
                                row['executables'].append(m.name)
                                row.setdefault('needed',{})[m.name]=meta[1]
    return report

if __name__=='__main__':
    root=Path(__file__).resolve().parents[1]
    result={}
    for name in ['GAMES','WIN_APPS','CHROMIUM','MEDIAAPP','OPENOFF']:
        result[name]=inventory(root/'dvd'/(name+'.ZIP'))
        print(name,len(result[name]),sum(len(r['executables']) for r in result[name].values()))
    (root/'build'/'dvd-audit.json').write_text(json.dumps(result,indent=2),encoding='utf8')

