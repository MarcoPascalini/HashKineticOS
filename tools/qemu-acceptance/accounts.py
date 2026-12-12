# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
import socket, json, time, subprocess, os, sys
ROOT='/dev-server'; esp='/tmp/q/esp'; os.makedirs(esp+'/EFI/BOOT', exist_ok=True)
import shutil
shutil.copy(ROOT+'/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp+'/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT+'/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp+'/HKOSKERNEL')
shutil.copy(ROOT+'/build/initramfs.tar', esp+'/INITRAMFS')
sock='/tmp/q/qmp.sock'
try: os.unlink(sock)
except: pass
ovmf=[p for p in ['/nix/store/wghi5ga0k8662wp61mwvxcggdiz5xd0f-OVMF-202602-fd/FV/OVMF.fd'] if os.path.exists(p)]
ovmf = ovmf[0] if ovmf else subprocess.check_output("ls /nix/store/*OVMF*/FV/OVMF.fd 2>/dev/null | head -1",shell=True).decode().strip()
import sys
PH=sys.argv[1]
q=subprocess.Popen([os.environ.get('HKOS_QEMU','qemu-system-x86_64'),'-machine','q35','-cpu','max','-m','1024M','-smp','2','-bios',ovmf,'-drive','format=raw,file=fat:rw:'+esp,'-no-reboot','-net','none','-drive','format=raw,file=/tmp/q/pd.img,if=none,id=d0','-device','ahci,id=ah','-device','ide-hd,drive=d0,bus=ah.0','-display','none','-chardev','socket,id=s0,path=/tmp/q/ser.sock,server=on,wait=off,logfile=/tmp/q/serial'+PH+'.log','-serial','chardev:s0','-qmp','unix:'+sock+',server,nowait'])
for _ in range(40):
    if os.path.exists(sock): break
    time.sleep(0.5)
s=socket.socket(socket.AF_UNIX); s.connect(sock); f=s.makefile('rw')
def cmd(c,**a):
    f.write(json.dumps({'execute':c,'arguments':a})+'\n'); f.flush()
    while True:
        r=json.loads(f.readline())
        if 'return' in r or 'error' in r: return r
f.readline(); cmd('qmp_capabilities')
def key(*k): cmd('send-key',keys=[{'type':'qcode','data':x} for x in k]); time.sleep(0.4)
def shot(n): cmd('screendump',filename='/tmp/q/%s.ppm'%n); time.sleep(0.5)
def wait_for(t,limit=90):
    for _ in range(limit*2):
        if t in open('/tmp/q/serial'+PH+'.log',errors='ignore').read(): return True
        time.sleep(0.5)
    return False

def typ(t):
    m={' ':'spc','/':'slash','.':'dot','-':'minus'}
    for ch in t: key(m.get(ch,ch))
def mv(dx,dy):
    while abs(dx)>60 or abs(dy)>60:
        sx=max(-60,min(60,dx)); sy=max(-60,min(60,dy)); mv1(sx,sy); dx-=sx; dy-=sy
    mv1(dx,dy)
def mv1(dx,dy):
    cmd('input-send-event',events=[{'type':'rel','data':{'axis':'x','value':dx}},{'type':'rel','data':{'axis':'y','value':dy}}]); time.sleep(0.3)
ss=socket.socket(socket.AF_UNIX); ss.connect('/tmp/q/ser.sock')
import threading
def drain():
    while True:
        try:
            if not ss.recv(65536): break
        except Exception: break
threading.Thread(target=drain,daemon=True).start()
def ser(t): ss.sendall(t.encode()); time.sleep(1)
# M1-B2 multiple accounts. Phase "a": first password, add account anna, sign in as anna.
# Phase "b" (after restart): pick anna with Left/Right and sign in; wrong account password refused.
def count(t): return open('/tmp/q/serial'+PH+'.log',errors='ignore').read().count(t)
print('login shown', wait_for('HKOS_DESKTOP_READY')); time.sleep(5)
if PH=='a':
    typ('kinetic1'); key('ret'); time.sleep(2); typ('kinetic1'); key('ret')
    print('admin signed in', wait_for('HKOS_LOGIN_OK mode=new-password uid=1000'))
    print('session uid 1000 init', wait_for('HKOS_USER_INIT_STARTED',30)); time.sleep(3)
    key('meta_l','l'); time.sleep(3)
    key('f2'); typ('wrongpw1'); key('ret'); time.sleep(3)
    print('wrong admin password refused', count('HKOS_ACCOUNT_ADDED')==0)
    typ('kinetic1'); key('ret'); time.sleep(3); typ('anna'); key('ret'); time.sleep(1)
    typ('annapw1'); key('ret'); time.sleep(1); typ('annapw1'); key('ret')
    print('account added', wait_for('HKOS_ACCOUNT_ADDED name=anna uid=1001',30)); shot('acct_a')
else:
    key('right'); time.sleep(1); typ('kinetic1'); key('ret'); time.sleep(4)
    print('admin password refused for anna', count('HKOS_LOGIN_FAILED')>=1 and count('HKOS_LOGIN_OK')==0)
    typ('annapw1'); key('ret')
    print('anna signed in after restart', wait_for('HKOS_LOGIN_OK mode=password uid=1001',30)); shot('acct_b')
q.kill()
