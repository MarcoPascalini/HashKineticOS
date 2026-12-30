import json,sys,runpy,zipfile,shutil,re
from pathlib import Path
from collections import defaultdict
sys.path.insert(0,'scripts')
audit=runpy.run_path('scripts/audit-dvd.py')
dest=Path('build/dvd-scripts-esp')
dest.mkdir(exist_ok=True)
if (dest/'tree').exists():shutil.rmtree(dest/'tree')
shutil.copyfile('build/real-app-fixtures/busybox',dest/'busybox')
rows=[x for x in json.load(open('build/dvd-dependencies.json')) if x.get('kind')=='script']
groups=defaultdict(dict)
for i,r in enumerate(rows):
 groups[r['archive'],r['package']][r['path']]=i
lines=['cd /mnt/disk0p1 || exit 1','mkdir -p /tmp/tools','./busybox --install -s /tmp/tools','export PATH=/tmp/tools:$PATH DISPLAY=:0']
lines[1]='./busybox mkdir -p /tmp/tools'
for (disc,pkg),files in groups.items():
 assert re.fullmatch('[A-Z_]+',disc)
 with zipfile.ZipFile('dvd/'+disc+'.ZIP') as z,z.open(pkg) as f,audit['deb_payload'](f) as tar:
  for m in tar:
   if not m.isfile() or m.name not in files:continue
   i=files.pop(m.name)
   data=tar.extractfile(m).read()
   base=Path(m.name).name
   assert re.fullmatch('[a-zA-Z0-9._+-]+',base) and base not in ['.','..']
   relative=Path(m.name)
   assert not relative.anchor and '..' not in relative.parts and all(re.fullmatch('[a-zA-Z0-9._+-]+',part) for part in relative.parts)
   folder=dest/'tree'/relative.parent
   folder.mkdir(exist_ok=True,parents=True)
   (folder/base).write_bytes(data)
   shebang=data.splitlines()[0].decode(errors='replace')
   print(i,base,shebang[:65])
   rows[i]['interpreter']=shebang
   if shebang[2:].strip().split()[0] in ('/bin/sh','/bin/bash','/bin/dash'):
    lines.extend([f'echo PROBE_{i}',f'./busybox timeout -s KILL 8 ./busybox sh /tmp/tree/{relative.as_posix()} --help </dev/null','rc=$?', 'echo', f'echo RESULT_{i}=$rc'])
 assert not files
lines[4:4]=['./busybox cp -R tree /tmp/ || exit 1','./busybox chmod -R 755 /tmp/tree || exit 1','export PATH=/tmp/tree/usr/bin:$PATH']
lines.append('./busybox sleep 10')
(dest/'run.sh').write_bytes(('\n'.join(lines)+'\n').encode())
Path('build/dvd-scripts.json').write_text(json.dumps(rows,indent=2))
