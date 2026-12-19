#!/bin/sh
# Vice Lights: one command. Puts the game script into every runner with VISE and opens the settings page.
# PC lights on Linux go through OpenRGB; start it with its SDK server switched on.
set -e
cd "$(dirname "$0")"
command -v python3 >/dev/null || { echo "Vice Lights needs Python 3.9 or newer (python3)."; exit 1; }
python3 -m vice_lights --install || echo "You can add your runner's folder on the settings page."
exec python3 -m vice_lights
