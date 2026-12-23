"""The still pictures of docs/media: one for all effects at once, and one for some of them.

python stills.py <out folder> <media folder>
"""
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

import film

OUT, MEDIA = Path(sys.argv[1]), Path(sys.argv[2])
# scene, the frame that shows it best
MOMENTS = {"sunset": 40, "music": 42, "police": 18, "blast": 11, "low": "brightest", "storm": "brightest", "water": 40}
SLICES = [("sunset", "Ambilight"), ("music", "Audio"), ("police", "Police"), ("low", "Low health"), ("water", "Under water")]


def pictures():
    made = OUT / "films" / "stills" / "lights.json"
    if "again" in sys.argv or not made.exists():
        film.record(OUT, "stills", film.FILMS["stills"])
    data = json.loads(made.read_text())
    count = sum(round(s["seconds"] * film.FPS) for s, _ in film.FILMS["stills"]["scenes"]())
    lead = len(data["pc"]) - count
    bright = film.lamps(data["room"], len(data["pc"])).sum(axis=(1, 2))[lead:] + [sum(bytes.fromhex(f["colors"])) / 5e4 for f in data["pc"][lead:]]
    start, wanted = 0, {}
    for s, _view in film.FILMS["stills"]["scenes"]():
        length, best = round(s["seconds"] * film.FPS), MOMENTS[s["clip"]]
        if best == "brightest":
            best = 15 + int(np.argmax(bright[start + 15:start + length]))  # not before the last scene has gone
        wanted[start + best] = s["clip"]
        start += length
    return {wanted[n]: img for n, _s, _i, img, _v in film.make(OUT, "stills", wanted, again=False, exposure=1.35)}


def slices(shots, size, names):
    """Every effect has a slanted piece of the same room."""
    k = 4  # drawn larger, for smooth edges
    w, h = size
    out = Image.new("RGB", size)
    lean, n = h * 0.16, len(SLICES)
    edge = lambda i, y: w * i / n + lean * (0.5 - y / h)
    line = Image.new("L", (w * k, h * k), 0)
    for i, (clip, _name) in enumerate(SLICES):
        mask = Image.new("L", (w * k, h * k), 0)
        a = [(-w, 0), (-w, h)] if i == 0 else [(edge(i, 0), 0), (edge(i, h), h)]
        b = [(2 * w, h), (2 * w, 0)] if i == n - 1 else [(edge(i + 1, h), h), (edge(i + 1, 0), 0)]
        ImageDraw.Draw(mask).polygon([(x * k, y * k) for x, y in a + b], fill=255)
        out.paste(shots[clip], (0, 0), mask.resize(size, Image.Resampling.LANCZOS))
        if i:
            ImageDraw.Draw(line).line([(x * k, y * k) for x, y in a], fill=255, width=round(3.2 * k * h / 800))
    line = line.resize(size, Image.Resampling.LANCZOS)
    # the lines go behind the sign
    sign = sum(np.load(OUT / "desk" / f"word{n}.npy").astype(np.float32).max(axis=2) for n in (1, 2))[60:860]
    sign = Image.fromarray((np.clip(sign * 1.2 - 0.5, 0, 1) * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(5)).resize(size)
    line = Image.fromarray((np.asarray(line, float) * (1 - np.asarray(sign, float) / 255)).astype(np.uint8))
    shadow = line.filter(ImageFilter.GaussianBlur(h / 90)).point(lambda v: min(255, v * 3))
    out.paste((5, 2, 12), (0, 0), shadow.point(lambda v: int(v * 0.7)))
    out.paste((255, 255, 255), (0, 0), line)
    if names:
        gy = np.linspace(0, 1, h)[:, None].repeat(w, 1)
        dark = Image.fromarray((np.clip((gy - 0.80) / 0.2, 0, 1) ** 1.2 * 190).astype(np.uint8))
        out.paste((4, 2, 10), (0, 0), dark)
        d = ImageDraw.Draw(out)
        f = film.font("Montserrat-Black.otf", round(h * 0.037))
        for i, (_clip, name) in enumerate(SLICES):
            y = h * 0.945
            d.text(((max(0, edge(i, y)) + min(w, edge(i + 1, y))) / 2, y), name, font=f, fill="white", anchor="mm")
    return out


shots = pictures()
crop = (0, 60, 1600, 860)
for clip, img in shots.items():
    shots[clip] = img.crop(crop)
    shots[clip].save(OUT / "films" / f"still-{clip}.png")
slices(shots, (1600, 800), True).save(MEDIA / "header.jpg", quality=92, subsampling=0)
slices({c: i.resize((1280, 640), Image.Resampling.LANCZOS) for c, i in shots.items()}, (1280, 640), True).save(MEDIA / "social-preview.jpg", quality=90, subsampling=0)
for clip in ("police", "music", "sunset", "water"):
    shots[clip].save(MEDIA / f"header-{clip}.jpg", quality=92, subsampling=0)
