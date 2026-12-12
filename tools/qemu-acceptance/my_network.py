# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""M1-B3: drive the My Network window and the clock rows in Settings with the keyboard (QMP),
then check from the terminal that the fixed IPv4/IPv6/DNS settings are live.
Usage: python3 my_network.py <qemu> <ovmf>  (writes /tmp/q/net-*.ppm and /tmp/q/serial-net.log)"""
import socket, json, time, subprocess, os, sys, shutil, threading, http.server, socketserver
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
QEMU, OVMF = sys.argv[1], sys.argv[2]
esp = '/tmp/q/esp-net'; os.makedirs(esp + '/EFI/BOOT', exist_ok=True)
shutil.copy(ROOT + '/target/x86_64-unknown-uefi/debug/hkos-boot.efi', esp + '/EFI/BOOT/BOOTX64.EFI')
shutil.copy(ROOT + '/kernel/target/x86_64-unknown-none/debug/hkos-kernel', esp + '/HKOSKERNEL')
shutil.copy(ROOT + '/build/initramfs.tar', esp + '/INITRAMFS')
LOG = '/tmp/q/serial-net.log'; sock = '/tmp/q/qmp-net.sock'; ser_sock = '/tmp/q/ser-net.sock'
for p in (sock, ser_sock, LOG):
    try: os.unlink(p)
    except OSError: pass
class V6(socketserver.TCPServer): address_family = socket.AF_INET6; allow_reuse_address = True
srv = V6(('::1', 8087), http.server.SimpleHTTPRequestHandler); threading.Thread(target=srv.serve_forever, daemon=True).start()
q = subprocess.Popen([QEMU, '-machine', 'q35', '-cpu', 'max', '-m', '1024M', '-smp', '2', '-bios', OVMF, '-drive', 'format=raw,file=fat:rw:' + esp, '-no-reboot',
    '-nic', 'user,model=e1000', '-display', 'none', '-chardev', 'socket,id=s0,path=%s,server=on,wait=off,logfile=%s' % (ser_sock, LOG), '-serial', 'chardev:s0', '-qmp', 'unix:%s,server,nowait' % sock])
time.sleep(2)
s = socket.socket(socket.AF_UNIX); s.connect(sock); f = s.makefile('rw')
def cmd(c, **a):
    f.write(json.dumps({'execute': c, 'arguments': a}) + '\n'); f.flush()
    while True:
        r = json.loads(f.readline())
        if 'return' in r or 'error' in r: return r
f.readline(); cmd('qmp_capabilities')
def key(*k): cmd('send-key', keys=[{'type': 'qcode', 'data': x} for x in k]); time.sleep(0.25)
def shot(n): cmd('screendump', filename='/tmp/q/net-%s.ppm' % n); time.sleep(0.7)
def log(): return open(LOG, errors='ignore').read()
def wait_for(t, limit=90):
    for _ in range(limit * 2):
        if t in log(): return True
        time.sleep(0.5)
    return False
KEYS = {' ': 'spc', '/': 'slash', '.': 'dot', '-': 'minus', ',': 'comma'}
def typ(t):
    for ch in t:
        if ch == ':': key('shift', 'semicolon')
        else: key(KEYS.get(ch, ch))
ss = socket.socket(socket.AF_UNIX); ss.connect(ser_sock)
threading.Thread(target=lambda: [ss.recv(65536) for _ in iter(int, 1)], daemon=True).start()
def ser(t, wait=4): ss.sendall((t + '\r').encode()); time.sleep(wait)
ok = {}
ok['desktop'] = wait_for('HKOS_DESKTOP_READY'); time.sleep(3); key('ret')
ok['login'] = wait_for('HKOS_LOGIN_OK'); wait_for('HKOS_IPV6_SLAAC', 30); time.sleep(3)
# Start > search "network" > Enter opens My Network.
key('meta_l'); time.sleep(1); typ('network'); key('ret'); time.sleep(2); shot('1-open')
key('spc'); key('down'); typ('10.0.2.50/24'); key('down'); typ('10.0.2.2'); key('down'); typ('10.0.2.3, 1.1.1.1')
key('down'); key('spc'); key('down'); typ('fec0::50/64'); key('down'); typ('fe80::2'); key('down'); typ('fec0::3')
shot('2-filled'); key('down'); key('ret'); time.sleep(3); shot('3-saved')
ok['applied'] = wait_for('HKOS_NETCFG_APPLIED ipv4=fixed ipv6=fixed dns4=2 dns6=1', 10)
ok['static4'] = 'HKOS_IPV4_STATIC ip=10.0.2.50/24 gateway=10.0.2.2' in log()
ok['static6'] = 'HKOS_IPV6_STATIC addr=fec0::50/64 gw=fe80::2' in log()
# Bad input is refused with a message and nothing applied.
key('up'); key('up'); key('up'); key('up'); key('up'); key('up'); key('up'); key('backspace'); typ('1.5'); key('down'); key('down'); key('down'); key('down'); key('down'); key('down'); key('down'); key('ret'); time.sleep(1); shot('4-refused')
ok['refused_not_applied'] = log().count('HKOS_NETCFG_APPLIED ipv4=fixed') == 1
key('esc'); time.sleep(0.5)
ser('ipconfig /all'); ser('ping -n 2 10.0.2.2', 6); ser('ping -c 2 fec0::2', 6); ser('nslookup example.com', 6); ser('curl -6 http://[fec0::2]:8087/', 6)
L = log()
ok['ipconfig_fixed'] = 'IPv4 Address. . . . . . . . . . . : 10.0.2.50' in L and 'fec0::50/64 (fixed)' in L and '1.1.1.1' in L
ok['ping4'] = 'Received = 2' in L; ok['ping6'] = '2 packets transmitted, 2 received' in L
ok['dns'] = 'Address: ' in L.split('nslookup example.com')[-1][:400]
ok['http6_fixed'] = 'plain HTTP (not encrypted) via fec0::2' in L
# Settings > clock rows: local hardware clock + UTC+02:00.
key('meta_l'); time.sleep(1); typ('settings'); key('ret'); time.sleep(2)
for _ in range(9): key('down')
key('spc'); key('down')
for _ in range(8): key('right')
time.sleep(1); shot('5-clock')
ok['clock'] = 'HKOS_CLOCK_SAVED ok=true rtc=local offset=120' in log()
q.kill(); srv.shutdown()
for k, v in ok.items(): print(('PASS ' if v else 'FAIL ') + k)
sys.exit(0 if all(ok.values()) else 1)
