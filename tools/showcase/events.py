"""GIFs that say what the mod is about: in-game event -> PC RGB -> room lights, with what brings the light there.

python events.py <out folder> <effect> frames              the effect from all three cameras (needs `room-<effect>` of publish.py)
python events.py <out folder> <effect> <band|story> <file.gif> [width]     band: the desk, and the way of the light under it
                                                                          story: the game, the PC, the room, one after the other
The logos in docs/logos belong to their owners.
"""
import subprocess
import sys
from concurrent.futures import ProcessPoolExecutor
from functools import lru_cache, partial
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

import film

CUTS = (0.0, 0.28, 0.58, 1.0)  # of a story
PC, ROOM = ("icue", "openrgb-bulb"), ("homeassistant", "philipshue")
DARK, TILE = (9, 6, 15), (35, 24, 48)
VIEWS = {"desk": 0.6, "room": 0.75, "pc": 0.6}
# what sets it off: the word over it, and what it is
EVENTS = {"ambilight": ("Your screen", "Ambilight"), "music": ("Your sound", "Audio"), "police": ("In-game event", "Wanted level 5"), "shots": ("In-game event", "Gunfire"), "fire": ("In-game event", "You burn"),
          "blast": ("In-game event", "Explosion"), "low": ("In-game event", "Low health"), "storm": ("In-game event", "Thunderstorm"), "water": ("In-game event", "Under water")}
for e in EVENTS:
    for v in VIEWS:
        film.FILMS[f"{v}-of-{e}"] = dict(scenes=lambda e=e, v=v: [(s, v) for s, _ in film.FILMS[f"room-{e}"]["scenes"]()], captions=False)


def part(out, name, view, which):
    to = out / "films" / name / "frames"
    for n, s, i, img, _ in film.make(out, name, only=which, scale=VIEWS[view], again=False):
        img.save(to / f"{n:04d}.png", compress_level=1)
        if view == "desk":
            film.screen(out, s, i, 1000 + n / film.FPS, None).save(to / f"game-{n:04d}.png", compress_level=1)


def frames(out, effect):
    """The same moment of the same lights, seen by every camera."""
    lights = (out / "films" / f"room-{effect}" / "lights.json").read_bytes()
    jobs = []
    for view in VIEWS:
        name = f"{view}-of-{effect}"
        (out / "films" / name / "frames").mkdir(parents=True, exist_ok=True)
        (out / "films" / name / "lights.json").write_bytes(lights)
        count = len(film.frames_of(film.FILMS[name]))
        jobs += [(out, name, view, range(k, min(k + 27, count))) for k in range(0, count, 27)]
    with ProcessPoolExecutor(6) as several:
        list(several.map(part, *zip(*jobs)))


def shot(out, effect, view, n):
    """One moment, seen by one camera, or `game`: what the monitor shows."""
    folder, name = ("desk", f"game-{n:04d}.png") if view == "game" else (view, f"{n:04d}.png")
    return Image.open(out / "films" / f"{folder}-of-{effect}" / "frames" / name).convert("RGB")


def fit(img, w, h, x=0.5, y=0.5):
    """As much of it as fills the size; `x`, `y`: which part when something is cut off."""
    k = max(w / img.width, h / img.height)
    img = img.resize((round(img.width * k), round(img.height * k)), Image.Resampling.LANCZOS)
    a, b = round((img.width - w) * x), round((img.height - h) * y)
    return img.crop((a, b, a + w, b + h))


def text(d, x, y, words, size, anchor="ls", bold=True, fill=(255, 255, 255)):
    d.text((x, y), words, font=film.font("Montserrat-Black.otf" if bold else "Montserrat-SemiBold.otf", size), fill=fill, anchor=anchor)


