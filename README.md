# Vice Lights

Your room and your PC light up with single-player GTA VI: police lights, the sky over Leonida on your
ceiling, a heartbeat when you are nearly dead.

**[Deutsche Anleitung](docs/README_DE.md)**


## What it does

| In the game | PC lights | Room lights |
|---|---|---|
| Wanted | Left and right swap red and blue, faster with more stars | The two lamps beside the screen; from 3 stars the ceiling, from 5 the floor |
| Low health | Pulses red | A heartbeat, the room goes dark red |
| Taking a hit | Amber flash | Amber flash |
| Cops lost | Green fade | A green wave from the floor to the ceiling |
| Wasted | Dark red | The room goes out, the ceiling sinks away |
| Money | | Gold |
| Time of day, rain, lightning, indoors | | The sky on the ceiling |
| Night | | Neon: pink on the left, cyan on the right |
| Driving | | Radio station colours, the floor is the speedometer |
| Swimming, diving, fire, focus | | Their own looks |
| Music: the radio in a vehicle, a club | A graphic equalizer across each device | Bass on the floor, the stereo sides on the lamps, treble on the ceiling |

Every effect has its own switch. With "Show the room's colours too", the PC's lights follow the room
instead of only reacting to police, health and hits.

## What you need

- GTA VI on a PC runner with [VISE](https://github.com/letilav0/VISE): VODKA or larp
- With the small package: [Python](https://www.python.org/downloads/) 3.9 or newer (on Windows, tick
  "Add python.exe to PATH"). The Windows package "with Python" brings its own.
- For PC lights: Corsair devices with [iCUE](https://www.corsair.com/icue) on Windows, or
  [OpenRGB](https://openrgb.org) with its SDK server switched on (Windows and Linux, most brands). A PS5 controller needs neither
- For room lights: [Home Assistant](https://www.home-assistant.io) with lights that have colour

PC lights and room lights are each optional. The mod only reads from the game.

## Install

1. Download one of the two packages and extract it, anywhere:
   - `ViceLights-<version>-windows-with-python.zip`: for Windows, nothing else to install.
   - `ViceLights-<version>.zip`: small, for Windows and Linux, needs Python on your computer.
2. **Windows:** double-click `install.cmd`. **Linux:** run `./install.sh`.

That puts the game script into every runner it finds and opens the settings page in your browser. There you:

- see which lights of your PC were found and which can be controlled,
- sign in to Home Assistant (on Home Assistant's own page; the mod never sees your password), tick the lights
  the mod may use and give each its place in the room: ceiling, left, right, floor,
- switch effects on and off, and try everything with the **Tour**, without the game.

Later, start `Vice Lights.cmd` before you play, or switch on **Start with the computer**: the mod then
waits for the game and needs next to nothing meanwhile. In the game, **F4** pauses and resumes the lights.

## Good to know

- Before the mod touches a room light, Home Assistant remembers how it was. The lights go back when you
  stop playing, quit the mod or switch it off, and after a crash at the next start.
- **No flashes** turns every flash into a slow fade, for people who are sensitive to flashing light.
- Sound mode listens to what your computer plays, only while the radio is on in a vehicle or you are indoors.
  Each moment of sound becomes a few numbers for the lights and is dropped; nothing is recorded.
  The equalizer has one switch for the PC and one for the room.
- The ambilight reads coarse colours from the edges of the screen you choose, about five times a second, only
  while it is switched on and the game runs. Nothing is kept. It needs Windows, and a game that runs in a
  window or borderless.
- A PS5 controller shows the bass on its light bar and the music on its five small lights. When nothing
  happens it is blue. On Linux the controller must be writable for you, which Steam's udev rules arrange.
- A room light you switch off while you play stays off until the next game.
- The settings page runs on your computer only (`127.0.0.1`). Settings are in one file:
  `%APPDATA%\ViceLights\config.json` on Windows, `~/.config/vice-lights/config.json` on Linux. It holds the
  sign-in for Home Assistant; **Sign out** removes it there and here.
- The mod sends nothing to the internet. It talks to the game's folder, iCUE, OpenRGB and your Home Assistant.
- Devices that are listed as "found, but not controllable yet" have lights, but neither iCUE nor OpenRGB
  reaches them right now. The page says what to start.

## Troubleshooting

| Problem | Try |
|---|---|
| "Waiting for the game" although you play | Check `vise.log` beside the runner's `.exe` for lines starting with `vice-lights`. If there are none, VISE is not loading the script: press **Install** on the settings page again. |
| No Corsair device is listed | Open iCUE and allow SDK control in its settings. Run iCUE and Vice Lights the same way: both normally, or both as administrator. |
| A device of another brand is not controlled | Install OpenRGB, start it, switch on its SDK server, then press **Look again**. |
| "Home Assistant refused the sign-in" | Sign out and in again. With a token: make a new long-lived token in your Home Assistant profile. |
| The lights stay as the game left them | Start Vice Lights once: it puts them back. |

## For developers

```
game/vice-lights.luau    the VISE script: publishes 17 values through vise.storage
vice_lights/game.py      finds runners, installs the script, reads its values
vice_lights/effects.py   values -> colours; knows no hardware
vice_lights/devices.py   iCUE, OpenRGB, PS5 controller, USB detection
vice_lights/ha.py        Home Assistant: sign-in, lights, sending
vice_lights/web.py       the settings page's server
```

Tests: `python -m unittest discover -s tests -t .` and `python -m vice_lights --check`. The game script's
tests run with VISE's offline tester: `vise-mod-test game --tests tests`.

## Credits and licence

[MIT](LICENSE). Grown out of [Keyboard RGB for GTA VI](https://github.com/KrcBulve/gta-vi-keyboard-rgb) by
KrcBulve, whose police, health and hit effects for Corsair keyboards are still in here.

The Windows package "with Python" contains Python (PSF licence, `python/LICENSE.txt`) and Corsair's
`cuesdk` (MIT, its licence is beside it).

Not affiliated with Corsair, OpenRGB, Home Assistant, VISE, Rockstar Games or Take-Two Interactive.
Contains no game files.
