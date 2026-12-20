"""Sign a driver archive locally with an existing Ed25519 PEM key."""
import argparse
from pathlib import Path
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
import re,getpass
a=argparse.ArgumentParser()
a.add_argument("key",type=Path)
a.add_argument("image",type=Path)
a.add_argument("version",type=int)
a.add_argument("output",type=Path)
args=a.parse_args()
pem=args.key.read_bytes()
secret=getpass.getpass("PEM password: ").encode() if b'ENCRYPTED' in pem else None
key=serialization.load_pem_private_key(pem,password=secret)
if not isinstance(key,Ed25519PrivateKey):a.error("Ed25519 key required")
if not re.fullmatch(r'[a-z0-9_-]{1,48}\.(sys|ko)',args.image.name) or not 0<args.version<2**64:a.error("invalid image name or serial")
data=f'HKDRV1 {args.image.name} {args.version}\n'.encode()+args.image.read_bytes()
if len(data)+64>16<<20:a.error("archive exceeds 16 MiB")
with args.output.open('xb') as f:f.write(data+key.sign(data))
print("HKOS_DRIVER_PUBLIC_KEY="+key.public_key().public_bytes(serialization.Encoding.Raw,serialization.PublicFormat.Raw).hex())

