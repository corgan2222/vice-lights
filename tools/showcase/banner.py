"""The moving picture for mod sites such as PortWatch: 1280 by 720, and its last frame is its first.

python banner.py <out folder> look <file.png>              one moment of every scene, large and as small as on the site
python banner.py <out folder> <file.webp> [quality]

Such a site shows it about 350 wide, with signs of its own over both upper corners: nothing that counts is there, and
the words are large. Needs what film.py needs.
"""
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

import events
import film

W, H, TOP = 1280, 720, 545  # the words begin under the desk
S = film.SCENES
AT = 24  # the frame of the drive into the sunset that is first and last
BLAST = S["blast"](1.6, skip=8)
BLAST["fx"] |= {"neon": "false", "speed": "false"}  # only the explosion on the PC, not the colours of the night after it
# scene, what happens in the game, the colour of the words
SCENES = [
    (S["sunset"](1.8, skip=AT), "Ambilight", (255, 128, 170)), (S["music"](2.0), "Music", (206, 130, 255)), (S["police"](2.5), "Wanted level 5", (110, 160, 255)),
    (BLAST, "Explosion", (255, 160, 70)), (S["low"](1.85), "Low health", (255, 92, 100)), (film.DIVE(2.2), "Under water", (80, 190, 255)), (S["sunset"](AT / film.FPS), "Ambilight", (255, 128, 170))]
film.FILMS["banner"] = dict(scenes=lambda: [(s, "desk") for s, _, _ in SCENES], captions=False)
STEPS = ((44, "In-game event", ()), (556, "PC RGB", events.PC), (886, "Room lights", events.ROOM))
SIZE, TILE = 52, 78


def smooth(v):
    v = min(1.0, max(0.0, v))
    return v * v * (3 - 2 * v)


def words(img, what, color, before, t):
    """The way of the light under the picture. `t`: seconds since the event; `before`: words and colour of the last one."""
    fade = smooth(t / 0.2)
    tint = tuple(round(a + (b - a) * fade) for a, b in zip(before[1], color))
    y = np.arange(H, dtype=np.float32)
    shade = Image.fromarray((np.clip((y - (TOP - 32)) / 52, 0, 1) ** 1.3 * 246).astype(np.uint8)[:, None].repeat(W, 1))
    img.paste(Image.new("RGB", (W, H), events.DARK), (0, 0), shade)
    big = Image.new("RGBA", (W * 2, (H - TOP) * 2), (0, 0, 0, 0))  # drawn twice as large
    glow = Image.new("RGBA", big.size, (*tint, 0))
    light, d = ImageDraw.Draw(glow), ImageDraw.Draw(big)
    for k, (x, title, logos) in enumerate(STEPS):
        come = t - k * 0.22  # the light goes from step to step
        on = 0.30 + 0.70 * smooth(come / 0.12) * (1 - smooth((come - 0.3) / 0.6))
        events.text(d, x * 2, 58 * 2, title, SIZE * 2)
        if k:
            ax = (x - 47) * 2
            a = tuple(round(255 + (c - 255) * min(1, on * 1.4)) for c in tint)
            events.arrow(d, ax, 40 * 2, 34 * 2, a)
            events.arrow(light, ax, 40 * 2, 40 * 2, (*tint, round(255 * on)))
        for n, logo in enumerate(logos):
            lx = (x + n * (TILE + 18)) * 2
            light.rounded_rectangle((lx - 5, 78 * 2 - 5, lx + TILE * 2 + 4, 78 * 2 + TILE * 2 + 4), 38, fill=(*tint, round(255 * on)))
            pic = events.tile(logo, TILE * 2)
            big.paste(pic, (lx, 78 * 2), pic)
    for said, c, k in ((before[0], before[1], 1 - smooth(t / 0.1)), (what, color, smooth((t - 0.1) / 0.15))):
        if k > 0 and (before[0] != what or said == what):
            layer = Image.new("RGBA", big.size, (*c, 0))
            events.text(ImageDraw.Draw(layer), 44 * 2, 134 * 2, said, 48 * 2, fill=(*c, round(255 * k)))
            big.alpha_composite(layer)
    halo = Image.alpha_composite(glow.filter(ImageFilter.GaussianBlur(16)), big).resize((W, H - TOP), Image.Resampling.LANCZOS)
    img.paste(halo, (0, TOP), halo)
    return img


def moment(n):
    """What frame `n` belongs to: number of the scene, seconds since its event. The last scene goes on into the first."""
    for k, (s, _, _) in enumerate(SCENES):
        count = round(s["seconds"] * film.FPS)
        if n < count:
            return k, n / film.FPS + (SCENES[-1][0]["seconds"] if k == 0 else 0)
        n -= count
    raise IndexError(n)


def part(out, which):
    for n, _s, _i, img, _view in film.make(out, "banner", only=which, again=False):
        k, t = moment(n)
        img = img.resize((W, W * img.height // img.width), Image.Resampling.LANCZOS)
        full = Image.new("RGB", (W, H), events.DARK)
        full.paste(img, (0, -66))  # the ceiling is a little cut, the desk stays free
        k = len(SCENES) - 1 if k == 0 else k
        words(full, *SCENES[k][1:], SCENES[k - 1][1:], t).save(out / "films/banner/frames" / f"{n:04d}.png", compress_level=1)


def render(out, which, pieces=5):
    folder = out / "films/banner/frames"
    folder.mkdir(parents=True, exist_ok=True)
    for f in folder.glob("*.png"):
        f.unlink()
    for _ in film.make(out, "banner", only=()):  # only the recording
        pass
    with ProcessPoolExecutor(pieces) as several:
        list(several.map(part, *zip(*[(out, which[k::pieces] if len(which) < 20 else which[k * len(which) // pieces:(k + 1) * len(which) // pieces]) for k in range(pieces)])))
    return [Image.open(folder / f"{n:04d}.png").convert("RGB") for n in which]


if __name__ == "__main__":
    out, what = Path(sys.argv[1]), sys.argv[2]
    count = len(film.frames_of(film.FILMS["banner"]))
    if what == "look":
        starts = np.cumsum([0] + [round(s["seconds"] * film.FPS) for s, _, _ in SCENES])
        seen = render(out, [0] + [int(a) + 16 for a in starts[1:-2]])
        sheet = Image.new("RGB", (W * 2, H * 3 + 200), (20, 20, 28))
        for k, img in enumerate(seen):
            sheet.paste(img, (k % 2 * W, k // 2 * H))
            sheet.paste(img.resize((335, 188), Image.Resampling.LANCZOS), (20 + k * 350, H * 3 + 6))
        sheet.save(sys.argv[3])
    else:
        pictures = render(out, list(range(count)))
        pictures.append(pictures[0])
        # every picture whole (kmax), as in publish.py
        pictures[0].save(what, save_all=True, append_images=pictures[1:], duration=1000 // film.FPS, loop=0, quality=int((sys.argv[3:] or [60])[0]), method=4, kmin=0, kmax=1)
        print(what, len(pictures), "pictures,", round(Path(what).stat().st_size / 1e6, 1), "MB")
