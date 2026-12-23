"""Packs the renders, the game scenes and the sound for the demo page (demo/page/data).

python demo.py <out folder> <page folder> <desk|room|pc|clips|sound>

The light of a view stays in its parts, as in film.py: one grey picture for each light. Only the piece that a
light reaches is kept, as small as nobody sees a difference, and all pieces of a view lie on a few large sheets.
Brightness is stored as its logarithm: a lamp is ten thousand times as bright as the wall it lights.
"""
import json
import math
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cv2
import numpy as np

import film
import sound

TOP, FINE = 24.0, 200.0  # the brightest that is kept, and how fine the dark is told apart; index.html has them too
FAINT = 0.002
SHEET = 4096
VIEWS = {"desk": (0, 0, 1600, 900), "room": (0, 0, 1440, 810), "pc": (0, 0, 1080, 1080)}


def code(a):
    return (np.log1p(np.clip(a, 0, TOP) * FINE) / math.log1p(TOP * FINE) * 255 + 0.5).astype(np.uint8)


def seen(a):
    return (1 - np.exp(-np.maximum(a, 0) * 1.25)) ** 0.45


def soft(n, low, high):
    """1 inside, down to 0 at the ends of a piece that do not lie on the picture's own edge."""
    k = np.ones(n, np.float32)
    ramp = np.minimum(1, (np.arange(n) + 0.5) / 24)
    ramp = ramp * ramp * (3 - 2 * ramp)
    return k * (ramp if low else 1) * (ramp[::-1] if high else 1)


