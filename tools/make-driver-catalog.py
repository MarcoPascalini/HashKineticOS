"""Build the signed index for one HKOS free-driver repository."""
import argparse
import getpass
import hashlib
from pathlib import Path
import re
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


def build(repo, policy, key, v2=False, serial=1, expires_unix=0, revokes=()):
    rows = {}
    for number, line in enumerate(policy.read_text(encoding="utf-8-sig").splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        fields = line.split()
        if len(fields) != 3 or fields[2] != "free":
            raise ValueError(f"line {number} requires a device, archive and explicit free declaration")
        device, archive, _ = fields
        if not re.fullmatch(r"(?:pci(:[0-9a-f]{4}){3}(?::[0-9a-f]{4}){0,2}|usb(:[0-9a-f]{4}){3})", device) or device in rows:
            raise ValueError(f"invalid or ambiguous device on line {number}")
        if not re.fullmatch(r"[a-z0-9_-]{1,60}\.hkd", archive):
            raise ValueError(f"invalid archive filename on line {number}")
        path = repo / archive
        if path.is_symlink() or not 64 < path.stat().st_size <= 16 << 20:
            raise ValueError("invalid archive")
        data = path.read_bytes()
        key.public_key().verify(data[-64:], data[:-64])
        header = data[:-64].split(b"\n", 1)[0].decode("ascii")
        match = re.fullmatch(r"HKDRV1 ([a-z0-9_-]{1,48}\.(?:sys|ko)) ([1-9][0-9]*)", header)
        if not match or int(match[2]) >= 2**64:
            raise ValueError("invalid package header")
        rows[device] = f"{device} {match[1]} {archive} {hashlib.sha256(data).hexdigest()} free\n"
    if v2:
        if serial <= 0:
            raise ValueError("HKCAT2 serial must be positive")
        rev_lines = []
        for h in revokes:
            h = h.lower()
            if not re.fullmatch(r"[0-9a-f]{64}", h):
                raise ValueError(f"invalid revocation hash: {h}")
            rev_lines.append(f"revoke {h}\n")
        header = f"HKCAT2 x86_64 {serial} {expires_unix}\n"
        body = (header + "".join(rev_lines) + "".join(rows[k] for k in sorted(rows))).encode("ascii")
    else:
        body = ("HKCAT1 x86_64\n" + "".join(rows[k] for k in sorted(rows))).encode("ascii")
    if len(body) + 64 > 512 * 1024:
        raise ValueError("catalog exceeds HKOS limit")
    target = repo / "index.hki"
    with target.open("xb") as out:
        out.write(body + key.sign(body))
    print(f"Signed {len(rows)} hardware mappings in {target}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("key", type=Path)
    cli.add_argument("policy", type=Path)
    cli.add_argument("repo", type=Path)
    cli.add_argument("--v2", action="store_true")
    cli.add_argument("--serial", type=int, default=1)
    cli.add_argument("--expires-days", type=int, default=0)
    cli.add_argument("--expires-unix", type=int, default=0)
    cli.add_argument("--revoke", action="append", default=[])
    opts = cli.parse_args()
    if opts.key.resolve().is_relative_to(opts.repo.resolve()):
        cli.error("keep signing keys outside the published repository")
    pem = opts.key.read_bytes()
    password = getpass.getpass("PEM password: ").encode() if b"ENCRYPTED" in pem else None
    private = serialization.load_pem_private_key(pem, password=password)
    if not isinstance(private, Ed25519PrivateKey):
        cli.error("Ed25519 required")
    exp = opts.expires_unix
    if opts.expires_days > 0 and exp == 0:
        import time
        exp = int(time.time()) + opts.expires_days * 86400
    build(opts.repo, opts.policy, private, v2=opts.v2, serial=opts.serial, expires_unix=exp, revokes=opts.revoke)

