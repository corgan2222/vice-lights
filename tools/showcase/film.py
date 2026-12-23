"""Makes the films of docs/media: what the screen shows, what the mod makes of it, and the light of the room.

python film.py <out folder> <film> [frame ...]     with frames: only these, as pictures to look at

Needs the renders of scene.py and game.py in <out folder>, and engine/examples/showcase.rs built.
"""
import json
import math
import subprocess
import sys
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

import sound

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FPS = 20
FONTS = "C:/Windows/Fonts/"
ALL = "pc, ceiling, lamps, floor"
# every effect of the world plays on the PC as well, as the user can choose in the settings
BASE = {f"{e}_at": ALL for e in ("sky", "water", "rain", "lightning", "fire", "focus", "interior", "cash", "hit", "shots")} | {"neon_at": "pc, lamps", "radio_at": "pc, lamps", "speed_at": "pc, floor", "escaped": "false"}


# the pictures in which a shot is fired, as in game.py
FIRED = [6, 20, 34, *range(48, 66, 2)]
CHAIN = "in-game event → PC RGB → room lights"


def scene(clip, seconds, title, line, game, fx=None, skip=0, **more):
    return {"clip": clip, "seconds": seconds, "title": title, "line": line, "game": game, "fx": BASE | (fx or {}), "skip": skip, **more}


NIGHT = {"hour": 23}
SCENES = {
    "sunset": lambda s=3.0, **k: scene("sunset", s, "Ambilight", "your room takes the colours of the screen", {"hour": 19, "minute": 40, "vehicle": True, "speed": 96}, {"ambilight": "true", "sound": "false"}, **k),
    "music": lambda s=3.0, **k: scene("music", s, "Audio", "every light moves to your sound", NIGHT | {"vehicle": True, "speed": 60, "radio": 305}, **k),
    "blast": lambda s=2.0, **k: scene("blast", s, "Explosions", "a flash, then the glow cools down", NIGHT | {"vehicle": True, "speed": 60}, {"sound": "false"}, blast=0.4, **k),
    "shots": lambda s=4.0, **k: scene("shots", s, "Gunfire", "every shot flashes through the room", NIGHT, {"sound": "false"}, shots=[f / FPS for f in FIRED], **k),
    "fire": lambda s=3.0, **k: scene("fire", s, "Fire", "flames on every light when you burn", NIGHT | {"fire": True}, {"sound": "false"}, **k),
    "police": lambda s=3.0, **k: scene("police", s, "Police", "red and blue, faster with every star", NIGHT | {"vehicle": True, "speed": 130, "wanted": 5}, {"sound": "false"}, stars=5, **k),
    "low": lambda s=2.5, **k: scene("low", s, "Low health", "the room beats like your heart", NIGHT | {"health": 18}, {"hit": "false", "sound": "false"}, **k),
    "storm": lambda s=4.0, **k: scene("storm", s, "Storm", "rain on every light, lightning across the room", NIGHT | {"rain": 100, "wind": 15, "vehicle": True, "speed": 70}, {"sound": "false", "neon": "false", "speed": "false"}, **k),
    "water": lambda s=4.0, **k: scene("water", s, "Under water", "slow waves from wall to wall", {"hour": 13, "swim": True, "under": True}, {"sound": "false"}, **k),
}
# the ambilight under water: the whole room turns with the picture
DIVE = lambda s: SCENES["sunset"](s) | {"clip": "water", "game": {"hour": 13}}
HEADER = lambda: [SCENES["sunset"](2.0), DIVE(2.0), SCENES["music"](3.0), SCENES["blast"](2.0), SCENES["police"](2.75), SCENES["low"](2.25)]
SHORT = [("sunset", 4.0), ("music", 4.0), ("police", 4.0), ("blast", 2.2), ("low", 2.75), ("storm", 4.0), ("water", 4.0), ("shots", 4.0), ("fire", 4.0)]
# what happens in the game, for the titles of the GIFs
EVENTS = {"ambilight": ("Ambilight", "the edges of your screen"), "music": ("Audio", "your sound"), "police": ("Police", "wanted level"), "blast": ("Explosions", "explosion nearby"), "low": ("Low health", "health below 30 %"),
          "storm": ("Storm", "rain, wind and lightning"), "water": ("Under water", "swimming and diving"), "shots": ("Gunfire", "every shot"), "fire": ("Fire", "you are burning")}
