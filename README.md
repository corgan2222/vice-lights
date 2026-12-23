# Vice Lights

**Your PC and your room light up with GTA VI.** Police lights, the sky over Leonida, a heartbeat when you are nearly dead.

[Deutsch](docs/README_DE.md) · [Changelog](CHANGELOG.md) · [Video with sound](docs/media/tour.mp4) · **[Try the effects in your browser](https://corgan2222.github.io/vice-lights/)**

<img src="docs/media/header.webp" width="100%" alt="A desk with a PC, a keyboard and lamps that change with the game: ambilight, audio, explosion, police, low health">

<sub>A rendered room. The lamps and the PC show exactly what the mod sends them; the pictures on the screen are our own, not from the game.</sub>

## In-game event → PC RGB → room lights

Vice Lights reads what happens in GTA VI twenty times a second and answers with light, in two places:

- **Your PC:** keyboard, mouse, fans, memory, strips, monitor, PS5 controller
- **Your room:** lamps, light strips, ceiling lights

<img src="docs/media/hardware.webp" width="100%" alt="Your PC: Corsair iCUE, OpenRGB. Your room: Home Assistant, Philips Hue. All supported hardware: Corsair, DualSense, Razer, Logitech, ROCCAT, ASUS, MSI, SteelSeries, HyperX, NZXT, Cooler Master and many more">

- OpenRGB reaches many more brands, such as Gigabyte, ASRock, Lian Li, Thermaltake, EVGA and Wooting: [list of devices](https://openrgb.org/devices.html)
- Razer also works through Synapse (Razer Chroma), as an experiment

Use only the PC, only the room, or both.

## What you see

**Your screen and your sound**

<table><tr>
  <td align="center"><img src="docs/media/effect-ambilight.webp" width="380" alt="The room turns from sunset pink to sea blue with the screen"><br><b>Ambilight</b><br><sub>takes the colours of your screen</sub></td>
  <td align="center"><img src="docs/media/effect-music.webp" width="380" alt="The lights move to the music"><br><b>Audio</b><br><sub>moves to your sound</sub></td>
</tr></table>

**In-game events**

<table><tr>
  <td align="center"><img src="docs/media/effect-police.webp" width="240" alt="The room flashes red and blue"><br><b>Police</b><br><sub>faster with every star</sub></td>
  <td align="center"><img src="docs/media/effect-shots.webp" width="240" alt="The room flashes with every shot"><br><b>Gunfire</b><br><sub>every shot is a flash</sub></td>
  <td align="center"><img src="docs/media/effect-fire.webp" width="240" alt="Flames move over every light in the room"><br><b>Fire</b><br><sub>when you burn</sub></td>
</tr></table>
<table><tr>
  <td align="center"><img src="docs/media/effect-blast.webp" width="182" alt="The room flashes and glows orange"><br><b>Explosions</b><br><sub>a flash that cools down</sub></td>
  <td align="center"><img src="docs/media/effect-low.webp" width="182" alt="The room pulses in red"><br><b>Low health</b><br><sub>beats like your heart</sub></td>
  <td align="center"><img src="docs/media/effect-storm.webp" width="182" alt="Lightning fills a dark blue room"><br><b>Storm</b><br><sub>rain and lightning</sub></td>
  <td align="center"><img src="docs/media/effect-water.webp" width="182" alt="Slow blue waves run through the room"><br><b>Under water</b><br><sub>waves from wall to wall</sub></td>
</tr></table>

<img src="docs/media/pc.webp" width="330" align="right" alt="The fans, memory, graphics card and strips of a PC in different effects">

More events:

- **You:** hits, death, money, switching between Jason and Lucia
- **World:** time of day, neon nights, wind, snow
- **Driving:** the colours of the radio station, the floor as a speedometer, big jumps, and a warning when the engine gives up
- **In the air:** sky blue with a parachute, or high up in a helicopter or a plane

Every effect has its own switch, and you choose where it plays: PC, ceiling, lamps, floor.

<br clear="right">

## Your game in Home Assistant

**Optional, and already in the mod.** Vice Lights can send your game to Home Assistant, for dashboards and automations.

<table><tr>
  <td align="center"><img src="docs/media/ha-live.webp" width="380" alt="A dashboard in Home Assistant: PC, Lucia, health, engine, wanted level, speed, cash"><br><b>Right now</b><br><sub>wanted level, health, speed, weather</sub></td>
  <td align="center"><img src="docs/media/ha-progress.webp" width="380" alt="A dashboard in Home Assistant: overall, story, activities, discovery and counters"><br><b>Your way to 100 %</b><br><sub>story, vehicles, weapons, animals</sub></td>
</tr></table>

<sub>Home Assistant's own cards, with example values.</sub>

- Home Assistant needs the free integration [PS Export Bridge](https://github.com/corgan2222/ha-ps-export-bridge). Vice Lights finds it by itself
- It asks first. Without your yes nothing is sent, and the lights work the same
- You also play on a PS5? Both fill the same values

## Set it up

You need Windows and GTA VI on a PC runner with VISE or ViceHook.

### 1. Install the mod

Download the `.zip` from the [latest release](https://github.com/corgan2222/vice-lights/releases/latest).

- With a mod manager such as Palm: give it the `.zip`
- By hand: copy what is in the `plugins` folder of the `.zip` to the plugins of your loader
- With `ViceLights.exe`: open it and click **Install** next to your runner

### 2. Open the settings

- Start the game and press **End**. On the page **About**, choose **Open settings**
- The settings open in your browser, at `http://127.0.0.1:47823`. The page comes from the mod: only this PC can see it, and only while the game runs

### 3. Connect your PC

- **Corsair:** open iCUE and allow SDK control in its settings
- **Other brands:** install [OpenRGB](https://openrgb.org). The mod finds it and starts it
- **PS5 controller:** plug it in or pair it, nothing else to do

Under **PC lights** you see every device that was found. **Test** lights up one of them.

<img src="docs/media/connect-pc.webp" width="640" alt="The settings page: the devices of the PC that were found, each with a test button">

### 4. Connect your room

Go to **Room** and choose your way. You need only one of the two.

**Philips Hue**

1. Click **Philips Hue**, then **Search**
2. Press the round button on your Hue bridge. It connects by itself

<img src="docs/media/connect-hue.webp" width="640" alt="The settings page: a Hue bridge was found, and the page waits for its round button">

**Home Assistant**

1. Click **Home Assistant**, then **Find it**, or type its address, such as `http://homeassistant.local:8123`
2. Click **Sign in with Home Assistant** and sign in on its own page. The mod never sees your password

<img src="docs/media/connect-ha.webp" width="640" alt="The settings page: the address of Home Assistant and the button to sign in">

**Then, for both**

3. Tick the lights Vice Lights may use. It leaves all others alone
4. Drag each light to where it is in your room, so that left in the game is left in your room

<img src="docs/media/settings-room.webp" width="640" alt="The settings page: a plan of the room with five lamps around the screen">

### 5. Try it

Under **Effects**, click **Test** next to an effect. Every change counts at once.

<img src="docs/media/settings-effects.webp" width="640" alt="The settings page: effects with a switch, a test button and the places they play on">

## Mod or ViceLights.exe?

**The mod alone is enough.** It runs inside the game and does all the lights. `ViceLights.exe` is an extra program with the same settings.

| | Mod alone | With ViceLights.exe |
|---|---|---|
| All effects on PC and room | yes | yes |
| Settings | in the browser, while the game runs | in a window of their own, at any time |
| Try the effects without the game | no | yes, with a guided tour |
| Install and update | with a mod manager or by hand | one click |
| Get OpenRGB | you install it | one click |
| Lamps after a crash of the game | back at the next start of the game | back at once |

Take the mod alone if you use a mod manager. Take the program as well if you want to set up everything before you play.

## In the game

<img src="docs/media/menu.webp" width="100%" alt="The menu of Vice Lights with switches for equalizer, ambilight and brightness">

<sub>The menu as the mod draws it, over a picture of our own.</sub>

- **End** opens the menu, by keyboard, mouse or controller. You can choose another key
- **Ambilight** and **Equalizer** (audio) are switched on and off here

## Good to know

- Your lamps go back to how they were when you stop playing, and while the pause menu is open
- **No flashes** swaps every flash for a slow fade or nothing at all
- Only reads from the game, contains no game files
- No account, no telemetry. Sound and screen are never recorded
- Programs that fight over the lights, such as Synapse or G HUB, are closed only if you say yes, and started again afterwards

## Something does not light up?

- **Corsair:** open iCUE and allow SDK control in its settings
- **Other brands:** install OpenRGB. The mod finds and starts it; if not, start it with its SDK server switched on
- **Lamps stay as a crash left them:** start the game again or open `ViceLights.exe` once
- **The browser does not open:** type the address that the menu shows

## Build it

- `cargo test --workspace` runs the tests
- `pwsh tools/build.ps1` builds everything into `dist`

## Credits

- [MIT](LICENSE). Grown out of [Keyboard RGB for GTA VI](https://github.com/KrcBulve/gta-vi-keyboard-rgb) by KrcBulve
- Contains Corsair's iCUE SDK (MIT). Icons from [Simple Icons](https://simpleicons.org) (CC0). The logos of Home Assistant, Philips Hue, iCUE and OpenRGB belong to their owners
- Brands belong to their owners. Not affiliated with any of them, nor with Rockstar Games or Take-Two Interactive
