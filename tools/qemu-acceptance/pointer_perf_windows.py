# Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you.
"""Headless Windows QEMU test: continuous blank-area motion should use cursor-only presents."""
import argparse, os, re, socket, subprocess, threading, time

ap = argparse.ArgumentParser()
ap.add_argument('--qemu', required=True); ap.add_argument('--firmware', required=True); ap.add_argument('--esp', required=True)
ap.add_argument('--accel', choices=['tcg', 'whpx'], default='tcg'); ap.add_argument('--log', required=True)
args = ap.parse_args()
def port():
    s = socket.socket(); s.bind(('127.0.0.1', 0)); n = s.getsockname()[1]; s.close(); return n
serial_port, monitor_port = port(), port()
cmd = [args.qemu, '-machine', 'q35', '-accel', args.accel, '-m', '1024', '-smp', '2',
       '-drive', 'if=pflash,format=raw,readonly=on,file=' + args.firmware,
       '-drive', 'format=raw,file=fat:rw:' + args.esp, '-no-reboot', '-net', 'none', '-display', 'none',
       '-serial', f'tcp:127.0.0.1:{serial_port},server=on,wait=off',
       '-monitor', f'tcp:127.0.0.1:{monitor_port},server=on,wait=off']
p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                     creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
data = bytearray(); lock = threading.Lock(); serial = monitor = None
def connect(n):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if p.poll() is not None: raise RuntimeError('QEMU exited early: ' + p.stderr.read().decode(errors='replace'))
        try: return socket.create_connection(('127.0.0.1', n), timeout=1)
        except OSError: time.sleep(.2)
    raise RuntimeError('QEMU monitor or serial connection timed out')
def text():
    with lock: return bytes(data).decode('ascii', errors='replace')
def receive():
    while True:
        try: b = serial.recv(65536)
        except OSError: return
        if not b: return
        with lock: data.extend(b)
def wait_for(needle, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if needle in text(): return
        if p.poll() is not None: raise RuntimeError('QEMU exited before ' + needle)
        time.sleep(.1)
    raise RuntimeError('Timed out waiting for ' + needle)
def latest_stats():
    rows = re.findall(r'HKOS_GFX_FRAME_STATS full=(\d+) pointer=(\d+) hover=(\d+)', text())
    if not rows: raise RuntimeError('No frame statistics received')
    return tuple(map(int, rows[-1]))
try:
    serial, monitor = connect(serial_port), connect(monitor_port)
    serial.settimeout(None); threading.Thread(target=receive, daemon=True).start()
    wait_for('HKOS_DESKTOP_READY', 120)
    for _ in range(20):
        if 'Kinetic Terminal - HKOS shell' in text(): break
        monitor.sendall(b'sendkey ret\n'); time.sleep(1)
    wait_for('Kinetic Terminal - HKOS shell', 30)
    time.sleep(5); before = latest_stats()
    for _ in range(40): monitor.sendall(b'mouse_move 2 0\n'); time.sleep(.05)
    time.sleep(3); after = latest_stats()
    full, pointer = after[0] - before[0], after[1] - before[1]
    print(f'blank-area motion: {pointer} cursor-only frames, {full} full frames, accelerator={args.accel}')
    if pointer < 10 or full > 5: raise RuntimeError('Cursor motion did not meet the frame-work bounds')
    # Move from the centre into the left-hand desktop icon area; hover changes must still redraw.
    for _ in range(20): monitor.sendall(b'mouse_move -32 -14\n'); time.sleep(.05)
    time.sleep(3); hover = latest_stats()
    if hover[2] <= after[2] or hover[0] <= after[0]: raise RuntimeError('Hover transition did not trigger a full redraw')
    print(f'hover transitions: {hover[2] - after[2]}; full frames after transition: {hover[0] - after[0]}')
    if 'HKOS_PANIC' in text() or 'HKOS_KERNEL_FAULT' in text(): raise RuntimeError('Guest kernel fault')
    print('PASS: pointer frame work')
finally:
    if p.poll() is None: p.terminate()
    try: p.wait(timeout=10)
    except subprocess.TimeoutExpired: p.kill(); p.wait()
    if serial: serial.close()
    if monitor: monitor.close()
    os.makedirs(os.path.dirname(args.log), exist_ok=True)
    with open(args.log, 'wb') as f:
        with lock: f.write(data)