FILMS = {
    # name: scenes with the camera each is seen with, the part that is shown, whether they have titles
    "header": dict(scenes=lambda: [(s, "desk") for s in HEADER()], crop=(0, 60, 1600, 800), captions=False),
    "pc": dict(scenes=lambda: [(SCENES[n](t), "pc") for n, t in (("music", 3.0), ("police", 2.0), ("water", 2.5), ("storm", 2.5))], captions=True),
    **{f"room-{n}": dict(scenes=lambda n=n, t=t: [(SCENES[n](t), "room")], crop=(0, 0, 1230, 820), captions=False) for n, t in SHORT if n != "sunset"},
    "room-ambilight": dict(scenes=lambda: [(SCENES["sunset"](2.25), "room"), (DIVE(2.25), "room")], crop=(0, 0, 1230, 820), captions=False),
    "tour": dict(scenes=lambda: [
        (SCENES["sunset"](3.0), "desk"), (DIVE(2.0), "room"), (SCENES["music"](2.0), "desk"), (SCENES["music"](2.0, skip=40), "pc"), (SCENES["shots"](4.0), "desk"), (SCENES["blast"](2.2), "room"), (SCENES["fire"](3.0), "desk"), (SCENES["police"](2.0), "desk"),
        (SCENES["police"](2.0, skip=40), "room"), (SCENES["low"](3.0), "desk"), (SCENES["storm"](2.0), "room"), (SCENES["storm"](2.0, skip=40), "pc"), (SCENES["water"](3.0, skip=20), "desk"), (SCENES["music"](4.0) | {"title": "Vice Lights", "line": CHAIN}, "desk")], captions=True, move=True, once=True),
    "stills": dict(scenes=lambda: [(SCENES[n](t), "desk") for n, t in SHORT if n not in ("shots", "fire")], captions=False),
}


# ---- the screen ---------------------------------------------------------------------------------------------
def font(name, size):
    return ImageFont.truetype(FONTS + name, size)


def star(d, x, y, r, fill):
    d.polygon([(x + math.sin(math.pi * k / 5) * (r if k % 2 == 0 else r * 0.44), y - math.cos(math.pi * k / 5) * (r if k % 2 == 0 else r * 0.44)) for k in range(10)], fill=fill)


BOLTS = {}
def bolt(seed, size):
    """Lightning over the city."""
    if seed not in BOLTS:
        r = np.random.default_rng(seed + 11)
        img = Image.new("L", size, 0)
        d = ImageDraw.Draw(img)
        def grow(x, y, wide, steps, lean):
            pts = [(x, y)]
            for k in range(steps):
                x, y = x + r.normal(lean, 13), y + r.uniform(9, 20)
                pts.append((x, y))
                if wide > 2 and r.random() < 0.22:
                    grow(x, y, wide * 0.45, int(steps * 0.45), r.choice([-9, 9]))
            d.line(pts, fill=255, width=max(1, round(wide)), joint="curve")
        grow(size[0] * r.uniform(0.25, 0.6), -5, 5, 17, r.uniform(-3, 3))
        BOLTS[seed] = np.asarray(img.filter(ImageFilter.GaussianBlur(1.2)), np.float32) / 255 + np.asarray(img.filter(ImageFilter.GaussianBlur(14)), np.float32) / 90
    return BOLTS[seed][..., None]


