# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Native GUI acceptance against Debian's real HTTPS repository; no demo package state.
# Build user/ release, kernel/ debug, root loader debug first. Artifacts stay in /tmp/hk-programs.
import socket, json, time, subprocess, os, sys, shutil, threading, glob, re
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]; W=Path('/tmp/hk-programs'); ESP=W/'esp'
(ESP/'EFI/BOOT').mkdir(parents=True,exist_ok=True)
for src,dst in [(ROOT/'target/x86_64-unknown-uefi/debug/hkos-boot.efi',ESP/'EFI/BOOT/BOOTX64.EFI'),(ROOT/'kernel/target/x86_64-unknown-none/debug/hkos-kernel',ESP/'HKOSKERNEL'),(ROOT/'build/initramfs.tar',ESP/'INITRAMFS')]: shutil.copy(src,dst)
qemu=shutil.which('qemu-system-x86_64') or sorted(glob.glob('/nix/store/*qemu-*/bin/qemu-system-x86_64'))[-1]
ovmf=sorted(glob.glob('/nix/store/*OVMF*/FV/OVMF.fd'))[0]
for n in ['qmp.sock','ser.sock','serial.log']:
    (W/n).unlink(missing_ok=True)
LOG=W/'serial.log'; ok=True
q=subprocess.Popen([qemu,'-machine','q35','-cpu','max','-m','1024M','-smp','2','-bios',ovmf,'-drive','format=raw,file=fat:rw:'+str(ESP),'-no-reboot','-netdev','user,id=n0','-device','e1000,netdev=n0','-display','none','-chardev','socket,id=s0,path='+str(W/'ser.sock')+',server=on,wait=off,logfile='+str(LOG),'-serial','chardev:s0','-qmp','unix:'+str(W/'qmp.sock')+',server,nowait'])
def log(): return LOG.read_text(errors='ignore') if LOG.exists() else ''
def wait(t,limit=90,n=0):
    end=time.monotonic()+limit
    while time.monotonic()<end:
        if log().count(t)>n: return True
        if q.poll() is not None: return False
        time.sleep(.5)
    return False
def check(name,cond):
    global ok; ok=ok and bool(cond); print(('PASS ' if cond else 'FAIL ')+name,flush=True)
    if not cond: raise RuntimeError(name)
