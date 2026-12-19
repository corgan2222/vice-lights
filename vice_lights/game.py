"""The game's side: where VISE is installed, the script that goes there, and the values it publishes."""
import json
import math
import os
import re
import shutil
import sys
from collections import namedtuple
from pathlib import Path

SCRIPT = "vice-lights.luau"
SOURCE = Path(__file__).resolve().parent.parent / "game" / SCRIPT
FORMER = ("keyboard-rgb.luau", "room-lights.luau")  # what this mod was before; both would ask the game twice
STALE_SECONDS = 4.0     # no update for this long means the game is closed or loading

Game = namedtuple("Game", "paused wanted health max_health hour minute rain vehicle speed siren radio swim under "
                          "fire focus interior cash")
RECORD = re.compile(r"VL1\|(\d+)\|((?:-?\d+\|){%d})END" % len(Game._fields))
NO_GAME = Game(0, 0, -1, -1, 12, 0, 0, 0, -1, 0, 0, 0, 0, 0, 0, 0, -1)


def parse(text):
    """(seq, Game), or None if the text holds no complete record."""
    m = RECORD.search(text)
    if not m:
        return None
    game = Game(*map(int, m[2].rstrip("|").split("|")))
    return int(m[1]), game._replace(wanted=max(0, min(6, game.wanted)))


def vise_folder(path):
    """The folder VISE is installed in, given it or its parent, else None. larp keeps it in `bin`."""
    for folder in (path, path / "bin"):
        if (folder / "vise_core.dll").is_file() or (folder / "libvise_core.so").is_file():
            return folder
    return None


def runner_name(folder):
    names = {p.name.lower() for p in folder.iterdir() if p.is_file()} if folder.is_dir() else set()
    for name, label in (("vodka.exe", "VODKA"), ("vodka", "VODKA"), ("larp.exe", "larp"), ("larp", "larp")):
        if name in names:
            return label
    return "GTA VI"


def candidates(extra=()):
    """Places a runner may be in. Only looked at, never searched deeply."""
    places = [Path(p) for p in extra]
    local = os.environ.get("LOCALAPPDATA")
    roaming = os.environ.get("APPDATA")
    if local:
        local = Path(local)
        places += [local / "VODKA", local / "CNF-Larp-Community", local / "larp"]
        sources = local / "AmericasLauncher" / "sources"
        try:
            places += [p / "target" / "release" for p in sources.iterdir()]
        except OSError:
            pass
    if roaming:  # VODKA's own launcher knows where the runner is
        try:
            saved = json.loads((Path(roaming) / "app.skuza.vodka" / "launcher-config.json").read_text(encoding="utf-8"))
            exe = saved.get("paths", {}).get("larpExe")
            if exe:
                places.append(Path(exe).parent)
        except (OSError, ValueError, AttributeError):
            pass
    if sys.platform == "win32":
        try:
            import winreg
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\VODKA") as key:
                places.append(Path(winreg.QueryValueEx(key, "InstallDir")[0]))
        except OSError:
            pass
    else:
        places += [Path.home() / ".local" / "share" / name for name in ("PengVIn", "vodka", "larp")]
    here = Path(__file__).resolve().parent.parent
    places += [here.parent, here.parent.parent]  # the mod unpacked next to, or inside, the game folder
    return places


def find(extra=()):
    """Every install of VISE: [{folder, name, installed, former}]."""
    found, seen = [], set()
    for place in candidates(extra):
        try:
            folder = vise_folder(place)
        except OSError:
            folder = None
        if not folder or str(folder).lower() in seen:
            continue
        seen.add(str(folder).lower())
        scripts = folder / "scripts"
        found.append({
            "folder": str(folder),
            "name": runner_name(folder),
            "installed": (scripts / SCRIPT).is_file(),
            "current": same_file(scripts / SCRIPT, SOURCE),
            "former": [n for n in FORMER if (scripts / n).is_file()],
        })
    return found


def same_file(a, b):
    try:
        return a.read_bytes() == b.read_bytes()
    except OSError:
        return False


def install(folder):
    """Put the script into this install of VISE. The scripts this mod replaces are kept in a backup folder."""
    folder = vise_folder(Path(folder))
    if not folder:
        raise ValueError("VISE is not installed there (no vise_core.dll).")
    scripts = folder / "scripts"
    scripts.mkdir(exist_ok=True)
    backup = scripts / ".vice-lights-backup"
    for name in FORMER:
        if (scripts / name).is_file():
            backup.mkdir(exist_ok=True)
            shutil.move(str(scripts / name), str(backup / name))
    shutil.copyfile(SOURCE, scripts / SCRIPT)
    return str(scripts / SCRIPT)


def uninstall(folder):
    folder = vise_folder(Path(folder))
    if folder:
        (folder / "scripts" / SCRIPT).unlink(missing_ok=True)
        (folder / "scripts" / ".data" / "vice-lights.json").unlink(missing_ok=True)


class Reader:
    """Follows the newest record of every install; a record left over from an earlier session is ignored."""

    def __init__(self, folders):
        self.paths = [Path(f) / "scripts" / ".data" / "vice-lights.json" for f in folders]
        self.seqs = {path: self._seq(path) for path in self.paths}
        self.game = NO_GAME
        self.updated = -math.inf
        self.source = None

    @staticmethod
    def _read(path):
        try:
            return parse(path.read_text(encoding="utf-8", errors="replace"))
        except OSError:  # not created yet, or being replaced right now
            return None

    def _seq(self, path):
        record = self._read(path)
        return record[0] if record else None

    def poll(self, now):
        """(Game, alive). While the game loads, the last values stay but `alive` is False."""
        for path in self.paths:
            record = self._read(path)
            if record and record[0] != self.seqs[path]:
                self.seqs[path], self.game = record
                self.updated, self.source = now, path
        return self.game, now - self.updated < STALE_SECONDS