def screen(out, s, i, t, struck):
    """The picture on the monitor at frame `i` of a scene; `struck`: seconds since the last lightning, and its number."""
    img = Image.open(out / "game" / s["clip"] / f"{s['skip'] + i:03d}.png").convert("RGB")
    a = np.asarray(img, np.float32) / 255
    h, w = a.shape[:2]
    y, x = np.mgrid[0:h, 0:w].astype(np.float32)
    edge = np.clip(np.hypot((x / w - 0.5) * 1.25, (y / h - 0.5) * 1.15) * 1.75 - 0.42, 0, 1)[..., None]
    if s["clip"] == "low":
        beat = 0.5 + 0.5 * math.sin(2 * math.pi * 1.1 * t)  # the same clock as the mod's heart
        grey = a.mean(axis=2, keepdims=True)
        a = (a * 0.45 + grey * 0.55) * (0.72 + 0.12 * beat)
        a = a + (np.array([0.85, 0.0, 0.02]) - a) * edge * (0.45 + 0.55 * beat)
    if struck and struck[0] < 0.5:
        k = 1.0 if struck[0] < 0.09 else 0.35 if struck[0] < 0.16 else max(0.0, 1 - (struck[0] - 0.16) / 0.34) * 0.8
        a = a + (np.array([0.62, 0.70, 0.95]) * 0.55 + a * 1.2) * k * np.clip(1.15 - y / h, 0.25, 1)[..., None] + bolt(struck[1], (w, h)) * min(1.0, k * 1.6)
    img = Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8))
    hud = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(hud)
    g = s["game"]
    # health at the bottom left
    health = g.get("health", 100)
    d.rounded_rectangle((34, h - 52, 34 + 190, h - 38), 7, fill=(0, 0, 0, 130))
    d.rounded_rectangle((36, h - 50, 36 + 186 * max(0.06, health / 100), h - 40), 5, fill=(255, 40, 60, 255) if health < 30 else (120, 235, 150, 235))
    if s.get("stars"):
        blink = int(t * 4) % 2 == 0
        for k in range(5):
            star(d, w - 44 - k * 46, 48, 20, (255, 255, 255, 255 if blink or k % 2 else 200))
    if g.get("vehicle") and s["clip"] != "blast":
        speed = str(g["speed"] + round(2 * math.sin(t * 2)))
        d.text((w - 40, h - 34), "km/h", font=font("Montserrat-SemiBold.otf", 17), fill=(255, 255, 255, 210), anchor="rs")
        d.text((w - 92, h - 34), speed, font=font("Montserrat-Black.otf", 50), fill=(255, 255, 255, 245), anchor="rs")
    if s["clip"] == "shots":
        d.text((w - 92, h - 34), str(17 - sum(f <= s["skip"] + i for f in FIRED)), font=font("Montserrat-Black.otf", 50), fill=(255, 255, 255, 245), anchor="rs")
        d.text((w - 40, h - 34), "/ 90", font=font("Montserrat-SemiBold.otf", 17), fill=(255, 255, 255, 210), anchor="rs")
    if s["clip"] == "music":
        d.text((w - 38, 40), "COAST FM 98.7", font=font("Montserrat-Black.otf", 27), fill=(255, 255, 255, 245), anchor="rt")
        d.text((w - 38, 74), "now playing", font=font("Montserrat-SemiBold.otf", 17), fill=(255, 120, 200, 240), anchor="rt")
    shade = hud.getchannel("A").filter(ImageFilter.GaussianBlur(7)).point(lambda v: min(190, int(v * 1.9)))
    img.paste((6, 3, 14), (0, 0), shade)
    img.paste(hud, (0, 0), hud)
    return img


# ---- the mod ------------------------------------------------------------------------------------------------
def frames_of(film):
    """Every frame: scene, camera, number in its scene, seconds since the scene began."""
    out = []
    for s, view in film["scenes"]():
        out += [(s, view, i) for i in range(round(s["seconds"] * FPS))]
    return out


