# Changelog

## 0.9.35

- "Cash" in Home Assistant shows the money you carry. It was always 20000 ([#9](https://github.com/corgan2222/vice-lights/issues/9)).
- The effect "Money" now comes when your wallet grows. It read the same wrong number and missed it.
- ViceLights.exe finds Vodka Continued by itself and keeps the mod there up to date.

## 0.9.34

- New: with PS Export Bridge 0.11.0 or newer your PC is a device of its own in Home Assistant, and the dashboard cards made for the PS5 show it as they are: choose "PC" as the device. For that the mod also sends the frame rate, the processor's load, the free space, the names of processor and graphics card and how long the PC has been on, and with an NVIDIA card its temperature, clock, power and fan. As before only to your own Home Assistant, and only after your yes.

## 0.9.33

- New: your game's values in Home Assistant, through the integration PS Export Bridge 0.10.0 or newer: progress on the 100 % list, play time and money, and while you play wanted level, health, speed, weather and more. After the sign-in the mod looks whether the integration is there and asks once. Without a yes nothing is sent. If you also play on a PS5, both fill the same sensors. The switch is on the page "Room".
- New effects: "Engine damage", "In the air" and "Big jump", each with its own switch, places and strength.
- While the pause menu is open the lamps go back to how they were.
- Disconnecting the Hue bridge or signing out of Home Assistant while the lamps play gives them back first. They used to keep the colour of the effect.
- Lamps of a bridge that is no longer connected do not hold up the end of the game any more: closed programs start again about 6 seconds sooner.
- The mod notes the moment the game's window closes at once, so the next start can tell in the log how the last game ended.

## 0.9.32

- The mod does everything on its own now. "Open settings" on the menu's page "About" opens the settings in the browser, served by the mod itself at 127.0.0.1:47823, for this PC only and only while the game runs. ViceLights.exe is an extra: it installs the mod, plays the effects without the game, and puts the lamps back even after a crash.
- When the game's window closes, the mod puts lamps, PC lights and closed programs back itself. What it could not finish, it does at the next start. The next start also says in the log how long that took.
- An installed OpenRGB is found and started by itself when it is switched on in the settings.
- Tour, tests and "Find a device" work from the page while the game runs. A test ends 15 seconds after the page is closed.
- Settings that the mod and the program save at the same time no longer overwrite each other, and a file that is damaged or only half written never replaces the good one: it is put aside.
- "Update" no longer reports an error because of a file that is in use but has not changed.
- "Disconnect" was not translated in the English page.
- The files no longer contain folder names of the computer they were built on.

## 0.9.31

- New, experimental: Razer keyboards, mice, mousepads, headsets, keypads and Chroma Link through Razer Synapse, which stays open. The switch "Razer Chroma" is on the page "PC lights" and is off by default. Synapse does not say which devices are connected, so all kinds are listed.
- With Razer Chroma on, Razer devices that OpenRGB finds as well are left to it, and Synapse is no longer among the programs to close.

## 0.9.30

- Wind and snow join the rain, under the same switch: gusts pass over the lights in a storm, snow brings pale light and flakes. The rain itself is as it was.
- New: "Shots", a short pale flash when you shoot, and "Explosions", a ball of fire when something explodes nearby. Each has its own switch, places and strength. Single shots flash one by one, rapid fire is one steady light instead of flicker. They cover everything else: police lights and heartbeat rest while you shoot.
- When the picture fades to black, every light goes out, and comes back with it.
- New: "Character switch". Teal and pink circle around each other, then Jason's teal or Lucia's pink rises through the room.
- With ViceHook 0.12 or newer the stars, getting in and out of a vehicle, death and a new figure of the player come as its events instead of being asked for. The slow question who the player is comes only when that changed.
- The player's figure is looked up anew after a loading screen and while it seems dead. The one of the loading screen was kept, and the lights could stay red.
- After a change of character the health of the old one was read for up to half a minute.
- The page "About" says "Version" above the version.
- Loaded by ViceHook instead of VISE, the menu had white bars across the whole screen where its key pictures are.

## 0.9.29

- The camera stands still while the menu is open: the game gets no mouse at all then, not even the raw data some runners turn the camera by, and the right stick rests as well.
- The menu shows what to press as pictures: the buttons of a PlayStation or an Xbox controller, keys, or the mouse, whichever was used last.

## 0.9.28

- The mouse really works in the menu: with Windows scaled, its first move sent the pointer into a corner.
- The menu no longer opens and closes over and over: its key is taken from ViceHook's key events alone.
- Esc and the circle (B) close the menu, from everywhere in it. The triangle (Y) or T tries the chosen effect out, as "Test" in ViceLights.exe does; once more, or closing the menu, ends it.

## 0.9.27

- The mouse works in the menu: pointing chooses a line, a page or a place, a left click switches, the wheel goes up and down, a right click closes. It is read by the mod itself: with Windows scaled, the pointer ViceHook tells jumped into a corner.
- Equalizer and ambilight stand at the top of the menu's first page, now called "Mode + light"; the page "Sound + screen" is gone.
- Every message on the screen names the key of the menu.
- The menu's own key closes it, too.

## 0.9.26

- When the game has started, a message names the key of the menu. With ViceHook loaded, this and the other messages show in its corner of the screen, as those of other mods do.

## 0.9.25

- The menu's key is the only key in the game. Pause, ambilight and equalizer have no keys of their own any more: the menu switches them ("Lights on" for the pause).
- A controller no longer opens the menu unless that is chosen in ViceLights.exe: mods that turn the keyboard into a controller opened it by accident.

## 0.9.24

- Where an effect plays can be set in the menu in the game: right on an effect that is on goes over to PC, ceiling, lamps and floor, Enter switches one, left goes back.
- The keys are watched on a thread of their own. Asking Windows for a key took up to 62 ms in the game, and the game stood still for as long.

## 0.9.23

- The keys in the game work every time: the menu's, pause, ambilight and equalizer each worked only once until the game was started again, because their release was never noted.

## 0.9.22

- `ViceLights.exe --update` brings the plugin up to date in every runner that has it; the build does that itself.

## 0.9.21

- The menu opens again after it was closed: a controller button whose release never arrived stayed down for good, and the two buttons that open the menu could not go down a second time.
- Enter during a benchmark no longer begins it anew.

## 0.9.20

- The benchmark on the menu's Debug page runs by itself for a minute, in three parts: every call into the game in every frame, then all but PLAYER_PED_ID, then none. It keeps the times of the frames and of each call, what ViceHook counts for each of its plugins, and whether another way to the player's figure gives the same one. ViceHook runs its plugins' scripts from its own hook on PLAYER_PED_ID, so that call seemed slow.

## 0.9.19

- The menu has a Debug page. While it is open, every call the lights make into the game is measured in every frame and shown with its times, as are the times between the game's frames. Enter measures for 20 seconds and keeps the result with the mods that were loaded; ViceLights.exe lists these measurements under More and shows which mods differ from one to the next.

## 0.9.18

- While the menu is open the game no longer acts on the buttons that work it: no phone, no weapon wheel, no cover. Walking and driving stay.
- Who the player is, is asked twice a minute: that one call into the game took up to 27 ms.

## 0.9.17

- Who the player is, is asked every four seconds and no longer many times a second: that call into the game is slow on some runners.

## 0.9.16

- The player's health, stars and handle are read in ticks of their own, and a slow tick names the call into the game that took longest.

## 0.9.15

- A short word in the game tells when the lights turn to the music (Equalizer), to the screen (Ambilight) or back to the game's world. It can be switched off in the menu and in ViceLights.exe.
- Programs the mod starts are opened through Windows' own shell, as if you had opened them yourself. A launcher that waits for everything the game started no longer shows the game as running after it has closed.
- The words on the game's screen are German on a German system.

## 0.9.14

- The game no longer stutters because of the lights: its values are read a few at a time, not all at once. Every call into the game is costly on some runners.
- While the menu is closed, controller and mouse are asked far less often.

## 0.9.13

- Programs the mod starts from inside the game (OpenRGB, iCUE, the helper that waits for the end of the game) are started on their own. A launcher took them for a part of the game and showed it as still running after it had closed.

## 0.9.12

- The menu in the game works with the mouse where ViceHook is loaded: the wheel chooses, a left click switches, a right click closes. From ViceHook 1.0 a pointer chooses lines and pages.
- The menu in the game works with a controller: both sticks pressed open it, the D-pad or the left stick chooses and changes, A switches, B closes. The buttons that open it can be chosen in ViceLights.exe.
- With ViceHook loaded, the menu takes keys and controller from it, and the game no longer gets them while the menu is open.
- Up and down also reach the row of the pages, where left and right turn them, so the arrows or the D-pad alone reach everything.
- The game no longer stutters now and then because of the lights: its thread waited for the lights' own thread.

## 0.9.11

- The plugin is installed once: in VISE's plugins folder, or in ViceHook's mods folder where there is no VISE. A second copy from an earlier version is taken out with the next update, so the game no longer loads it twice.

## 0.9.10

- A key with Alt, such as Alt+F1, can be set in ViceLights.exe: its window kept the press to itself.

## 0.9.9

- ViceLights.ini beside the plugin holds four lines for a mod manager: the menu's switch and its key, and the switches of the ambilight and the equalizer. The keys of ambilight and equalizer are set in ViceLights.exe.

## 0.9.8

- Keys can be combinations such as Alt+F1. In the settings a key is set by pressing it.
- The menu in the game can be switched off.
- ViceLights.ini beside the plugin now holds only the menu's switch and the keys of the menu, the ambilight and the equalizer, so a mod manager shows just these. All other settings are in ViceLights.exe and in the menu. An older ViceLights.ini is replaced.

## 0.9.7

- A menu in the game switches every effect and sets the brightness: End opens it, the arrow keys choose and change, Q and E turn the pages, Backspace closes it. Its look follows bwcon's HUD Meters. It needs a loader that can draw on its overlay.

## 0.9.6

- The ambilight can be tried out with moving pictures in place of the screen: an orbit and four coloured sides to check where the lamps sit, rainbow, sunset, neon, night drive, ocean, fire, and a show of them all. The settings show what the lights get to see.

## 0.9.5

- Other programs that drive lights (iCUE, ROCCAT Swarm, Razer Synapse, Logitech G HUB, SteelSeries GG, SignalRGB, NZXT CAM) are found while OpenRGB is used. With your consent, asked once for each, they are closed while the game or the settings window is open and started again after that.

## 0.9.4

- OpenRGB can be downloaded from the settings: the newest release from its own project, unpacked and started.
- iCUE is started when it is wanted, installed and does not run.
- The test of a device no longer lights another one when no PS5 controller is connected.
- iCUE and OpenRGB are not started again when the user closes them.

## 0.9.3

- OpenRGB.exe can be chosen in the settings. It is started in the tray with its SDK server on when it does not run.

## 0.9.2

- Testing a device of the PC turns all others dark. "All off" keeps them dark between the tests.

## 0.9.1

- Every device of the PC has a Test button: only that device shows a rainbow, and a white light runs along it.
- The number of lights OpenRGB asks for is taken over from iCUE with one click.
- A click is no longer lost while a test plays.

## 0.9.0

- Philips Hue without Home Assistant: the settings find the bridge, you press its button, and choose your lights.
- The room is reached through Home Assistant or through Hue, never both at once. Each keeps its own choice of lights.
- OpenRGB: controllers it knows no lights of are listed, and you enter how many are connected.
- OpenRGB started again, or with other devices, is noticed within seconds.
- With OpenRGB alone, the settings say so when iCUE still holds on to Corsair devices.

## 0.8.0

- You choose for each effect where it plays: PC, ceiling, lamps, floor. Your settings from before carry over.
- The PC's lights are used one by one: moving patterns for every effect, and colours as the eye sees them.
- Hits and lightning are clear to see: brighter, a little longer, and no lamp misses one.
- The PC's devices are listed by where they come from, and each can be switched off.
- Choose between iCUE, OpenRGB or both. A device both know is used only once.
- One Ambilight and one equalizer instead of three switches each.

## 0.7.0

- Every effect has a Test button that plays it over and over, and shows where it plays: PC, ceiling, lamps, floor.
- Shades and soft edges on the PC's lights instead of one full colour. Can be switched off.
- Three more brightness controls: the PC's lights, everything while nothing happens, and the ambilight.
- Keys in the game for the ambilight (Page Up) and the equalizer (Page Down). A short word on the screen says
  what was switched.
- The lights of the room can be switched off without signing out.
- The settings page says it plainly when only the PC's lights or only the room take part.

## 0.6.0

- Vice Lights is a native mod now: one plugin for VISE and ViceHook. Python is no longer needed on Windows.
- It lies in the runner's `plugins` folder, so mod managers can install it, and starts and ends with the game.
- `ViceLights.exe` is only for setting up: installing the mod, signing in to Home Assistant, choosing lights and
  trying the effects. It also puts the room's lights back when the game closes.
- The effects can be changed in `ViceLights.ini` too, also while you play.
- The pause key can be chosen. It is Pause now, because F4 opens ViceMenu.
- iCUE and OpenRGB are found when they are started later than the game.
- The sign-in for Home Assistant is kept encrypted for your Windows account.
- For now the native version is for Windows only. Linux keeps the Python version.

## 0.5.0

- The equalizer uses the shape of each device: a keyboard, memory and other devices with rows show bars that
  rise from the bottom, bass on the left and treble on the right. Strips and fans show the bands by brightness.
- With the ambilight a keyboard shows the whole picture of the screen.
- You choose which screen the ambilight reads.

## 0.4.0

- Ambilight: the lights show the colours at the edges of your main screen. Off by default, with one switch
  for the PC and one for the room. Windows only for now.
- The settings page shows live what every place in the room and every PC device is doing, with an icon in
  the light's colour. During the tour each scene says what it does.
- A picture of the room, seen from your chair: drag each light to where it is.
- "Try it now" plays a minute of the equalizer or the ambilight without the game.

## 0.3.0

- A PS5 controller's light bar and its five small lights join the PC's lights, on USB and Bluetooth.
  Rumble and triggers stay the game's. It has its own switch under PC lights.
- The equalizer has one switch for the PC and one for the room.

## 0.2.0

- Sound mode: while the radio plays in a vehicle or music with a steady bass plays indoors, the lights become
  a graphic equalizer. On by default, with its own switches.
- After signing in to Home Assistant you tick the lights the mod may use; no other light is listed or touched.
- A second package for Windows brings Python with it.
- The pause key is F4.
- The settings page no longer opens with a notice about flashing light; "No flashes" is under Effects.

## 0.1.0

First version as Vice Lights.

- One game script instead of two, with F4 to pause the lights.
- A settings page in the browser, in English and German.
- Room lights through Home Assistant: sign in on Home Assistant's own page, give each light its place in
  the room. The lights are put back when you stop playing.
- PC lights through iCUE and OpenRGB, found by themselves. RGB hardware that cannot be reached yet is named.
- Every effect has its own switch. "No flashes" for people who are sensitive to flashing light.
- One click installs the game script into VODKA and larp.
- Windows and Linux.
