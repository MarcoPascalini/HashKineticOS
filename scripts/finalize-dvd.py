"""Finalize HKOS mkiso output, keeping the EFI extent last for El Torito."""
import hashlib
import pathlib
import struct
import sys
import tempfile

BLOCK = 2048
LIMIT = 4_700_000_000


def both(n):
    return struct.pack("<I", n) + struct.pack(">I", n)


def digest(stream, length, output=None):
    h = hashlib.sha256()
    while length:
        chunk = stream.read(min(length, 1024 * 1024))
        if not chunk:
            raise ValueError("truncated extent")
        if output:
            output.write(chunk)
        h.update(chunk)
        length -= len(chunk)
    return h.digest()


def finalize(path, directory):
    import re
    archives = {}
    if directory:
        for item in sorted(directory.iterdir()):
            name = item.name.upper()
            if (item.is_symlink() or not item.is_file() or not item.name.isascii()
                    or not re.fullmatch(r"[A-Z0-9_]{1,8}\.ZIP", name) or name in archives):
                raise ValueError("use unique 8.3 ZIP file names in the DVD data directory")
            size = item.stat().st_size
            if not 0 < size <= 0xffffffff:
                raise ValueError("empty or oversized ZIP, split into smaller archives")
            archives[name] = (item, size)
    with path.open("rb") as src, tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
        temp = pathlib.Path(out.name)
        try:
            head = bytearray(src.read(25 * BLOCK))
            def u32(i):
                return struct.unpack_from("<I", head, i)[0]
            pvd, root, cat = 16*BLOCK, 21*BLOCK, 24*BLOCK
            size = path.stat().st_size
            if (head[pvd+1:pvd+6] != b"CD001" or u32(pvd+158) != 21
                    or u32(17*BLOCK+71) != 24 or u32(pvd+80)*BLOCK != size):
                raise ValueError("unexpected mkiso layout")
            entries = {}
            pos = root
            while head[pos]:
                n = head[pos+32]
                entries[bytes(head[pos+33:pos+33+n])] = pos
                pos += head[pos]
            bios = u32(entries[b"BIOSBOOT.IMG;1"]+2)
            e = entries[b"EFIBOOT.IMG;1"]
            efi = u32(e+2)
            if (u32(cat+40) != bios or u32(cat+104) != efi or
                    head[cat+65] != 0xef or efi*BLOCK + u32(e+10) != size):
                raise ValueError("expected BIOS and final UEFI image")
            src.seek(bios*BLOCK)
            boot = bytearray(src.read(512))
            offset = boot.index(b"HKCDLBA!\0\0\0\0") + 8
            struct.pack_into("<I", boot, offset, bios)
            struct.pack_into("<H", head, cat+38, 68)
            next_block = efi
            expected = []
            for name, (_, length) in archives.items():
                label = (name+";1").encode("ascii")
                width = (34 + len(label)) & ~1
                if pos+width >= root+BLOCK:
                    raise ValueError("too many DVD archives; combine smaller ZIPs")
                record = bytearray(width)
                record[:33] = head[e:e+33]
                record[0] = width
                record[2:10] = both(next_block)
                record[10:18] = both(length)
                record[32] = len(label)
                record[33:33+len(label)] = label
                head[pos:pos+width] = record
                pos += width
                next_block += (length+BLOCK-1)//BLOCK
            total = size + (next_block-efi)*BLOCK
            if total > LIMIT:
                raise ValueError("ISO exceeds single-layer DVD capacity")
            head[e+2:e+10] = both(next_block)
            struct.pack_into("<I", head, cat+104, next_block)
            head[pvd+80:pvd+88] = both(total//BLOCK)
            out.write(head)
            def transfer(stream, length):
                expected.append((out.tell(), length, digest(stream, length, out)))
            src.seek(len(head))
            transfer(src, bios*BLOCK-len(head))
            out.write(boot)
            src.seek(512, 1)
            transfer(src, efi*BLOCK-src.tell())
            for item, length in archives.values():
                with item.open("rb") as data:
                    transfer(data, length)
                    if data.read(1):
                        raise ValueError("archive changed while copying")
                out.write(bytes(-length % BLOCK))
            transfer(src, size-efi*BLOCK)
            out.close()
            src.close()
            with temp.open("rb") as check:
                if temp.stat().st_size != total or check.read(len(head)) != head:
                    raise ValueError("DVD layout verification failed")
                check.seek(bios*BLOCK)
                if check.read(512) != boot:
                    raise ValueError("optical loader verification failed")
                for start, length, sha in expected:
                    check.seek(start)
                    if digest(check, length) != sha:
                        raise ValueError("DVD content mismatch")
            temp.replace(path)
        finally:
            out.close()
            temp.unlink(missing_ok=True)
    with path.open("rb") as iso:
        sha = digest(iso, total).hex()
    path.with_suffix(".iso.sha256").write_text(f"{sha}  {path.name}\n", encoding="ascii")
    print(f"DVD verified: {total} bytes, {LIMIT-total} free, {len(archives)} offline archives")


if __name__ == "__main__":
    finalize(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]) if len(sys.argv)>2 else None)