def record(out, name, film):
    """Runs the film through the mod. The film comes twice when it loops: what counts is how the second round begins."""
    work = out / "films" / name
    work.mkdir(parents=True, exist_ok=True)
    frames = frames_of(film)
    lead = 0 if film.get("once") else min(len(frames), 60)  # the end once more before the start, so that the loop closes
    row = frames[len(frames) - lead:] + frames
    lights = json.loads((out / "desk" / "lights.json").read_text())["lights"]
    devices = []
    leds = []
    for l in lights:
        if l["device"]:
            if l["device"] not in devices:
                devices.append(l["device"])
            leds.append([devices.index(l["device"]), l["x"], l["y"]])
    steps, grids = [], []
    parts, start = [], 0
    for n, (s, _, i) in enumerate(row):
        game = dict(s["game"])
        if "blast" in s and i >= s["blast"] * FPS - s["skip"]:
            game["blast"] = True
        if "shots" in s:
            game["shots"] = sum(i + s["skip"] >= round(at * FPS) for at in s["shots"])
        steps.append({"game": game, "fx": s["fx"]})
        grids.append(np.asarray(screen(out, s, i, 1000 + n / FPS, None).resize((16, 9), Image.Resampling.BOX), np.uint8))
        if i == 0 or n == 0:
            parts.append([n / FPS, 0, s["clip"], []])
            if "blast" in s and i == 0:
                parts[-1][3] = [n / FPS + s["blast"]]
            if "shots" in s and i == 0:
                parts[-1][3] = [n / FPS + at - s["skip"] / FPS for at in s["shots"] if 0 <= at - s["skip"] / FPS < s["seconds"]]
        parts[-1][1] = (n + 1) / FPS
    np.array(grids).tofile(work / "grids.bin")
    music = sound.score(parts, len(row) / FPS)
    sound.save(music, work / "sound.raw", header=False)
    (work / "film.json").write_text(json.dumps({"fps": FPS, "leds": leds, "grids": "grids.bin", "sound": "sound.raw", "steps": steps}))
    subprocess.run([str(ROOT / "target/release/examples/showcase.exe"), str(work / "film.json"), str(work / "lights.json")], check=True)
    return music


def linear(color, level=1.0):
    return (np.asarray(color, np.float32) / 255) ** 2.2 * level


def lamps(events, count):
    """What each place of the room shows in each frame, with the lamps' own fading."""
    out = np.zeros((count, 4, 3), np.float32)
    for p, place in enumerate(("sky", "left", "right", "floor")):
        own = [e for e in events if e["place"] == place]
        start, goal, begun, takes, k = np.zeros(3), np.zeros(3), 0.0, 1.0, 0
        def now(t):
            q = min(1.0, max(0.0, (t - begun) / takes))
            return start + (goal - start) * q
        for n in range(count):
            t = (n + 1) / FPS
            while k < len(own) and own[k]["t"] <= t:
                e = own[k]
                start = now(e["t"])
                color = np.array(e["color"], float)
                goal, begun, takes = linear(color / max(1.0, color.max()) * 255, (e["level"] / 255) ** 1.8), e["t"], max(0.07, e["seconds"])
                k += 1
            out[n, p] = now(t)
    return out


# ---- the light ----------------------------------------------------------------------------------------------
# how strong each kind is in the picture
GAIN = {"sky": 0.75, "left": 0.85, "right": 0.85, "floor": 0.75, "screen": 0.9, "keyboard": 0.8, "mousepad": 0.8, "mouse": 0.8, "pad": 0.8, "fan": 1.15, "hub": 1.0, "memory": 0.8, "card": 0.7, "strip": 0.8}


