"""Builds dist/ViceLights-<version>.zip. `scripts/vice-lights.luau` at the top is the same file as in
`game/`: mod managers that only know VISE's layout find it there."""
import hashlib
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
from vice_lights import __version__  # noqa: E402

FILES = ["README.md", "CHANGELOG.md", "LICENSE", "requirements.txt", "install.cmd", "install.sh", "Vice Lights.cmd",
         "docs/README_DE.md", "game/vice-lights.luau"]


PYTHON = "python-3.13.17-embed-amd64.zip"   # from https://www.python.org/downloads/release/python-31317/
PYTHON_SHA256 = "9e35319bffedab8b36ad44d8f377cb4f1733bcec257a0b6d04d94f01486ddb38"


def write(out, python=None):
    files = [ROOT / f for f in FILES] + sorted(p for p in (ROOT / "vice_lights").rglob("*")
                                               if p.is_file() and "__pycache__" not in p.parts)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for path in files:
            z.write(path, "ViceLights/" + path.relative_to(ROOT).as_posix())
        z.write(ROOT / "game" / "vice-lights.luau", "ViceLights/scripts/vice-lights.luau")
        if python:
            with zipfile.ZipFile(python) as source:
                for name in source.namelist():
                    data = source.read(name)
                    if name.endswith("._pth"):  # where this Python looks for code: the mod's folder and its packages
                        data = data.replace(b"\n.\r\n", b"\n.\r\n..\r\nLib\\site-packages\r\n").replace(b"\n.\n", b"\n.\n..\nLib/site-packages\n")
                    z.writestr("ViceLights/python/" + name, data)
            import cuesdk  # Corsair's package, MIT: copied from this machine with its licence
            package = Path(cuesdk.__file__).parent
            for path in sorted(package.rglob("*")):
                if path.is_file() and "__pycache__" not in path.parts and path.suffix != ".dylib":
                    z.write(path, "ViceLights/python/Lib/site-packages/cuesdk/" + path.relative_to(package).as_posix())
            licence = next(package.parent.glob("cuesdk-*.dist-info/LICENSE"))
            z.write(licence, "ViceLights/python/Lib/site-packages/cuesdk/LICENSE")
    print(out.name, out.stat().st_size, "bytes")


def main():
    """`package.py` builds the small zip; `package.py <folder with the Python zip>` also the one with Python."""
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    write(dist / f"ViceLights-{__version__}.zip")
    if len(sys.argv) > 1:
        python = Path(sys.argv[1]) / PYTHON
        if hashlib.sha256(python.read_bytes()).hexdigest() != PYTHON_SHA256:
            sys.exit(f"{python} is not the file this script was written for.")
        write(dist / f"ViceLights-{__version__}-windows-with-python.zip", python)


if __name__ == "__main__":
    main()
