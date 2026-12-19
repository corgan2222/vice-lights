"""The settings file. One JSON file in the user's own settings folder; nothing else is stored anywhere."""
import copy
import json
import os
import sys
import threading
from pathlib import Path

ROLES = ("sky", "left", "right", "floor")

DEFAULTS = {
    "language": "auto",
    "port": 0,                      # the port of the settings page; 0 until one was found
    "game_folders": [],             # folders with VISE the user added by hand
    "ha": {"url": "", "client_id": "", "refresh_token": "", "token": ""},
    "lights": [],                   # the Home Assistant lights the user chose; no other is ever touched or listed
    "roles": {role: [] for role in ROLES},      # those lights by their place in the room
    "positions": [],                # [light, x, y] where the user put it in the picture of the room, 0.0 to 1.0
    "devices": {
        "icue": True,
        "openrgb": True,
        "dualsense": True,          # the lights of a PS5 controller
        "openrgb_host": "127.0.0.1",
        "openrgb_port": 6742,
        "skip": [],                 # devices to leave alone, by a part of their name
        "ambient": False,           # PC lights show the room's colours too, not only the alerts
    },
    "effects": {
        "enabled": True,
        "calm": False,              # no flashes: for people who are sensitive to flashing light
        "room_brightness": 100,     # percent
        "police": True,
        "police_seconds": 0.5,      # seconds between red and blue in the room; never under 0.4
        "low_health": True,
        "low_health_percent": 30,
        "hit": True,
        "escaped": True,
        "dead": True,
        "cash": True,
        "sky": True,                # time of day on the ceiling
        "neon": True,               # pink and cyan at night
        "radio": True,              # every station has its own colours
        "speed": True,              # the floor is the speedometer
        "top_speed": 200,           # km/h at which the speedometer is red
        "water": True,
        "focus": True,
        "fire": True,
        "rain": True,
        "lightning": True,
        "interior": True,
        "sound": True,              # music turns the lights into an equalizer
        "sound_pc": True,           # ... on the PC's lights and the controller
        "sound_room": True,         # ... on the lights of the room
        "sound_radio": True,        # ... while the radio plays in a vehicle
        "sound_indoors": True,      # ... indoors, where music with a steady bass plays (a club)
        "ambilight": False,         # the lights show what is on the screen
        "ambilight_pc": True,       # ... on the PC's lights and the controller
        "ambilight_room": True,     # ... on the lights of the room
        "ambilight_screen": 0,      # which screen: 0 is the main one, the others count from left to right
    },
}


def home():
    """The folder of the settings file. VICE_LIGHTS_HOME moves it, for tests and portable copies."""
    chosen = os.environ.get("VICE_LIGHTS_HOME")
    if chosen:
        return Path(chosen)
    if sys.platform == "win32":
        return Path(os.environ.get("APPDATA") or Path.home() / "AppData" / "Roaming") / "ViceLights"
    return Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "vice-lights"


def merged(base, changes):
    """`base` with `changes` laid over it. Keys that `base` does not know are dropped, except in open lists."""
    out = copy.deepcopy(base)
    for key, value in (changes or {}).items():
        if key not in base:
            continue
        if isinstance(base[key], dict) and isinstance(value, dict):
            out[key] = merged(base[key], value)
        elif isinstance(value, type(base[key])) or (isinstance(base[key], float) and isinstance(value, int)):
            out[key] = value
    return out


class Config:
    """The settings, shared by the lights and the settings page. Reads are plain dictionary reads."""

    def __init__(self, folder=None):
        self.folder = Path(folder) if folder else home()
        self.path = self.folder / "config.json"
        self.lock = threading.Lock()
        try:
            saved = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            saved = {}
        self.data = merged(DEFAULTS, saved)
        if not self.data["lights"]:  # settings from before lights were chosen: the placed ones are the chosen ones
            self.data["lights"] = sorted({light for role in ROLES for light in self.data["roles"][role]})

    def __getitem__(self, key):
        return self.data[key]

    def update(self, changes):
        with self.lock:
            data = merged(self.data, changes)
            fx = data["effects"]
            fx["police_seconds"] = max(0.4, min(2.0, float(fx["police_seconds"])))  # seizure risk below 0.4
            fx["room_brightness"] = max(10, min(100, int(fx["room_brightness"])))
            fx["low_health_percent"] = max(5, min(90, int(fx["low_health_percent"])))
            fx["top_speed"] = max(60, min(400, int(fx["top_speed"])))
            fx["ambilight_screen"] = max(0, min(15, int(fx["ambilight_screen"])))
            data["lights"] = sorted({e for e in data["lights"] if isinstance(e, str) and e.startswith("light.")})
            for role in ROLES:
                data["roles"][role] = [e for e in data["roles"][role] if e in data["lights"]]
            data["positions"] = [[p[0], max(0.0, min(1.0, float(p[1]))), max(0.0, min(1.0, float(p[2])))]
                                 for p in data["positions"] if isinstance(p, list) and len(p) == 3 and p[0] in data["lights"]
                                 and all(isinstance(v, (int, float)) for v in p[1:])]
            self.data = data
            self.folder.mkdir(parents=True, exist_ok=True)
            temporary = self.path.with_suffix(".tmp")
            temporary.write_text(json.dumps(data, indent=2), encoding="utf-8")
            if sys.platform != "win32":
                temporary.chmod(0o600)  # it holds the Home Assistant sign-in
            os.replace(temporary, self.path)
