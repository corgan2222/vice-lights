"""Builds dist/ViceLights-<version>.zip. `scripts/vice-lights.luau` at the top is the same file as in
`game/`: mod managers that only know VISE's layout find it there."""
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
from vice_lights import __version__  # noqa: E402

FILES = ["README.md", "CHANGELOG.md", "LICENSE", "requirements.txt", "install.cmd", "install.sh", "Vice Lights.cmd",
         "docs/README_DE.md", "game/vice-lights.luau"]


def main():
    out = ROOT / "dist" / f"ViceLights-{__version__}.zip"
    out.parent.mkdir(exist_ok=True)
    files = [ROOT / f for f in FILES] + sorted(p for p in (ROOT / "vice_lights").rglob("*")
                                               if p.is_file() and "__pycache__" not in p.parts)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for path in files:
            z.write(path, "ViceLights/" + path.relative_to(ROOT).as_posix())
        z.write(ROOT / "game" / "vice-lights.luau", "ViceLights/scripts/vice-lights.luau")
    print(out, out.stat().st_size, "bytes,", len(files) + 1, "files")


if __name__ == "__main__":
    main()
