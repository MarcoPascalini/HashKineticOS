"""Build a verified offline package subset from one staged Debian DVD ZIP."""
import argparse
import hashlib
from pathlib import Path
import runpy
import tempfile
import zipfile


def subset(source, target, packages):
    if source.resolve() == target.resolve():
        raise ValueError("Choose a separate output archive")
    dvd = runpy.run_path(str(Path(__file__).with_name("stage-dvd-dependencies.py")))
    selected = dvd["resolve"](packages)
    with zipfile.ZipFile(source) as archive, tempfile.TemporaryDirectory(dir=target.parent) as tmp:
        output = Path(tmp) / "packages.zip"
        names = archive.namelist()
        if len(set(names)) != len(names):
            raise ValueError("Duplicate archive entry")
        with zipfile.ZipFile(output, "w") as out:
            for package in selected:
                record = dvd["index"][package]
                name = Path(record["Filename"]).name
                info = archive.getinfo(name)
                if info.file_size != int(record["Size"]):
                    raise ValueError("Unexpected size for " + name)
                data = archive.read(info)
                if hashlib.sha256(data).hexdigest() != record["SHA256"]:
                    raise ValueError("Package hash mismatch for " + name)
                out.writestr(name, data)
        output.replace(target)
    return len(selected)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("target", type=Path)
    parser.add_argument("packages", nargs="+")
    args = parser.parse_args()
    print(subset(args.source, args.target, args.packages), "packages verified")
