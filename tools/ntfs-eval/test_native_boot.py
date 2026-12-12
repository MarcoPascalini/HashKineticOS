#!/usr/bin/env python3
# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
"""Boot a built HKOS kernel against offline NTFS fixture images; never physical devices."""
import argparse
import hashlib
import json
import pathlib
import subprocess
import tempfile
import time
from run import regular, partition

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('volume', type=pathlib.Path)
    p.add_argument('journal', type=pathlib.Path)
    p.add_argument('output', type=pathlib.Path, help='new evidence directory')
    p.add_argument('--qemu', required=True)
    p.add_argument('--firmware-code', type=pathlib.Path, required=True)
    p.add_argument('--firmware-vars', type=pathlib.Path, required=True)
    p.add_argument('--esp', type=pathlib.Path, required=True)
    p.add_argument('--ntfs-tools-dir', type=pathlib.Path, required=True)
    p.add_argument('--normal-kernel', action='store_true', help='assert no native writes or mutation')
    a = p.parse_args()
    for path in [a.volume, a.journal, a.firmware_code, a.firmware_vars]: regular(path)
    a.output.mkdir(parents=True, exist_ok=False)
    v, j = a.volume.resolve(), a.journal.resolve()
    variables = a.output / 'vars.fd'; variables.write_bytes(a.firmware_vars.read_bytes())
    suffix = '.exe' if __import__('os').name == 'nt' else ''
    ntfscat = str(a.ntfs_tools_dir / ('ntfscat' + suffix))
    ntfsfix = str(a.ntfs_tools_dir / ('ntfsfix' + suffix))
    def hashes(): return [hashlib.sha256(path.read_bytes()).hexdigest() for path in [v,j]]
    initial = hashes(); previous = None
    for step in (['normal'] if a.normal_kernel else ['write', 'reboot']):
        log = a.output / (step + '.serial.log')
        args = [a.qemu, '-machine', 'q35', '-m', '512M', '-smp', '4',
                '-drive', f'if=pflash,format=raw,readonly=on,file={a.firmware_code.resolve()}',
                '-drive', f'if=pflash,format=raw,file={variables.resolve()}',
                '-drive', f'format=raw,file=fat:rw:{a.esp.resolve()}',
                '-drive', f'format=raw,file={v}', '-drive', f'format=raw,file={j}',
                '-no-reboot', '-net', 'none', '-display', 'none', '-serial', f'file:{log.resolve()}']
        with (a.output / (step + '.qemu.log')).open('w') as error:
            process = subprocess.Popen(args, stdout=error, stderr=error)
            try:
                deadline = time.monotonic() + 150
                while time.monotonic() < deadline:
                    text = log.read_text(errors='replace') if log.exists() else ''
                    if 'HKOS_DESKTOP_READY' in text:
                        if not a.normal_kernel and 'HKOS_NATIVE_NTFS_WRITE_OK' not in text:
                            raise RuntimeError('native write refused or missing')
                        break
                    if process.poll() is not None: raise RuntimeError('QEMU exited before desktop')
                    time.sleep(.2)
                else: raise RuntimeError('boot deadline exceeded')
            finally:
                if process.poll() is None: process.terminate(); process.wait(timeout=20)
        current = hashes()
        if a.normal_kernel:
            assert 'HKOS_NATIVE_NTFS_WRITE_OK' not in text and current == initial
        else:
            if step == 'write': assert current[0] != initial[0]
            else: assert current == previous, 'reboot changed completed volume/journal'
            previous = current
        with tempfile.TemporaryDirectory() as tmp:
            image = pathlib.Path(tmp) / 'partition.raw'; partition(v, image)
            expected = b'native NTFS after  write\n'
            assert subprocess.check_output([ntfscat,str(image),'/HKOS-NATIVE.txt']) == expected
            assert subprocess.check_output([ntfscat,str(image),'/untouched.txt']) == b'Do not modify this file.\n'
            check = subprocess.run([ntfsfix,'--no-action',str(image)],capture_output=True,text=True)
            (a.output / (step+'.ntfsfix.log')).write_text(check.stdout+check.stderr)
            assert check.returncode == 0
        print(json.dumps({'step':step,'desktop_ready':True,'native_write':not a.normal_kernel,
                          'ntfscat_readback':True,'untouched_preserved':True,'ntfsfix_exit':0,
                          'volume_sha256':current[0],'journal_sha256':current[1]}))

if __name__ == '__main__': main()