class View:
    """The renders of one camera, as large as they are needed."""

    def __init__(self, out, name, scale):
        folder = out / name
        self.info = json.loads((folder / "lights.json").read_text())
        w, h = self.info["size"]
        self.size = round(w * scale), round(h * scale)
        self.scale = scale
        load = lambda n: self.fit(np.load(folder / f"{n}.npy").astype(np.float32))
        self.still = load("still") * 0.35 + load("word1") * 0.9 + load("word2") * 0.9
        self.mask = np.clip(load("mask")[..., :1] / max(1e-6, np.percentile(np.load(folder / "mask.npy"), 99.9)), 0, 1)
        lights = self.info["lights"]
        self.basis = np.empty((len(lights), self.size[0] * self.size[1]), np.float32)
        for n in range(0, len(lights), 3):
            a = load(f"{n:03d}")
            for k in range(min(3, len(lights) - n)):
                self.basis[n + k] = a[..., k].ravel() * GAIN[lights[n + k]["kind"]]
        self.quad = np.array(self.info["screen"], np.float32) * scale

    def fit(self, a):
        return a if self.scale == 1 else cv2.resize(a, self.size, interpolation=cv2.INTER_AREA)

    def show(self, colors, picture):
        """`colors`: one for each light, linear. `picture`: the monitor's, linear."""
        w, h = self.size
        img = np.stack([colors[:, k] @ self.basis for k in range(3)], axis=-1).reshape(h, w, 3) + self.still
        if self.mask.max() > 0:
            wide = np.linalg.norm(self.quad[1] - self.quad[0])
            small = cv2.resize(picture, (max(2, int(wide * 1.3)), max(2, int(wide * 1.3 * 9 / 16))), interpolation=cv2.INTER_AREA)
            top = small.max(axis=2, keepdims=True) + 1e-6
            small = small / top * -np.log(1 - np.minimum(top, 1) * 0.9) / 1.08  # `develop` turns this back into the picture as it is
            sh, sw = small.shape[:2]
            m = cv2.getPerspectiveTransform(np.array([(0, 0), (sw, 0), (sw, sh), (0, sh)], np.float32) - 0.5, self.quad - 0.5)
            img += cv2.warpPerspective(small, m, (w, h), flags=cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE) * self.mask
        return img


