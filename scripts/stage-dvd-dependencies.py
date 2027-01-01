"""Add checked Debian dependencies to staged HKOS media without changing the source ZIPs.

bookworm-dvd.json pins the Bookworm amd64/all package records and the extra
runtime modules requested by the desktop applications. SHA256 covers each
.deb, including existing copies. This is a build-time lock, not a signed APT
repository. The guest still checks installed versions and conflicts.
"""
import concurrent.futures
import hashlib
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile
import time
import urllib.request
import zipfile

root = Path(__file__).resolve().parents[1]
cache = root / 'build/real-app-fixtures/debian'
lock = json.loads(Path(__file__).with_name('bookworm-dvd.json').read_text(encoding='utf8'))
index = lock['packages']

def provider_index(packages):
    providers={}
    for pkg, row in packages.items():
        for alias in row.get('Provides','').split(','):
            if not alias.strip():continue
            name=alias.strip().split()[0].split(':')[0]
            providers.setdefault(name,[]).append((pkg,'=' in alias))
    return providers

def resolve(names):
    providers=provider_index(index)
    result=set()
    todo=list(names)
    while todo:
        pkg=todo.pop()
        if pkg in result:continue
        row=index[pkg]
        result.add(pkg)
        for key in ('Pre-Depends','Depends'):
            for clause in row.get(key,'').split(','):
                if not clause.strip():continue
                alternatives=[a.strip() for a in clause.split('|')]
                # Prefer real packages. A versioned dependency needs a versioned
                # provider. The guest checks the actual relation before unpacking.
                direct=[a.split()[0].split(':')[0] for a in alternatives]
                chosen=next((n for n in direct if n in index),None)
                if chosen is None:
                    chosen=next((p for n,a in zip(direct,alternatives)
                                 for p,versioned in providers.get(n,[])
                                 if versioned or '(' not in a),None)
                if chosen is None:
                    raise ValueError(f'{pkg}: no locked provider for {clause.strip()}')
                todo.append(chosen)
    return sorted(result)
def guest_catalog():
    """Index the same closures used by stage() for seek-based guest installs."""
    # Allow direct installation of any dependency on the media. Only
    # advertise packages actually reached by a staged application.
    roots = resolve(pkg for group in lock['roots'].values() for pkg in group)
    plans = {pkg: set(resolve([pkg])) for pkg in roots}
    rows = []
    for name in sorted(set().union(*plans.values())):
        row = index[name]
        owners = [pkg for pkg in roots if name in plans[pkg]]
        rows.append(' '.join([Path(row['Filename']).name, row['SHA256'], *owners]))
    return ('\n'.join(rows) + '\n').encode('ascii')


catalog_file = root / 'user' / 'dvd-packages.txt'


def fetch(pkg):
    row=index[pkg]
    path=row['Filename']
    if not re.fullmatch(r'pool/main/[a-zA-Z0-9+._~/\-]+\.deb',path) or '..' in path.split('/'):raise ValueError(path)
    target=cache/Path(path).name
    def valid(p):
        return p.exists() and p.stat().st_size==int(row['Size']) and hashlib.sha256(p.read_bytes()).hexdigest()==row['SHA256']
    if valid(target):return target.name
    for attempt in range(2):
        try:
            with urllib.request.urlopen('https://deb.debian.org/debian/'+path,timeout=30) as resp:
                data=resp.read(int(row['Size'])+1)
            if len(data)!=int(row['Size']) or hashlib.sha256(data).hexdigest()!=row['SHA256']:raise ValueError('checksum mismatch')
            with tempfile.TemporaryDirectory(dir=cache) as folder:
                tmp = Path(folder)/target.name
                tmp.write_bytes(data)
                tmp.replace(target)
            print('verified',pkg,flush=True)
            return target.name
        except Exception as e:
            if attempt:print('FAILED',pkg,str(e),flush=True)
            else:time.sleep(1)

def stage(folder):
    if catalog_file.read_bytes().replace(b'\r\n', b'\n') != guest_catalog():
        raise ValueError('Stale guest DVD index. Run scripts/stage-dvd-dependencies.py --catalog')
    cache.mkdir(parents=True, exist_ok=True)
    if folder.resolve() == (root/'dvd').resolve():
        raise ValueError('Use the ISO staging directory, not the source DVD directory')
    for disc, names in lock['roots'].items():
        target = folder / (disc+'.ZIP')
        packages = resolve(names)
        with zipfile.ZipFile(target) as archive:
            existing = set(archive.namelist())
            if len(existing) != len(archive.namelist()):
                raise ValueError(f'{disc}: duplicate ZIP entries')
            for entry in existing:
                package = entry.partition('_')[0]
                if (entry.endswith('.deb') and package in packages and
                        entry != Path(index[package]['Filename']).name):
                    raise ValueError(f'{disc}: update dependency lock for {entry}')
            missing = []
            for name in packages:
                record = index[name]
                leaf = Path(record['Filename']).name
                if leaf not in existing:
                    missing.append(name)
                elif hashlib.sha256(archive.read(leaf)).hexdigest() != record['SHA256']:
                    raise ValueError('Unexpected package contents: '+leaf)
        if not missing:
            continue
        with concurrent.futures.ThreadPoolExecutor(5) as pool:
            files = list(pool.map(fetch,missing))
        if not all(files):
            raise RuntimeError('Missing dependencies for '+disc+': '+', '.join(n for n,f in zip(missing,files) if not f))
        with tempfile.TemporaryDirectory(dir=folder) as temp:
            path = Path(temp)/target.name
            shutil.copyfile(target,path)
            with zipfile.ZipFile(path,'a',zipfile.ZIP_STORED) as archive:
                for leaf in files:
                    archive.write(cache/leaf,leaf)
            with zipfile.ZipFile(path) as archive:
                for name, leaf in zip(missing, files):
                    if hashlib.sha256(archive.read(leaf)).hexdigest() != index[name]['SHA256']:
                        raise ValueError('Package changed during staging: '+leaf)
                bad=archive.testzip()
                if bad:raise ValueError('Failed ZIP verification: '+bad)
            path.replace(target)
        print(disc,len(files),'dependencies added')

if __name__=='__main__':
    if sys.argv[1] == '--catalog':
        catalog_file.write_bytes(guest_catalog())
    else:
        stage(Path(sys.argv[1]))
