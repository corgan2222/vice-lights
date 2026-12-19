"""The loop that follows the game and feeds the PC's lights and the room."""
import math
import os
import sys
import threading
import time
from pathlib import Path

from . import audio, devices, effects, game, ha, screen

ROOT = Path(__file__).resolve().parent.parent


class Engine(threading.Thread):
    def __init__(self, config, pc_lights=True):
        super().__init__(daemon=True)
        self.config = config
        self.account = ha.Account(config)
        self.room = ha.Room(self.account, config, config.folder / "room-active")
        self.alerts, self.director = effects.Alerts(), effects.Director()
        self.listener = audio.Listener()
        self.watcher = screen.Watcher()
        self.trial = None  # ("sound" or "screen", until when): tried from the settings page, without the game
        self.lock = threading.Lock()
        self.rig, self.usb, self.scanning = None, None, False
        self.pc_lights = pc_lights
        self.runners, self.reader = [], game.Reader([])
        self.tour_from = None
        self.swatches = []
        self.alive_at = -math.inf
        self.status = {"alive": False, "effect": "waiting", "title": "", "paused": False, "game": None}
        self.stopping = threading.Event()
        self.look_for_game()

    # -- asked for by the settings page ---------------------------------------------------------

    def look_for_game(self):
        self.runners = game.find(self.config["game_folders"])
        folders = [r["folder"] for r in self.runners if r["installed"]]
        if folders != [str(p.parents[2]) for p in self.reader.paths]:
            self.reader = game.Reader(folders)

    def scan(self, usb=True):
        """Connect to the PC's lights again, in the background: iCUE alone takes seconds when it is closed."""
        if self.scanning:
            return
        self.scanning = True

        def work():
            try:
                rig = devices.Rig(self.config["devices"]) if self.pc_lights else None
                with self.lock:
                    old, self.rig = self.rig, rig
                if old:
                    old.close()
                if usb or self.usb is None:
                    self.usb = devices.usb_devices()
            finally:
                self.scanning = False

        threading.Thread(target=work, daemon=True).start()

    def devices(self):
        report = devices.report(self.rig, self.usb or [])
        report["scanning"] = self.scanning or self.usb is None
        return report

    def start_tour(self):
        self.trial = None
        self.alerts, self.director = effects.Alerts(), effects.Director()
        self.tour_from = time.monotonic()

    def try_out(self, kind):
        """A minute of the equalizer or the ambilight with what this PC plays and shows right now."""
        self.tour_from = None
        self.alerts, self.director = effects.Alerts(), effects.Director()
        self.trial = (kind, time.monotonic() + 60) if kind in ("sound", "screen") else None
        if not self.trial:
            self.alive_at = -math.inf

    def stop_tour(self):
        self.tour_from = None
        self.alive_at = -math.inf  # nothing to hold on to: the room gets its light back at once

    # -- the loop -----------------------------------------------------------------------------------

    def frame(self, now):
        fx = self.config["effects"]
        title = ""
        played = effects.tour_state(now - self.tour_from) if self.tour_from is not None else None
        music = False
        if self.trial and (now > self.trial[1] or played):
            self.try_out(None)
        trial = self.trial[0] if self.trial else None
        if played:
            title, state, music = played
            alive = True
        elif trial == "sound":  # as if the radio played in a car at night
            fx = {**fx, "enabled": True, "sound": True, "sound_pc": True, "sound_room": True, "sound_radio": True}
            state, alive = effects.NOON._replace(hour=23, vehicle=1, radio=305), True
        elif trial == "screen":
            fx = {**fx, "enabled": True, "sound": False, "ambilight": True, "ambilight_pc": True, "ambilight_room": True}
            state, alive = effects.NOON, True
        else:
            if self.tour_from is not None:
                self.stop_tour()
                self.alerts = effects.Alerts()  # the tour's last scene is not the game's
            state, alive = self.reader.poll(now)
        on = fx["enabled"] and not state.paused
        if alive:
            self.alive_at = now
        name = self.alerts.update(state, now, fx) if alive else "waiting"
        # The sound is only listened to while it can matter: radio on in a vehicle, or indoors.
        hear = alive and on and not played and effects.sound_wanted(state, fx)
        self.listener.calm = fx["calm"]
        self.listener.wanted.set() if hear else self.listener.wanted.clear()
        levels = audio.synthetic(now) if music else self.listener.levels if hear else None
        dancing = alive and on and effects.sound_on(state, fx, levels, now)
        if dancing and name == "normal":
            name = "music"
        watch = alive and on and not played and fx["ambilight"] and not dancing
        self.watcher.screen = fx["ambilight_screen"]
        self.watcher.wanted.set() if watch else self.watcher.wanted.clear()
        seen = self.watcher.grid if watch else None
        looks = self.director.look(self.alerts, state, now, fx, levels, seen) if alive and on else {}
        if alive and on:
            self.room.want = looks
        elif not on or now - self.alive_at > ha.HOLD_SECONDS:
            self.room.want = None  # switched off, or the game is closed: the room gets its own light back
        with self.lock:
            rig = self.rig
            if rig and rig.leds:
                if alive and on:
                    base = (effects.pc_sound(levels, rig.leds, state, now) if dancing and fx["sound_pc"] else
                            effects.pc_screen(seen, rig.leds) if seen and fx["ambilight_pc"] else
                            effects.pc_base(looks, rig.leds) if self.config["devices"]["ambient"] else None)
                    colors = self.alerts.pc(now, rig.leds, fx, base)
                else:
                    colors = [effects.CLEAR] * len(rig.leds)
                if colors != self.shown:
                    rig.show(colors)
                    self.shown = colors
                    self.swatches = rig.swatches(colors)
        self.status = {"alive": alive, "effect": name if on else "off", "title": title, "paused": bool(state.paused),
                       "game": state._asdict() if alive else None, "room": self.room.status,
                       "sound": self.listener.problem, "screen": self.watcher.problem, "trial": trial,
                       # what the lights show right now, for the pictures on the settings page
                       "looks": {place: [*look.color, round(look.level)] for place, look in looks.items()},
                       "pc": self.swatches if alive and on else [],
                       "bands": [round(b, 2) for b in levels.bands] if dancing else None}
        return alive

    def run(self):
        self.shown = None
        self.room.start()
        self.listener.start()
        self.watcher.start()
        self.scan()
        looked = plugged = time.monotonic()
        while not self.stopping.is_set():
            now = time.monotonic()
            alive = self.frame(now)
            if now - plugged > 5:  # a controller may have been plugged in, or switched off
                plugged = now
                with self.lock:
                    if self.rig and self.rig.refresh():
                        self.shown = None
            if not alive and now - looked > 30:  # a runner or VISE may have been installed meanwhile
                looked = now
                self.look_for_game()
            self.stopping.wait(1 / effects.FPS if alive else 0.25)

    def close(self):
        self.stopping.set()
        self.join(3)
        self.listener.close()
        self.watcher.close()
        self.room.close()
        with self.lock:
            if self.rig:
                self.rig.close()


# -- start with the computer -------------------------------------------------------------------------

def autostart_file():
    chosen = os.environ.get("VICE_LIGHTS_AUTOSTART")  # tests
    if sys.platform == "win32":
        folder = Path(chosen) if chosen else Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Startup"
        return folder / "Vice Lights.cmd"
    folder = Path(chosen) if chosen else Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "autostart"
    return folder / "vice-lights.desktop"


def windowless_python():
    exe = Path(sys.executable)
    quiet = exe.with_name("pythonw.exe")
    return quiet if sys.platform == "win32" and quiet.is_file() else exe


def set_autostart(on):
    path = autostart_file()
    if not on:
        path.unlink(missing_ok=True)
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    if sys.platform == "win32":
        path.write_text(f'@echo off\r\ncd /d "{ROOT}"\r\nstart "" "{windowless_python()}" -m vice_lights --quiet\r\n',
                        encoding="utf-8")
    else:
        path.write_text("[Desktop Entry]\nType=Application\nName=Vice Lights\n"
                        f'Exec=sh -c \'cd "{ROOT}" && exec "{sys.executable}" -m vice_lights --quiet\'\n', encoding="utf-8")