def develop(img, exposure=1.0):
    """Light to a picture: a halo around what is bright, colours that keep their hue, and white where it is hottest."""
    h, w = img.shape[:2]
    unit = w / 1600
    halo, base = np.zeros_like(img), np.minimum(img, 12)
    for sigma, k in ((3, 0.40), (12, 0.30), (45, 0.20), (130, 0.10)):
        s = sigma * unit
        down = max(1, int(s / 3))
        small = cv2.resize(base, (max(1, w // down), max(1, h // down)), interpolation=cv2.INTER_AREA) if down > 1 else base
        small = cv2.GaussianBlur(small, (0, 0), s / down)
        halo += k * (cv2.resize(small, (w, h), interpolation=cv2.INTER_CUBIC) if down > 1 else small)
    img = (img * 0.86 + halo * 0.22) * exposure
    top = img.max(axis=2, keepdims=True) + 1e-6
    shown = 1 - np.exp(-top * 1.25)
    hot = (1 - np.exp(-np.maximum(0, top - 0.8) / 5)) * 0.46
    out = img / top * shown
    out = out + (shown - out) * hot
    y, x = np.mgrid[0:h, 0:w].astype(np.float32)
    out *= 1 - 0.30 * np.clip(np.hypot(x / w - 0.5, (y / h - 0.5) * 0.9) * 1.55 - 0.35, 0, 1)[..., None] ** 1.5
    return np.clip(out, 0, 1) ** (1 / 2.2)


def caption(img, title, line, k, large=1.0):
    """The name of what is shown, at the lower left. `k`: how far it is there. `large`: for small pictures."""
    if k <= 0:
        return img
    w, h = img.size
    u = h / 800 * large
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    big, small = font("Montserrat-Black.otf", round(47 * u)), font("Montserrat-SemiBold.otf", round(21 * u))
    x, y = round(44 * u), h - round(74 * u)
    gy, gx = np.mgrid[0:h, 0:w].astype(np.float32)
    wide = d.textlength(line, font=small) + 2 * x
    dark = np.clip(1.25 - np.hypot(gx / wide, (h - gy) / (150 * u)), 0, 1)
    shade = Image.fromarray((dark * dark * (3 - 2 * dark) * 205).astype(np.uint8))
    layer.paste(Image.new("RGBA", img.size, (4, 2, 10, 255)), (0, 0), shade)
    d.text((x, y), title, font=big, fill=(255, 255, 255, 255), anchor="ls")
    d.text((x, y + round(34 * u)), line, font=small, fill=(255, 255, 255, 225), anchor="ls")
    if k < 1:
        layer.putalpha(layer.getchannel("A").point(lambda v: int(v * k)))
    return Image.alpha_composite(img.convert("RGBA"), layer).convert("RGB")


def drive(img, view, q):
    """A slow move of the camera over a picture; 1280 by 720."""
    #                 width of the part, its middle: at the start and at the end of a shot
    (w0, x0, y0), (w1, x1, y1) = {"desk": ((1600, 800, 450), (1500, 815, 440)), "pc": ((1080, 540, 360), (1080, 540, 700)), "room": ((1440, 720, 405), (1300, 680, 375))}[view]
    w, x, y = w0 + (w1 - w0) * q, x0 + (x1 - x0) * q, y0 + (y1 - y0) * q
    k = w / 1280
    m = np.array([[k, 0, x - w / 2], [0, k, y - w * 9 / 32]], np.float32)
    return Image.fromarray(cv2.warpAffine(img, m, (1280, 720), flags=cv2.INTER_CUBIC | cv2.WARP_INVERSE_MAP, borderMode=cv2.BORDER_REPLICATE))


def make(out, name, only=None, scale=1.0, again=True, exposure=1.0):
    """All frames of a film as pictures, one after the other."""
    film = FILMS[name]
    work = out / "films" / name
    if again or not (work / "lights.json").exists():
        music = record(out, name, film)
        # without the end that `record` puts before the start
        sound.save(music[-round(len(frames_of(film)) / FPS * sound.RATE):], work / "sound.wav")
    data = json.loads((work / "lights.json").read_text())
    frames = frames_of(film)
    count = len(data["pc"])
    lead = count - len(frames)
    places = lamps(data["room"], count)
    strikes = [e["t"] for e in data["room"] if e["flash"] and e["place"] == "sky" and e["color"] == [235, 240, 255]]
    # what the lights of the PC show is dimmed by no eye: 255 is full power
    pc = np.array([[int(f["colors"][i:i + 2], 16) for i in range(0, len(f["colors"]), 2)] for f in data["pc"]], np.float32).reshape(count, -1, 4)
    pc = pc[..., :3] / 255 * pc[..., 3:] / 255
    views = {}
    for n, (s, view, i) in enumerate(frames):
        if only is not None and n not in only:
            continue
        if view not in views:
            views[view] = View(out, view, scale)
        v = views[view]
        t = (n + lead) / FPS
        before = [k for k in strikes if k <= t + 0.025] if s["clip"] == "storm" else []
        picture = linear(np.asarray(screen(out, s, i, 1000 + t, (max(0.0, t - before[-1]), len(before)) if before else None), np.float32))
        gx, gy = v.info["grid"]
        cells = cv2.resize(picture, (gx, gy), interpolation=cv2.INTER_AREA).reshape(-1, 3)
        colors = np.zeros((len(v.info["lights"]), 3), np.float32)
        kinds = [l["kind"] for l in v.info["lights"]]
        for p, place in enumerate(("sky", "left", "right", "floor")):
            colors[kinds.index(place)] = places[n + lead, p]
        colors[[k for k, l in enumerate(v.info["lights"]) if l["kind"] == "screen"]] = cells
        colors[[k for k, l in enumerate(v.info["lights"]) if l["device"]]] = pc[n + lead]
        img = develop(v.show(colors, picture), exposure * {"room": 1.65, "pc": 0.85}.get(view, 1.0))
        img = Image.fromarray((img * 255 + 0.5).astype(np.uint8))
        length = round(s["seconds"] * FPS)
        if film.get("move"):
            img = drive(np.asarray(img), view, i / length)
        if "crop" in film:
            x, y, w, h = (round(c * scale) for c in film["crop"])
            img = img.crop((x, y, x + w, y + h))
        if film["captions"]:
            same = lambda k: 0 <= k < len(frames) and frames[k][0]["title"] == s["title"]
            img = caption(img, s["title"], s["line"], min(1, (i + 1) / 3 if not same(n - i - 1) else 1, (length - i) / 2 if not same(n - i + length) else 1))
        yield n, s, i, img, view


if __name__ == "__main__":
    folder, name = Path(sys.argv[1]), sys.argv[2]
    wanted = [int(v) for v in sys.argv[3:] if v != "again"]
    for n, *_, img, _view in make(folder, name, wanted or None, again="again" in sys.argv or not (folder / "films" / name / "lights.json").exists()):
        img.save(folder / "films" / name / f"look-{n:03d}.png")