try:
    for _ in range(40):
        if (W/'qmp.sock').exists(): break
        time.sleep(.1)
    s=socket.socket(socket.AF_UNIX); s.connect(str(W/'qmp.sock')); f=s.makefile('rw'); f.readline()
    def cmd(c,**a):
        f.write(json.dumps({'execute':c,'arguments':a})+'\n');f.flush()
        while True:
            r=json.loads(f.readline())
            if 'error' in r: raise RuntimeError(r['error'])
            if 'return' in r: return r['return']
    cmd('qmp_capabilities'); ss=socket.socket(socket.AF_UNIX);ss.connect(str(W/'ser.sock'))
    def drain():
        while ss.recv(65536): pass
    threading.Thread(target=drain,daemon=True).start()
    def key(*keys): cmd('send-key',keys=[{'type':'qcode','data':k} for k in keys]);time.sleep(.35)
    def type_text(t):
        for c in t: key('spc' if c==' ' else c)
    def shot(name):
        cmd('screendump',filename=str(W/(name+'.ppm')));time.sleep(.3)
        from PIL import Image
        Image.open(W/(name+'.ppm')).save(W/(name+'.png'))
    # Relative PS/2 movement, bounded like the existing Windows GUI acceptance.
    def clickat(x,y):
        for _ in range(34):
            cmd('input-send-event',events=[{'type':'rel','data':{'axis':'x','value':-60}},{'type':'rel','data':{'axis':'y','value':-60}}]);time.sleep(.12)
        time.sleep(.3)
        for ax,v in [('x',x),('y',y)]:
            while v>0:
                step=min(v,60);cmd('input-send-event',events=[{'type':'rel','data':{'axis':ax,'value':step}}]);v-=step;time.sleep(.1)
        for down in [True,False]:cmd('input-send-event',events=[{'type':'btn','data':{'button':'left','down':down}}]);time.sleep(.3)
    def gui_result(kind,action,limit=90,code=0):
        marker='HKOS_PROGRAMS_RESULT command='+kind+' code='+str(code);n=log().count(marker);action();return wait(marker,limit,n)
    def run(line,marker,limit=90):
        n=log().count(marker);ss.sendall((line+'\n').encode());return wait(marker,limit,n)
    check('desktop ready',wait('HKOS_DESKTOP_READY',120));time.sleep(3);key('ret');check('live administrator signed in',wait('HKOS_USER_INIT_STARTED',60));time.sleep(3)
    key('meta_l');time.sleep(1);type_text('programs');key('ret');check('Programs opened from Start',wait('HKOS_PROGRAMS_OPEN',30));check('installed catalog loaded',wait('HKOS_PROGRAMS_RESULT command=ui-browse code=0',60));time.sleep(2);shot('01-installed-empty')
    # Initial window is x=140,y=40,w=780,h=640. Client starts at x=142,y=76, h=602.
    check('signed repository list updated in window',gui_result('update',lambda:key('ctrl','u'),1000));time.sleep(2);shot('02-updated')
    check('available catalog browsed',gui_result('ui-browse',lambda:key('ctrl','a'),180));time.sleep(1);shot('03-available')
    key('ctrl','f');type_text('gnu hello');check('hello search loaded',gui_result('ui-browse',lambda:key('ret'),180));time.sleep(1);shot('04-search-hello')
    check('dependency review opened',gui_result('ui-plan',lambda:key('ctrl','r'),180));time.sleep(1);shot('05-install-review')
    n=log().count('HKOS_PROGRAMS_RESULT command=ui-apply');key('ret');time.sleep(2);check('confirmation without script acknowledgement makes no changes',log().count('HKOS_PROGRAMS_RESULT command=ui-apply')==n)
    key('esc');time.sleep(1);shot('06-cancelled');check('cancel makes no changes',log().count('HKOS_PROGRAMS_RESULT command=ui-apply')==n)
    check('fresh review',gui_result('ui-plan',lambda:key('ctrl','r'),180));key('spc')
    check('hello and dependencies installed through window',gui_result('ui-apply',lambda:key('ret'),1200));time.sleep(3);shot('07-installed')
    check('installed Linux program actually runs',run('/usr/bin/hello','Hello, world!',60))
    check('installed view refreshed',gui_result('ui-browse',lambda:key('ctrl','i'),90));key('ctrl','f');type_text('libc6');check('installed library found',gui_result('ui-browse',lambda:key('ret'),90))
    check('required library removal blocked',gui_result('ui-plan',lambda:key('ctrl','r'),90,1));time.sleep(1);shot('08-dependency-block')
    key('ctrl','f');key('backspace');key('backspace');key('backspace');key('backspace');key('backspace');type_text('hello');check('installed hello found',gui_result('ui-browse',lambda:key('ret'),90));time.sleep(1);shot('09-installed-hello')
    check('removal review opened',gui_result('ui-plan',lambda:key('ctrl','r'),90));time.sleep(1);shot('10-remove-review');key('spc')
    check('hello removed through window',gui_result('ui-apply',lambda:key('ret'),180));time.sleep(3);shot('11-removed')
    check('package database confirms removal',run('hk list; echo PROGRAMS_LIST_END','PROGRAMS_LIST_END',90) and 'hello 2.10' not in log().split('hk list; echo PROGRAMS_LIST_END')[-1])
    check('removed executable cannot run',run('/usr/bin/hello; echo PROGRAMS_REMOVED_END','PROGRAMS_REMOVED_END',60) and 'Hello, world!' not in log().split('/usr/bin/hello; echo PROGRAMS_REMOVED_END')[-1])
    check('no kernel panic',not any(t in log() for t in ['HKOS_PANIC','HKOS_KERNEL_FAULT']))
except Exception as e:
    print('ERROR',e,flush=True);ok=False
    try:shot('failure')
    except Exception:pass
finally:q.terminate();q.wait(timeout=10)
print('ALL PASS' if ok else 'SOME FAILED',flush=True);sys.exit(0 if ok else 1)
