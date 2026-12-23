"""Puts the films of film.py into docs/media, as GIF, animated WebP or MP4.

python publish.py <out folder> <film> <first|again> <file.gif|webp|mp4|png> [width] [frames a second, GIF only]

`first` renders the frames (and records again; `first0.5` in half the size), `again` only makes another file of them.
"""
import subprocess
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from PIL import Image

import film


def frames(out, name, record=True, scale=1.0):
    """Renders a film to pictures without loss, once for all files made of it."""
    folder = out / "films" / name / "frames"
    folder.mkdir(parents=True, exist_ok=True)
    for f in folder.glob("*.png"):
        f.unlink()
    for _ in film.make(out, name, only=(), again=record):  # only the recording
        pass
    count = len(film.frames_of(film.FILMS[name]))
    size = 40  # pieces, not every sixth picture: a piece mostly needs one camera, and each camera fills memory
    with ProcessPoolExecutor(6) as several:
        list(several.map(part, *zip(*[(out, name, range(k, min(k + size, count)), scale) for k in range(0, count, size)])))
    missing = [n for n in range(count) if not (folder / f"{n:04d}.png").exists()]
    assert not missing, f"no picture for {missing}"


def part(out, name, which, scale):
    for n, _s, _i, img, _view in film.make(out, name, only=which, scale=scale, again=False):
        img.save(out / "films" / name / "frames" / f"{n:04d}.png", compress_level=1)


def run(*args):
    subprocess.run(["ffmpeg", "-v", "error", "-y", *map(str, args)], check=True)


def write(out, name, file, width, fps=film.FPS):
    folder = out / "films" / name
    pictures = folder / "frames"
    kind = Path(file).suffix
    effect = name.removeprefix("room-")
    if kind == ".gif" and effect != name:  # a GIF is seen by itself: it says what happens in the game, and where that goes
        title, event = film.EVENTS[effect]
        pictures = folder / "titled"
        pictures.mkdir(exist_ok=True)
        for f in pictures.glob("*.png"):
            f.unlink()
        for f in sorted((folder / "frames").glob("*.png")):
            img = Image.open(f).convert("RGB")
            img = img.resize((width, round(img.height * width / img.width)), Image.Resampling.LANCZOS)
            film.caption(img, title, f"{event} → PC RGB → room lights", 1, 1.6).save(pictures / f.name, compress_level=1)
    if name == "header":  # with the way of the light under it
        import events
        if kind == ".gif":
            return events.header(out, file, width, fps)
        of = {title: effect for effect, (title, _) in film.EVENTS.items()}
        pictures = folder / "titled"
        pictures.mkdir(exist_ok=True)
        for n, (s, _, _) in enumerate(film.frames_of(film.FILMS[name])):
            img = Image.open(folder / "frames" / f"{n:04d}.png").convert("RGB")
            img = img.resize((width, round(img.height * width / img.width)), Image.Resampling.LANCZOS)
            events.under(img, *events.EVENTS[of[s["title"]]]).save(pictures / f"{n:04d}.png", compress_level=1)
    source = ["-framerate", film.FPS, "-i", pictures / "%04d.png"]
    fit = f"scale={width}:-2:flags=lanczos"
    if fps != film.FPS:
        fit = f"fps={fps},{fit}"
    if kind == ".gif":
        # a palette of its own for every scene would flicker at the cuts, one for each picture does not. Not diff_mode=rectangle: see events.py
        run(*source, "-filter_complex", f"{fit},split[a][b];[a]palettegen=stats_mode=single:max_colors=128[p];[b][p]paletteuse=new=1:dither=bayer:bayer_scale=5", "-loop", 0, file)
    elif kind == ".webp":
        # every picture whole (kmax): what WebP leaves out between two of them shows as stains in slow changes
        source, pictures = pictures, []
        for f in sorted(source.glob("*.png")):
            img = Image.open(f).convert("RGB")
            pictures.append(img.resize((width, round(img.height * width / img.width)), Image.Resampling.LANCZOS))
        pictures[0].save(file, save_all=True, append_images=pictures[1:], duration=1000 // film.FPS, loop=0, quality=60, method=4, kmin=0, kmax=1)
    elif kind == ".mp4":
        sound = folder / "sound.wav"
        run(*source, "-i", sound, "-vf", f"{fit},format=yuv420p", "-c:v", "libx264", "-preset", "slow", "-crf", 19, "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", "-shortest", file)
    print(file, round(Path(file).stat().st_size / 1e6, 1), "MB")


if __name__ == "__main__":
    out, name, how, file = Path(sys.argv[1]), *sys.argv[2:5]
    if how.startswith("first"):  # first0.5: half as large
        frames(out, name, scale=float(how[5:] or 1))
    more = sys.argv[5:]
    write(out, name, file, int(more[0]) if more else 1200, float(more[1]) if len(more) > 1 else film.FPS)
