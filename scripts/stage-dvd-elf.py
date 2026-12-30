import json,sys,runpy,zipfile,shutil,re
from pathlib import Path
from collections import defaultdict
sys.path.insert(0,'scripts')
audit=runpy.run_path('scripts/audit-dvd.py')
from gui_deps import elf
src=Path('build/real-app-fixtures')
missing='--unresolved' in sys.argv
dest=Path('build/dvd-pending-esp' if missing else 'build/dvd-elf-esp')
dest.mkdir(exist_ok=True)
if missing:
    # Keep the FAT root small and bound contiguous allocations on the live disk.
    for directory in ['apps','libs']:
        folder=dest/directory
        if folder.exists():shutil.rmtree(folder)
        folder.mkdir()
shutil.copyfile(src/'busybox',dest/'busybox')
rows=[x for x in json.load(open('build/dvd-dependencies.json')) if (bool(x.get('missing')) if missing else x.get('missing')==[] and x['archive']!='GAMES')]
sources=defaultdict(set)
for i,r in enumerate(rows):
    for pkg in [r['archive']+'/'+r['package']]+r['providers']:sources[pkg].add(i)
libs={}
for source,targets in sources.items():
    disc,pkg=source.split('/',1)
    if not re.fullmatch('[A-Z]+|cache', disc) or Path(pkg).name != pkg or not pkg.endswith('.deb'):raise ValueError(source)
    if disc=='cache':
        stream=(src/'debian'/pkg).open('rb')
    else:
        z=zipfile.ZipFile('dvd/'+disc+'.ZIP')
        stream=z.open(pkg)
    with stream,audit['deb_payload'](stream) as tar:
        for m in tar:
            if not m.isfile():continue
            base=Path(m.name).name
            if base in ('.','..') or not re.fullmatch('[a-zA-Z0-9._+-]+',base):continue
            selected=[i for i in targets if m.name==rows[i]['path'] and pkg==rows[i]['package']]
            if selected:
                data=tar.extractfile(m).read()
                for i in selected:
                    folder=(dest/'apps' if missing else dest)/str(i)
                    folder.mkdir(exist_ok=True)
                    (folder/base).write_bytes(data)
            elif '.so' in base:
                reader=tar.extractfile(m)
                prefix=reader.read(64)
                if prefix[:4]!=b'\x7fELF':continue
                data=prefix+reader.read()
                info=elf(data)
                if not info:continue
                soname,needs,_=info
                for name in {base,soname}-{None}:
                    if not re.fullmatch('[a-zA-Z0-9._+-]+',name) or name in ('.','..'):continue
                    libs.setdefault(name,(source,data,needs))
    if disc!='cache':z.close()
lines=['cd /mnt/disk0p1 || exit 1','export LC_ALL=C DISPLAY=:0 LD_LIBRARY_PATH=/mnt/disk0p1']
if missing: lines[1]+='/libs'
used=set()
large=[]
for i,r in enumerate(rows):
    app=('apps/' if missing else '')+str(i)+'/'+Path(r['path']).name
    _,needed,interp=elf((dest/app).read_bytes())
    todo=needed+[Path(interp).name]
    while todo:
        key=todo.pop()
        if key in used:continue
        if missing and key not in libs:continue
        source,data,needs=libs[key]
        ((dest/'libs' if missing else dest)/key).write_bytes(data)
        used.add(key)
        todo.extend(needs)
    arg='--help' if 'crash' in app or 'pagein' in app or 'vlc-wrapper' in app or 'gnome-open' in app else '--version'
    if app.endswith('uri-encode'):arg="'Hello HKOS'"
    if app.endswith('python.bin'):arg='-V'
    loader='./libs/ld-linux-x86-64.so.2' if missing else './ld-linux-x86-64.so.2'
    target='./'+app
    commands=lines
    if missing and (dest/app).stat().st_size>64<<20:
        commands=large
        path=dest/app
        expected=path.stat().st_size
        with path.open('rb') as stream:
            n=0
            while block:=stream.read(8<<20):
                (path.parent/f'part{n:06d}').write_bytes(block)
                n+=1
        path.unlink()
        target=f'/tmp/dvd-probe-{i}'
        commands.append(f'./busybox cat apps/{i}/part* >{target} || exit 1')
        commands.append(f'[ "$(./busybox wc -c <{target})" -eq {expected} ] || exit 1')
    commands.extend([f'echo PROBE_{i}',f'./busybox timeout -s KILL 12 {loader} {target} {arg} </dev/null','rc=$?', 'echo', f'echo RESULT_{i}=$rc'])
lines.extend(large)
lines.append('./busybox sleep 14')
(dest/'run.sh').write_bytes(('\n'.join(lines)+'\n').encode())
print(len(rows),len(used))
