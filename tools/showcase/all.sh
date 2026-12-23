#!/bin/sh
# Makes every picture and film of docs/media, about an hour. Run from the project folder, in Git Bash.
# Needs Blender 5 with an NVIDIA card, ffmpeg, and a Python with numpy, opencv-python and Pillow.
# demo.sh makes the page to try the effects from the same renders.
# Renders that exist already are kept: delete target/showcase/<view> after a change to scene.py, and
# target/showcase/game/<scene> after one to game.py.
set -e
BLENDER=${BLENDER:-blender} PYTHON=${PYTHON:-python}
OUT=$PWD/target/showcase MEDIA=docs/media
command -v cygpath >/dev/null && OUT=$(cygpath -m "$OUT")
export OPENBLAS_NUM_THREADS=8 OMP_NUM_THREADS=8
mkdir -p "$OUT/gif" $MEDIA  # the GIFs are for sites that take nothing else: too large for the repository

cargo build --release -p vice-lights-engine --example showcase
for view in desk room pc; do "$BLENDER" -b --factory-startup -P tools/showcase/scene.py -- "$OUT" $view lights; done
for clip in sunset music police blast low storm water fire shots; do "$BLENDER" -b --factory-startup -P tools/showcase/game.py -- "$OUT" $clip; done

publish() { "$PYTHON" tools/showcase/publish.py "$OUT" "$@"; }
"$PYTHON" tools/showcase/stills.py "$OUT" $MEDIA again
publish header first $MEDIA/header.webp 1200
publish header again "$OUT"/gif/header.gif 720 10
"$PYTHON" tools/showcase/banner.py "$OUT" $MEDIA/portwatch-banner.webp 56
publish pc first $MEDIA/pc.webp 560
publish pc again "$OUT"/gif/pc.gif 480 10
for effect in ambilight music police blast low storm water fire shots; do
  publish room-$effect first0.65 $MEDIA/effect-$effect.webp 560
  publish room-$effect again "$OUT"/gif/effect-$effect.gif 480 10
done
# in-game event -> PC RGB -> room lights, with the logos
for effect in ambilight music police shots fire blast low storm water; do
  "$PYTHON" tools/showcase/events.py "$OUT" $effect frames
  for layout in band story; do "$PYTHON" tools/showcase/events.py "$OUT" $effect $layout "$OUT/gif/$layout-$effect.gif" 800; done
done
publish tour first $MEDIA/tour.mp4 1280
publish tour again "$OUT"/gif/tour.gif 640 10
publish tour again "$OUT"/gif/tour-small.gif 400 7  # for sites that take 10 MB at most
