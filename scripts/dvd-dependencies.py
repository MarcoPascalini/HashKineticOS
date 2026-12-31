"""Inventory ELF providers and unresolved transitive names without running DVD code."""
import json, sys, zipfile, runpy
from pathlib import Path
from collections import defaultdict
root=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(root/'scripts'))
audit=runpy.run_path(str(root/'scripts/audit-dvd.py'))
providers=defaultdict(list)
def scan(source,stream):
    with audit['deb_payload'](stream) as tar:
        for member in tar:
            if not member.isfile() or '.so' not in Path(member.name).name:continue
            reader=tar.extractfile(member)
            prefix=reader.read(64)
            if not prefix.startswith(b'\x7fELF'):continue
            info=audit['elf'](prefix+reader.read())
            if not info:continue
            soname,needed,_=info
            for name in {soname,Path(member.name).name}-{None}:
                providers[name].append((source,member.name,needed))

def main():
    staged=Path(sys.argv[1]) if len(sys.argv)>1 else None
    full=len(sys.argv)>2 and sys.argv[2]=='--all-staged'
    if full:
        inventory={}
        for disc in ['GAMES','WIN_APPS','CHROMIUM','MEDIAAPP','OPENOFF']:
            inventory[disc]=audit['inventory'](staged/(disc+'.ZIP'))
            print(disc,len(inventory[disc]),'entries',flush=True)
        (root/'build/dvd-full-inventory.json').write_text(json.dumps(inventory,indent=2),encoding='utf8')
    else:
        inventory=json.loads((root/'build/dvd-audit.json').read_text(encoding='utf8'))
    if not staged:
        seen=set()
        for disc,packages in inventory.items():
            with zipfile.ZipFile(root/'dvd'/(disc+'.ZIP')) as archive:
                for package in packages:
                    if package.endswith('.deb'):
                        with archive.open(package) as f:scan(disc+'/'+package,f)
                        seen.add(package)
        for deb in sorted((root/'build/real-app-fixtures/debian').glob('*.deb')):
            if deb.name not in seen:
                with deb.open('rb') as f:scan('cache/'+deb.name,f)
    rows=[]
    for disc,packages in inventory.items():
        if staged:
            providers.clear()
            with zipfile.ZipFile(staged/(disc+'.ZIP')) as archive:
                for package in archive.namelist():
                    if package.endswith('.deb'):
                        with archive.open(package) as f:scan(disc+'/'+package,f)
        for package,meta in packages.items():
            for app in meta['executables']:
                row=dict(archive=disc,package=package,path=app)
                rows.append(row)
                needs=meta.get('needed',{}).get(app)
                if needs is None:
                    row['kind']='PE' if app.lower().endswith('.exe') else 'script'
                    continue
                work=list(needs)
                visited=set()
                missing=[]
                sources=set()
                ambiguous=[]
                while work:
                    name=work.pop()
                    if name in visited:continue
                    visited.add(name)
                    choices=providers.get(name)
                    if not choices:
                        missing.append(name)
                        continue
                    if len(choices)>1:ambiguous.append(name)
                    source,path,deps=choices[0]
                    sources.add(source)
                    work.extend(deps)
                row.update(kind='ELF',missing=sorted(missing),providers=sorted(sources),multiple_matches=sorted(ambiguous))
    (root/'build'/('dvd-full-dependencies.json' if full else 'dvd-staged-dependencies.json' if staged else 'dvd-dependencies.json')).write_text(json.dumps(rows,indent=2),encoding='utf8')
    print(len(rows),'targets,',sum('missing' in r for r in rows),'ELF,',sum(bool(r.get('missing')) for r in rows),'with unresolved names')
if __name__=='__main__':main()