@lru_cache
def tile(name, size):
    """A logo in a frame that is the same for all, as in hardware.py."""
    k = size * 4 / 92
    img = Image.new("RGBA", (size * 4, size * 4), (0, 0, 0, 0))
    ImageDraw.Draw(img).rounded_rectangle((0, 0, size * 4 - 1, size * 4 - 1), 20 * k, fill=(*TILE, 255))
    logo = Image.open(film.ROOT / f"docs/logos/{name}.png").convert("RGBA")
    logo = logo.crop(logo.getbbox())
    f = (74 if name in ("icue", "philipshue") else 60) * k / max(logo.size)  # one is black around, one is flat
    logo = logo.resize((round(logo.width * f), round(logo.height * f)), Image.Resampling.LANCZOS)
    img.alpha_composite(logo, ((img.width - logo.width) // 2, (img.height - logo.height) // 2))
    return img.resize((size, size), Image.Resampling.LANCZOS)


def tiles(img, names, x, y, size):
    for i, name in enumerate(names):
        pic = tile(name, size)
        img.paste(pic, (x + i * round(size * 1.2), y), pic)


def arrow(d, x, y, size, fill=(255, 255, 255)):
    d.polygon([(x - size / 2, y - size * 0.62), (x + size / 2, y), (x - size / 2, y + size * 0.62)], fill=fill)


def bar(width, over, what):
    """The way of the light: what sets it off, the PC, the room."""
    img = Image.new("RGB", (1920, 272), DARK)  # drawn twice as large
    d = ImageDraw.Draw(img)
    for x, title in ((56, over), (800, "PC RGB"), (1400, "Room lights")):
        text(d, x, 76, title, 46)
    text(d, 56, 184, what, 64)
    tiles(img, PC, 800, 104, 132)
    tiles(img, ROOM, 1400, 104, 132)
    for x in (700, 1300):
        arrow(d, x, 136, 48)
    return img.resize((width, round(width * 272 / 1920)), Image.Resampling.LANCZOS)


def under(picture, over, what):
    """A picture with the bar under it."""
    below = bar(picture.width, over, what)
    img = Image.new("RGB", (picture.width, picture.height + below.height))
    img.paste(picture)
    img.paste(below, (0, picture.height))
    return img


def story(see, effect, q):
    """One after the other: the game, the PC, the room. `see`: gives the picture of a camera. `q`: how far the film is, 0 to 1."""
    over, what = EVENTS[effect]
    k = next(k for k in range(3) if q < CUTS[k + 1])
    img = fit(see(("game", "pc", "room")[k]), 960, 540, *((0.5, 0.5), (0.5, 0.18), (0, 0.0))[k])
    down = np.linspace(0, 1, 540)
    shade = Image.fromarray((np.maximum(np.clip((down - 0.55) * 2.6, 0, 1), np.clip(0.75 - down * 4.5, 0, 1)) * 240).astype(np.uint8)[:, None].repeat(960, 1))
    img.paste(Image.new("RGB", img.size, DARK), (0, 0), shade)
    d = ImageDraw.Draw(img)
    text(d, 40, 436, (over, "PC RGB", "Room lights")[k], 54)
    if k == 0:
        text(d, 40, 498, what, 36, bold=False)
    else:
        tiles(img, (PC, ROOM)[k - 1], 40, 456, 64)
    x = 40
    for i, word in enumerate((over, "PC RGB", "Room lights")):
        text(d, x, 46, word, 20, bold=i == k, fill=(255, 255, 255) if i <= k else (158, 150, 176))
        x += d.textlength(word, font=film.font("Montserrat-Black.otf", 20)) + 18
        if i < 2:
            arrow(d, x, 39, 13, (255, 255, 255) if i < k else (158, 150, 176))
            x += 22
    return img


def colors(img, n):
    """The `n` colours that show a picture best."""
    q = img.quantize(n, Image.Quantize.MEDIANCUT, kmeans=2)
    return np.array(q.getpalette()[:n * 3] + [0] * (n * 3 - len(q.getpalette()[:n * 3])), np.uint8).reshape(-1, 3)


def encode(to, file, fps):
    """The pictures of a folder, each with its own colours, as a GIF. Gives back what a browser shows of it."""
    # not diff_mode=rectangle: it keeps the numbers of the last picture's colours where nothing moved, and the colours behind them change
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-framerate", str(fps), "-i", str(to / "%04d.png"), "-framerate", str(fps), "-i", str(to / "palette-%04d.png"), "-lavfi", "paletteuse=new=1:dither=bayer:bayer_scale=5", "-loop", "0", str(file)], check=True)
    width, height = Image.open(to / "0000.png").size
    return np.frombuffer(subprocess.run(["ffmpeg", "-v", "error", "-i", str(file), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], check=True, stdout=subprocess.PIPE).stdout, np.uint8).reshape(-1, height, width, 3)


def check(file, still):
    """Nothing that stands still may flicker."""
    off = max(int(np.ptp(s, axis=0).max()) for s in still)
    print(file, round(Path(file).stat().st_size / 1e6, 1), "MB, what stands still changes by", off)
    assert off <= 6, "it flickers"


def write(out, effect, layout, file, width=960, fps=10):
    count = len(film.frames_of(film.FILMS[f"room-{effect}"]))
    to = out / "films" / f"room-{effect}" / layout
    to.mkdir(exist_ok=True)
    for f in to.glob("*.png"):
        f.unlink()
    # A GIF has 256 colours a picture. Those of what stands still are always among them, and it has no others: or the
    # small logos would change with the lights.
    k = width / 960
    below = bar(width, *EVENTS[effect])
    fixed = below
    if layout == "story":
        fixed = Image.new("RGB", (4 * 77, 64), DARK)
        tiles(fixed, PC + ROOM, 0, 0, 64)
    always = np.unique(np.concatenate([colors(fixed, 80), [DARK, (255, 255, 255)]]), axis=0).astype(np.uint8)
    steady = lambda a: always[((np.asarray(a, int)[:, :, None] - always) ** 2).sum(-1).argmin(-1)]
    boxes = [(slice(round(461 * k), round(515 * k)), slice(round((x + 5) * k), round((x + 59) * k))) for x in (40, 117)]  # the logos of a story
    # a story needs time to be read, so the round comes twice
    rounds = 2 if layout == "story" else 1
    for i, n in enumerate(range(0, count * rounds, film.FPS // fps)):
        see = partial(shot, out, effect, n=n % count)
        img = see("desk") if layout == "band" else story(see, effect, n / (count * rounds))
        img = img.resize((width, width * 9 // 16), Image.Resampling.LANCZOS)
        table = np.concatenate([always, colors(img.resize((320, 180)), 255 - len(always))])
        table = np.concatenate([np.insert(table, 3, 255, 1), np.zeros((256 - len(table), 4))]).astype(np.uint8)
        Image.fromarray(table.reshape(16, 16, 4)).save(to / f"palette-{i:04d}.png")
        img = np.array(img)
        if layout == "band":
            img = np.concatenate([img, steady(below)])
        elif n >= count * rounds * CUTS[1]:
            for box in boxes:
                img[box] = steady(img[box])
        img = Image.fromarray(img)
        img.save(to / f"{i:04d}.png", compress_level=1)
    seen = encode(to, file, fps)
    if layout == "band":
        still = [seen[:, width * 9 // 16:]]
    else:
        a, b, c = (int(np.ceil(len(seen) * q - 1e-9)) for q in CUTS[1:])
        still = [seen[(part, *box)] for box in boxes for part in (slice(a, b), slice(b, c))]
    check(file, still)


def header(out, file, width, fps):
    """The film at the top as a GIF, with the bar under it. Its frames come from publish.py."""
    folder = out / "films" / "header"
    to = folder / "gif"
    to.mkdir(exist_ok=True)
    for f in to.glob("*.png"):
        f.unlink()
    of = {title: effect for effect, (title, _) in film.EVENTS.items()}
    always = np.unique(np.concatenate([colors(bar(width, "", ""), 80), [DARK, (255, 255, 255)]]), axis=0).astype(np.uint8)
    bars = {}
    for i, (n, (s, _, _)) in enumerate(list(enumerate(film.frames_of(film.FILMS["header"])))[::round(film.FPS / fps)]):
        if s["title"] not in bars:
            below = np.asarray(bar(width, *EVENTS[of[s["title"]]]), int)
            bars[s["title"]] = always[((below[:, :, None] - always) ** 2).sum(-1).argmin(-1)]
        img = Image.open(folder / "frames" / f"{n:04d}.png").convert("RGB")
        img = img.resize((width, round(img.height * width / img.width)), Image.Resampling.LANCZOS)
        table = np.concatenate([always, colors(img.resize((320, 160)), 255 - len(always))])
        table = np.concatenate([np.insert(table, 3, 255, 1), np.zeros((256 - len(table), 4))]).astype(np.uint8)
        Image.fromarray(table.reshape(16, 16, 4)).save(to / f"palette-{i:04d}.png")
        Image.fromarray(np.concatenate([np.asarray(img), bars[s["title"]]])).save(to / f"{i:04d}.png", compress_level=1)
    seen = encode(to, file, fps)
    check(file, [seen[:, img.height:, round(width * 0.36):]])  # the words on the left change


if __name__ == "__main__":
    out, effect, what = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
    if what == "frames":
        frames(out, effect)
    else:
        write(out, effect, what, sys.argv[4], int(sys.argv[5]) if len(sys.argv) > 5 else 960)
