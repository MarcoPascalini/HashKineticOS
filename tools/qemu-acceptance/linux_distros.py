# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
# Boots the image from linux-distros-setup.sh (Fedora 40 + Alpine 3.20 programs) or linux-setup.sh
# (Debian 12; pass "debian") with QEMU user networking, signs in and runs the D1 checks: other
# distributions, real-time signals, FPU state, job control, symlinks, /proc, shared memory, Unix and
# TCP/UDP sockets, DNS. Host-side TCP and UDP servers stand in for the network peer (10.0.2.2).
import socket, json, time, subprocess, os, sys, shutil, threading, glob
ROOT='/dev-server'; DEB=len(sys.argv) > 1 and sys.argv[1] == 'debian'; W='/tmp/ql' if DEB else '/tmp/qd'
esp=W+'/esp'; shutil.rmtree(esp, ignore_errors=True); os.makedirs(esp+'/EFI/BOOT')
shutil.copy(ROOT+'/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp+'/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT+'/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp+'/HKOSKERNEL')
shutil.copy(ROOT+'/build/initramfs.tar', esp+'/INITRAMFS')
ovmf=sorted(glob.glob('/nix/store/*OVMF*/FV/OVMF.fd'))[0]
qemu=shutil.which('qemu-system-x86_64') or sorted(glob.glob('/nix/store/*qemu-1*/bin/qemu-system-x86_64'))[-1]
for s in ['qmp.sock','ser.sock']:
    try: os.unlink(W+'/'+s)
    except OSError: pass
# Network peer on the host: a one-line HTTP server and a UDP echo service.
tcp=socket.socket(); tcp.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); tcp.bind(('0.0.0.0', 0)); tcp.listen(8); TP=tcp.getsockname()[1]
udp=socket.socket(socket.AF_INET, socket.SOCK_DGRAM); udp.bind(('0.0.0.0', 0)); UP=udp.getsockname()[1]
def tcp_srv():
    while True:
        c,_=tcp.accept(); c.settimeout(5)
        try: c.recv(1024); c.sendall(b'HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\n\r\nhkos-tcp-ok\n')
        except OSError: pass
        c.close()
def udp_srv():
    while True:
        d,a=udp.recvfrom(2048)
        if d == b'hkos-udp-ping': udp.sendto(b'hkos-udp-pong', a)
threading.Thread(target=tcp_srv, daemon=True).start(); threading.Thread(target=udp_srv, daemon=True).start()
udp6=socket.socket(socket.AF_INET6, socket.SOCK_DGRAM); udp6.bind(('::', 0)); U6=udp6.getsockname()[1]
def udp6_srv():
    while True:
        d,a6=udp6.recvfrom(2048)
        if d == b'hkos-udp6-ping': udp6.sendto(b'hkos-udp6-pong', a6)
threading.Thread(target=udp6_srv, daemon=True).start()
fw=socket.socket(); fw.bind(('127.0.0.1', 0)); HF=fw.getsockname()[1]; fw.close() # host port forwarded to the guest's TCP server
LOG=W+'/serial.log'
q=subprocess.Popen([qemu,'-machine','q35','-cpu','max','-m','1024M','-smp','2','-bios',ovmf,'-drive','format=raw,file=fat:rw:'+esp,'-no-reboot','-nic','user,model=e1000,hostfwd=tcp:127.0.0.1:%d-:8080' % HF,'-display','none',
    '-chardev','socket,id=s0,path='+W+'/ser.sock,server=on,wait=off,logfile='+LOG,'-serial','chardev:s0','-qmp','unix:'+W+'/qmp.sock,server,nowait'])
time.sleep(2)
s=socket.socket(socket.AF_UNIX); s.connect(W+'/qmp.sock'); f=s.makefile('rw')
def cmd(c,**a):
    f.write(json.dumps({'execute':c,'arguments':a})+'\n'); f.flush()
    while True:
        r=json.loads(f.readline())
        if 'return' in r or 'error' in r: return r
f.readline(); cmd('qmp_capabilities')
ss=socket.socket(socket.AF_UNIX); ss.connect(W+'/ser.sock')
threading.Thread(target=lambda: [ss.recv(65536) for _ in iter(int,1)], daemon=True).start()
def log(): return open(LOG,errors='ignore').read()
def wait_for(t,limit=90):
    for _ in range(limit*2):
        if t in log(): return True
        time.sleep(0.5)
    return False
ok=True
def check(name, cond):
    global ok; ok &= bool(cond); print(('PASS ' if cond else 'FAIL ')+name, flush=True)
def run(line, marker, limit=60):
    n=log().count(marker); ss.sendall((line+'\n').encode())
    for _ in range(limit*2):
        if log().count(marker)>n: return True
        time.sleep(0.5)
    return False
