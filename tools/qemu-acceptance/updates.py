# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# M1-B4 native updates, end to end on an installed disk (QEMU UEFI, user networking):
# install signed 0.2.0 -> restart -> trial boot -> confirmed; refuse downgrade and tampered signature;
# install signed 0.3.0 that panics -> three failed trial boots (power reset) -> automatic rollback to 0.2.0.
import socket, json, time, subprocess, os, sys, threading, shutil
W='/tmp/qu'; DISK=W+'/disk.img'; LOG=W+'/serial.log'; sock=W+'/qmp.sock'; PORT=int(sys.argv[1])
ovmf=subprocess.check_output("ls /nix/store/*OVMF*/FV/OVMF.fd | head -1",shell=True).decode().strip()
shutil.copy(ovmf, W+'/OVMF.fd')
for f in [sock, W+'/ser.sock', LOG]:
    try: os.unlink(f)
    except FileNotFoundError: pass
q=subprocess.Popen([os.environ.get('HKOS_QEMU','qemu-system-x86_64'),'-machine','q35','-cpu','max','-m','1536M','-smp','2','-bios',W+'/OVMF.fd',
  '-drive','format=raw,file='+DISK+',if=none,id=d0','-device','ahci,id=ah','-device','ide-hd,drive=d0,bus=ah.0',
  '-netdev','user,id=n0','-device','e1000,netdev=n0','-display','none',
  '-chardev','socket,id=s0,path='+W+'/ser.sock,server=on,wait=off,logfile='+LOG,'-serial','chardev:s0','-qmp','unix:'+sock+',server,nowait'])
for _ in range(60):
    if os.path.exists(sock): break
    time.sleep(0.5)
s=socket.socket(socket.AF_UNIX); s.connect(sock); f=s.makefile('rw')
def cmd(c,**a):
    f.write(json.dumps({'execute':c,'arguments':a})+'\n'); f.flush()
    while True:
        r=json.loads(f.readline())
        if 'return' in r or 'error' in r: return r
f.readline(); cmd('qmp_capabilities')
ss=socket.socket(socket.AF_UNIX); ss.connect(W+'/ser.sock')
def drain():
    while True:
        try:
            if not ss.recv(65536): break
        except Exception: break
threading.Thread(target=drain,daemon=True).start()
def log(): return open(LOG,errors='ignore').read()
mark=[0]
def since(): return log()[mark[0]:]
def wait_for(t,limit=120):
    for _ in range(limit*2):
        if t in since(): return True
        time.sleep(0.5)
    return False
def key(*k): cmd('send-key',keys=[{'type':'qcode','data':x} for x in k]); time.sleep(0.35)
def typ(t):
    m={' ':'spc','/':'slash','.':'dot','-':'minus',':':'shift-semicolon'}
    for ch in t:
        if ch in m and m[ch].startswith('shift-'): key('shift',m[ch][6:])
        else: key(m.get(ch,ch))
def ser(t): ss.sendall(t.encode()); time.sleep(1.5)
def boot_and_sign_in(first):
    ok=wait_for('HKOS_DESKTOP_READY',180); time.sleep(4)
    if first: typ('kinetic1'); key('ret'); time.sleep(2)
    typ('kinetic1'); key('ret'); ok&=wait_for('HKOS_LOGIN_OK',60); ok&=wait_for('HKOS_USER_INIT_STARTED',30); time.sleep(3); return ok
def fetch(d):
    ser('mkdir /home/user/Downloads\n')
    for n in ['hkos-update.txt','hkos-update.sig','hkos-update.tar']:
        tag='saved /home/user/Downloads/%s ('%n; before=log().count(tag)
        ser('wget http://10.0.2.2:%d/%s/%s -O /home/user/Downloads/%s\n'%(PORT,d,n,n))
        for _ in range(1200):
            if log().count(tag)>before: break
            time.sleep(0.5)
def updates_key(k):
    key('meta_l'); time.sleep(1); typ('updates'); key('ret'); time.sleep(2); key(k); time.sleep(8)
res={}
print('installed boot slot 0', wait_for('HKOS_SLOT_') or True)
res['signed_in_installed']=boot_and_sign_in(True)
# refused: tampered signature, then downgrade
fetch('bad-sig'); updates_key('i'); res['tampered_refused']='HKOS_UPDATE_REFUSED The update is not signed' in since()
fetch('v020'); key('i'); time.sleep(10); res['staged_020']=wait_for('HKOS_UPDATE_STAGED slot=1 version=0.2.0',60)
mark[0]=len(log()); key('r'); time.sleep(3)
res['trial_boot_1']=wait_for('HKOS_SLOT_BOOT=1 trial left=2 saved',120)
res['confirmed_020']=wait_for('HKOS_UPDATE_CONFIRMED slot=1 version=0.2.0 saved=true',180)
res['signed_in_020']=boot_and_sign_in(False)
fetch('v015'); updates_key('i'); res['downgrade_refused']='HKOS_UPDATE_REFUSED The update is older' in since()
fetch('v030'); key('i'); time.sleep(10); res['staged_030']=wait_for('HKOS_UPDATE_STAGED slot=2 version=0.3.0',60)
mark[0]=len(log()); key('r')
for n in (2,1,0):
    ok=wait_for('HKOS_SLOT_BOOT=2 trial left=%d saved'%n,120) and wait_for('PANIC',120); res['bad_trial_left_%d'%n]=ok
    time.sleep(2); mark[0]=len(log()); cmd('system_reset')
res['rollback_boot_slot_1']=wait_for('HKOS_SLOT_BOOT=1 left=0 saved',120)
res['rollback_reported']=wait_for('HKOS_UPDATE_ROLLED_BACK version=0.3.0 running_slot=1',180)
for k,v in res.items(): print(k, v)
print('ALL_PASS' if all(res.values()) else 'SOME_FAILED')
q.kill()
