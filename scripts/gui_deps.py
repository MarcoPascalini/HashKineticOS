"""Resolve x86-64 ELF dependencies from Debian fixtures without executing them."""
import io, struct, sys, tarfile
from pathlib import Path

def elf(data):
    if data[:6] != b'\x7fELF\x02\x01' or data[18:20]!=b'>\0':
        return None
    def unpack(fmt, offset):
        return struct.unpack_from('<'+fmt, data, offset)
    ph, = unpack('Q',32)
    step,count=unpack('HH',54)
    loads, dynamic, interp=[], [], None
    for i in range(count):
        kind,_,offset,address,_,size=unpack('IIQQQQ',ph+i*step)
        if offset+size>len(data): raise ValueError('truncated segment')
        if kind==1: loads.append((address,offset,size))
        if kind==2:
            for j in range(offset,offset+size,16):
                tag,val=unpack('QQ',j)
                if not tag:break
                dynamic.append((tag,val))
        if kind==3: interp=data[offset:offset+size].rstrip(b'\0').decode()
    tags=dict(dynamic)
    if 5 not in tags:return None,[],interp
    start=next(o+tags[5]-a for a,o,n in loads if a<=tags[5]<a+n)
    table=data[start:start+tags[10]]
    def string(i):return table[i:table.index(0,i)].decode()
    return string(tags[14]) if 14 in tags else None,[string(v) for t,v in dynamic if t==1],interp

def archives(root, resources=None, programs=None):
    for deb in sorted(root.glob('*.deb')):
        pkg=deb.name.split('_')[0]
        if pkg not in ('x11-apps','featherpad','galculator','zlib1g') and not pkg.startswith('lib'):continue
        if pkg.startswith('libreoffice'):continue
        with deb.open('rb') as f:
            if f.read(8)!=b'!<arch>\n':raise ValueError(deb)
            while hdr:=f.read(60):
                size=int(hdr[48:58])
                if hdr.startswith(b'data.tar'):
                    with tarfile.open(fileobj=io.BytesIO(f.read(size)),mode='r:*') as tf:
                        for m in tf:
                            path=m.name.removeprefix('./')
                            if resources is not None and m.isfile() and path.startswith('usr/share/'+pkg+'/') and pkg in resources:
                                if any(v in ('','.','..') or ':' in v or chr(92) in v for v in path.split('/')):
                                    raise ValueError(path)
                                resources[pkg][path]=('file',tf.extractfile(m).read())
                                continue
                            if not m.isfile() or not path.startswith(('usr/bin/','lib/','usr/lib/','lib64/')):continue
                            if any(v in ('','.','..') or ':' in v or '\\' in v for v in path.split('/')):raise ValueError(path)
                            if path not in (programs or APPS) and '.so' not in path:continue
                            data=tf.extractfile(m).read()
                            info=elf(data)
                            if info:yield path,data,info
                    break
                f.seek(size+size%2,1)

APPS=('usr/bin/xeyes','usr/bin/galculator','usr/bin/featherpad')
def resolve(root, apps=APPS):
    files={}
    libs={}
    resources={Path(app).name:{} for app in apps}
    for path,b,(soname,needs,interp) in archives(Path(root),resources,apps):
        files[path]=(b,needs,interp)
        parent,base=path.rsplit('/',1)
        if parent in ('usr/lib/x86_64-linux-gnu','lib/x86_64-linux-gnu','lib64','lib','usr/lib'):
            for key in (base,soname):
                if key:libs[key]=path
    result={}
    failed=False
    for app in apps:
        result.update(resources[Path(app).name])
        todo=[(app,app)]
        if app.endswith('featherpad'):
            todo.append(('usr/lib/x86_64-linux-gnu/qt5/plugins/platforms/libqxcb.so',app))
        visited=set()
        missing=set()
        while todo:
            name,caller=todo.pop()
            if name in visited:continue
            visited.add(name)
            path=libs.get(name.split('/')[-1],name)
            if path not in files:
                missing.add(name+' via '+caller)
                continue
            data,needs,interp=files[path]
            dest=name.lstrip('/') if '/' in name else path.rsplit('/',1)[0]+'/'+name
            if any(c in ('','.','..') or ':' in c or '\\' in c for c in dest.split('/')):raise ValueError(dest)
            result[dest]=('file',data)
            todo.extend((dep,name) for dep in needs)
            if interp:todo.append((interp,name))
        print(app, 'resolved',len(visited)-len(missing),'missing',sorted(missing),flush=True)
        failed |= bool(missing)
    if failed:raise SystemExit('Incomplete GUI dependencies')
    return result
if __name__=='__main__':
    apps=['usr/bin/'+name for name in sys.argv[2:]] or APPS
    if not set(apps).issubset(APPS):raise ValueError('unknown GUI app')
    resolve(sys.argv[1],apps)