def probe_lines(prefix): return [l.strip() for l in log().splitlines() if l.startswith(prefix)]
check('desktop ready', wait_for('HKOS_DESKTOP_READY', 150)); time.sleep(3)
cmd('send-key',keys=[{'type':'qcode','data':'ret'}])
check('signed in', wait_for('HKOS_USER_INIT_STARTED', 60)); time.sleep(4)
check('network up (DHCP)', wait_for('HKOS_DHCP_OK', 60))
if not DEB:
    check('Fedora bash 5.2 (glibc 2.39, loader via /lib64 -> usr/lib64)', run('/usr/bin/bash -c "echo fedora-bash-$BASH_VERSION"', 'fedora-bash-5.2'))
    check('Fedora coreutils ls', run('/usr/bin/ls /usr/lib64', 'libc.so.6'))
    check('Fedora uname -a', run('/usr/bin/uname -a', 'Linux hkos 6.1.0-hkos'))
    check('Fedora ln -s / readlink / cat through a link', run('/usr/bin/bash -c "cd /home/user && rm -f osr && ln -s /etc/os-release osr && readlink osr && cat osr"', 'HKOS multi-distro test tree'))
    check('bash background job stopped and continued', run('/usr/bin/bash -c "sleep 2 & kill -STOP $!; sleep 0.3; jobs -l; kill -CONT $!; wait $!; echo JOBS_DONE=$?"', 'JOBS_DONE=0', 30))
    check('bash reads /proc/self/status', run('/usr/bin/bash -c "read l < /proc/self/status; echo PROC_LINE=$l"', 'PROC_LINE=Name:'))
    check('Alpine BusyBox (musl 1.2.5)', run('/opt/alpine/bin/busybox echo alpine-musl-ok', 'alpine-musl-ok'))
    check('BusyBox sh pipeline + /proc listing', run('/opt/alpine/bin/busybox sh -c "ls /proc | /opt/alpine/bin/busybox grep -c cpuinfo; echo BB_DONE"', 'BB_DONE'))
check('D1 base probe', run('/usr/bin/d1check', 'D1 DONE', 90))
for l in probe_lines('D1 ') : check(l[:60], l.endswith('OK') or l == 'D1 DONE')
check('D1 completion probe ran', run('/usr/bin/d1full', 'D1X DONE', 120))
for l in probe_lines('D1X '): check(l[:90], l.endswith('OK') or l == 'D1X DONE')
check('D1 network probe ran', run('/usr/bin/d1net 10.0.2.2 %d %d deb.debian.org' % (TP, UP), 'D1N DONE', 90))
net=probe_lines('D1N ')
for l in net: check(l[:90], l.endswith('OK') or l == 'D1N DONE')
if not DEB:
    check('fixed-address static BusyBox (ET_EXEC at 0x400000) runs', run('/opt/alpine/bin/busybox.static echo static-busybox-at-0x400000', 'static-busybox-at-0x400000\r', 30))
check('D1 part 3 probe ran (links, epoll, eventfd, memfd, ptys, SIGTTIN/SIGTTOU)', run('/usr/bin/d1more local', 'D1M DONE', 120))
for l in probe_lines('D1M '): check(l[:100], l.endswith('OK') or l == 'D1M DONE')
# TCP server: the probe listens on 8080; the host connects through QEMU's port forward twice.
n0=log().count('D1M DONE'); ss.sendall(b'/usr/bin/d1more server 8080\n')
check('TCP server listening', wait_for('LISTENING', 60)); replies=[]
for k in range(2):
    try:
        c=socket.create_connection(('127.0.0.1', HF), timeout=20); c.sendall(b'hello-from-host-%d' % k); time.sleep(0.5); replies.append(c.recv(256)); c.close()
    except OSError as e: replies.append(repr(e).encode())
    time.sleep(0.5)
for k in range(2): check('host got server reply %d: %r' % (k, replies[k]), replies[k].startswith(b'hkos-server-%d:hello-from-host-%d' % (k, k)))
for _ in range(60):
    if log().count('D1M DONE') > n0: break
    time.sleep(0.5)
for l in [x for x in probe_lines('D1M ') if 'tcp server' in x]: check(l[:100], l.endswith('OK') or 'LISTENING' in l)
check('IPv6 address configured (SLAAC)', wait_for('HKOS_IPV6', 30) or 'fec0::' in log())
check('IPv6 UDP probe ran', run('/usr/bin/d1more udp6 fec0::2 %d' % U6, 'D1M DONE', 60))
for l in [x for x in probe_lines('D1M ') if 'udp6' in x]: check(l[:100], l.endswith('OK'))
if not DEB:
    check('Windows PE program ran (kernel32 subset, no Wine)', run('/opt/win/hkwin.exe arg1 "two words"', 'WIN DONE', 60))
    for l in probe_lines('WIN '): check(l[:100], l.endswith('OK') or l.startswith(('WIN hello', 'WIN cmdline', 'WIN utf16', 'WIN pid', 'WIN DONE')))
    check('Windows UTF-16 console output', 'WIN utf16 \u00e9' in log())
    check('Windows program exit code from entry return (7)', 'name=hkwin.exe code=7' in log())
    check('unimplemented Win32 import stops with a clear message', run('/opt/win/hkmsg.exe', 'HKOS_WIN_UNIMPLEMENTED', 30) and 'user32.dll!TrackPopupMenu' in log())
time.sleep(2); L=log()
print('--- unsupported / faults ---'); print('\n'.join(l for l in L.splitlines() if 'UNSUPPORTED' in l or 'FAULT' in l or 'REFUSED' in l or 'bad-' in l)[-3000:])
check('no kernel panic', 'HKOS_PANIC' not in L and 'HKOS_KERNEL_FAULT' not in L)
q.kill(); sys.exit(0 if ok else 1)