def piece(c):
    """The part of the picture a light reaches, and how much smaller it can be stored."""
    h, w = c.shape
    ys, xs = np.where(c > FAINT)
    if len(ys) < 12:
        return None
    x0, x1, y0, y1 = max(0, xs.min() - 24), min(w, xs.max() + 25), max(0, ys.min() - 24), min(h, ys.max() + 25)
    # whole cells of eight: so every size below fits
    x0, y0 = x0 // 8 * 8, y0 // 8 * 8
    x1, y1 = min(w, x0 + -(-(x1 - x0) // 8) * 8), min(h, y0 + -(-(y1 - y0) // 8) * 8)
    part = c[y0:y1, x0:x1] * soft(y1 - y0, y0 > 0, y1 < h)[:, None] * soft(x1 - x0, x0 > 0, x1 < w)[None]
    ph, pw = part.shape
    for k in (8, 4, 2):
        small = cv2.resize(part, (max(1, pw // k), max(1, ph // k)), interpolation=cv2.INTER_AREA)
        back = cv2.resize(small, (pw, ph), interpolation=cv2.INTER_LINEAR)
        if np.percentile(np.abs(seen(back) - seen(part)), 99.7) < 0.022:
            return (x0, y0, pw, ph), small
    return (x0, y0, pw, ph), part


def pack(out, page, name):
    folder, data = out / name, page / "data" / name
    data.mkdir(parents=True, exist_ok=True)
    info = json.loads((folder / "lights.json").read_text())
    x, y, w, h = VIEWS[name]
    load = lambda n: np.load(folder / f"{n}.npy").astype(np.float32)[y:y + h, x:x + w]
    lights, pieces = info["lights"], []
    for n in range(0, len(lights), 3):
        a = load(f"{n:03d}")
        for k in range(min(3, len(lights) - n)):
            found = piece(a[..., k] * film.GAIN[lights[n + k]["kind"]])
            if found:
                pieces.append((n + k, *found))
    # on shelves, the highest first, with a rim of their own edge around each
    pieces.sort(key=lambda p: -p[2].shape[0])
    sheets, at, tiles = [np.zeros((SHEET, SHEET), np.uint8)], [0, 0, 0], []
    for light, box, a in pieces:
        th, tw = (-(-(s + 8) // 8) * 8 for s in a.shape)
        if at[0] + tw > SHEET:
            at = [0, at[1] + at[2], 0]
        if at[1] + th > SHEET:
            sheets.append(np.zeros((SHEET, SHEET), np.uint8))
            at = [0, 0, 0]
        ah, aw = a.shape
        sheets[-1][at[1]:at[1] + th, at[0]:at[0] + tw] = np.pad(code(a), ((4, th - ah - 4), (4, tw - aw - 4)), mode="edge")
        tiles.append([len(sheets) - 1, light, at[0] + 4, at[1] + 4, aw, ah, *map(int, box)])
        at = [at[0] + tw, at[1], max(at[2], th)]
    sizes = []
    for i, s in enumerate(sheets):
        used = SHEET if i < len(sheets) - 1 else at[1] + at[2]
        cv2.imwrite(str(data / f"{i}.jpg"), s[:used], [cv2.IMWRITE_JPEG_QUALITY, 82])
        sizes.append([SHEET, used])
    still = load("still") * 0.35 + load("word1") * 0.9 + load("word2") * 0.9
    cv2.imwrite(str(data / "still.jpg"), code(still)[..., ::-1], [cv2.IMWRITE_JPEG_QUALITY, 86, cv2.IMWRITE_JPEG_SAMPLING_FACTOR, cv2.IMWRITE_JPEG_SAMPLING_FACTOR_444])
    mask = np.clip(load("mask")[..., 0] / max(1e-6, np.percentile(np.load(folder / "mask.npy"), 99.9)), 0, 1)
    cv2.imwrite(str(data / "mask.png"), (mask * 255 + 0.5).astype(np.uint8))
    kinds = [[l["kind"], l["device"], round(l["x"], 4), round(l["y"], 4)] for l in lights]
    (data / "view.json").write_text(json.dumps({"size": [w, h], "screen": info["screen"] if mask.max() > 0 else None, "grid": info["grid"], "sheets": sizes, "lights": kinds, "tiles": tiles}, separators=(",", ":")))
    area = sum(t[4] * t[5] for t in tiles) / 1e6
    print(f"{name}: {len(tiles)} pieces, {len(sheets)} sheets, {area:.1f} million points, {sum(f.stat().st_size for f in data.iterdir()) / 1e6:.2f} MB")


def clips(out, page):
    data = page / "data" / "game"
    data.mkdir(parents=True, exist_ok=True)

    def film_of(folder):
        # the end melts into the beginning, so that nobody sees where it begins again; an explosion ends for good, and shots stay with their noise
        long, to = len(list(folder.glob("*.png"))), data / f"{folder.name}.mp4"
        melt = [] if folder.name in ("blast", "shots") else ["-filter_complex", f"split[a][b];[a]trim=start_frame=10,setpts=PTS-STARTPTS,fps=20[a];[b]trim=end_frame=10,fps=20[b];[a][b]xfade=duration=0.5:offset={(long - 20) / 20}"]
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-framerate", "20", "-i", str(folder / "%03d.png"), *melt, "-c:v", "libx264", "-threads", "4", "-preset", "slower", "-crf", "25", "-g", "20", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-an", str(to)], check=True)
        return f"{folder.name} {to.stat().st_size / 1e6:.2f} MB"

    with ThreadPoolExecutor(4) as several:
        print(*several.map(film_of, sorted(f for f in (out / "game").iterdir() if f.is_dir())), sep="\n")


# how long the sound of a scene is until it begins again; an explosion and shots come in each round
LOOPS = {"sunset": 8.0, "music": 8.0, "police": 8.0, "low": 10.0, "storm": 8.0, "water": 8.0, "fire": 8.0, "blast": 3.0, "shots": 4.0}
MOMENTS = {"blast": [0.4], "shots": film.SCENES["shots"]()["shots"]}


def noises(page):
    data = page / "data" / "sound"
    data.mkdir(parents=True, exist_ok=True)
    for clip, long in LOOPS.items():
        parts = [[k * long, (k + 1) * long, clip, [k * long + at for at in MOMENTS[clip]]] for k in range(3)] if clip in MOMENTS else [[0, 3 * long, clip, []]]
        a = sound.score(parts, 3 * long)
        # the round in the middle, with a little of the others: the page begins again a moment inside
        cut = a[round((long - 0.1) * sound.RATE):round((2 * long + 0.1) * sound.RATE)]
        sound.save(cut, data / "a.wav")
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(data / "a.wav"), "-c:a", "aac", "-b:a", "128k" if clip == "music" else "80k", str(data / f"{clip}.m4a")], check=True)
        print(clip, round((data / f"{clip}.m4a").stat().st_size / 1e3), "KB")
    (data / "a.wav").unlink()


if __name__ == "__main__":
    src, to, what = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
    if what == "clips":
        clips(src, to)
    elif what == "sound":
        noises(to)
    else:
        pack(src, to, what)
