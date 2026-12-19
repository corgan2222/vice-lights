# Vice Lights

Dein Raum und dein PC leuchten zum Einzelspieler von GTA VI: Polizeilicht, der Himmel über Leonida an
deiner Decke, ein Herzschlag, wenn du fast tot bist.


## Was er macht

| Im Spiel | PC-Beleuchtung | Raumlicht |
|---|---|---|
| Gesucht | Links und rechts wechseln Rot und Blau, schneller mit mehr Sternen | Die zwei Lampen neben dem Bildschirm; ab 3 Sternen die Decke, ab 5 der Boden |
| Wenig Gesundheit | Pulsiert rot | Ein Herzschlag, der Raum wird dunkelrot |
| Treffer | Bernsteinfarbener Blitz | Bernsteinfarbener Blitz |
| Polizei abgehängt | Grün, klingt ab | Eine grüne Welle vom Boden zur Decke |
| Wasted | Dunkelrot | Der Raum geht aus, die Decke versinkt |
| Geld | | Gold |
| Tageszeit, Regen, Blitze, drinnen | | Der Himmel an der Decke |
| Nacht | | Neon: Pink links, Cyan rechts |
| Fahren | | Farben des Radiosenders, der Boden ist der Tacho |
| Schwimmen, Tauchen, Feuer, Fokus | | Eigene Stimmungen |
| Musik: Radio im Fahrzeug, ein Club | Ein grafischer Equalizer über jedes Gerät | Bass am Boden, die Stereoseiten auf den Lampen, Höhen an der Decke |

Jeder Effekt hat einen eigenen Schalter. Mit „Auch die Farben des Raums zeigen“ folgt die
PC-Beleuchtung dem Raum, statt nur auf Polizei, Gesundheit und Treffer zu reagieren.

## Was du brauchst

- GTA VI auf einem PC-Runner mit [VISE](https://github.com/letilav0/VISE): VODKA oder larp
- Mit dem kleinen Paket: [Python](https://www.python.org/downloads/) 3.9 oder neuer (unter Windows beim
  Einrichten „Add python.exe to PATH“ ankreuzen). Das Windows-Paket „with Python“ bringt sein eigenes mit.
- Für die PC-Beleuchtung: Corsair-Geräte mit [iCUE](https://www.corsair.com/icue) unter Windows oder
  [OpenRGB](https://openrgb.org) mit eingeschaltetem SDK-Server (Windows und Linux, die meisten Marken). Ein PS5-Controller braucht keins von beiden
- Für das Raumlicht: [Home Assistant](https://www.home-assistant.io) mit farbigen Lichtern

PC-Beleuchtung und Raumlicht sind jeweils freiwillig. Der Mod liest nur aus dem Spiel.

## Installieren

1. Lade eines der zwei Pakete herunter und entpacke es an einen beliebigen Ort:
   - `ViceLights-<Version>-windows-with-python.zip`: für Windows, sonst ist nichts zu installieren.
   - `ViceLights-<Version>.zip`: klein, für Windows und Linux, braucht Python auf deinem Computer.
2. **Windows:** Doppelklick auf `install.cmd`. **Linux:** `./install.sh` ausführen.

Das legt das Spielskript in jeden gefundenen Runner und öffnet die Einstellseite im Browser. Dort

- siehst du, welche Lichter deines PCs gefunden wurden und welche steuerbar sind,
- meldest du dich bei Home Assistant an (auf der Seite von Home Assistant selbst; der Mod sieht dein
  Passwort nie), kreuzt die Lichter an, die der Mod benutzen darf, und gibst jedem seinen Platz im Raum:
  Decke, links, rechts, Boden,
- schaltest du Effekte ein und aus und probierst alles mit dem **Rundgang** aus, ohne das Spiel.

Später startest du vor dem Spielen `Vice Lights.cmd`, oder du schaltest **Mit dem Computer starten** ein.
Dann wartet der Mod auf das Spiel und braucht bis dahin so gut wie nichts. Im Spiel hält **F4** die
Lichter an und setzt sie fort.

## Gut zu wissen

- Bevor der Mod ein Raumlicht anfasst, merkt sich Home Assistant dessen Zustand. Die Lichter kommen
  zurück, wenn du aufhörst zu spielen, den Mod beendest oder ausschaltest, und nach einem Absturz beim
  nächsten Start.
- **Ohne Blitze** macht aus jedem Blitz einen langsamen Übergang, für Menschen, denen Blinklicht nicht bekommt.
- Der Sound-Modus hört mit, was dein Computer abspielt, und nur, solange im Fahrzeug das Radio läuft oder du
  drinnen bist. Jeder Moment wird zu ein paar Zahlen für die Lichter und dann verworfen; nichts wird aufgenommen.
  Der Equalizer hat einen Schalter für den PC und einen für den Raum.
- Das Ambilight liest grobe Farben von den Rändern des Bildschirms, den du wählst, etwa fünfmal je Sekunde, und nur,
  solange es eingeschaltet ist und das Spiel läuft. Nichts wird behalten. Es braucht Windows und ein Spiel,
  das im Fenster oder randlos läuft.
- Ein PS5-Controller zeigt den Bass auf seiner Lichtleiste und die Musik auf seinen fünf kleinen Lichtern.
  Passiert nichts, leuchtet er blau. Unter Linux musst du auf den Controller schreiben dürfen; die
  udev-Regeln von Steam sorgen dafür.
- Ein Raumlicht, das du beim Spielen ausschaltest, bleibt bis zum nächsten Spiel aus.
- Die Einstellseite läuft nur auf deinem Computer (`127.0.0.1`). Die Einstellungen stehen in einer Datei:
  `%APPDATA%\ViceLights\config.json` unter Windows, `~/.config/vice-lights/config.json` unter Linux. Darin
  steht auch die Anmeldung bei Home Assistant; **Abmelden** entfernt sie dort und hier.
- Der Mod schickt nichts ins Internet. Er spricht mit dem Spielordner, iCUE, OpenRGB und deinem
  Home Assistant.
- Geräte unter „gefunden, aber noch nicht steuerbar“ haben Lichter, werden aber gerade weder von iCUE
  noch von OpenRGB erreicht. Die Seite sagt, was du starten musst.

## Wenn etwas nicht geht

| Problem | Versuch |
|---|---|
| „Wartet auf das Spiel“, obwohl du spielst | Sieh in `vise.log` neben der `.exe` des Runners nach Zeilen, die mit `vice-lights` beginnen. Gibt es keine, lädt VISE das Skript nicht: Drück auf der Einstellseite noch einmal **Installieren**. |
| Kein Corsair-Gerät in der Liste | Öffne iCUE und erlaube in seinen Einstellungen die SDK-Steuerung. Starte iCUE und Vice Lights auf dieselbe Art: beide normal oder beide als Administrator. |
| Ein Gerät einer anderen Marke wird nicht gesteuert | Installiere OpenRGB, starte es, schalte den SDK-Server ein und drück dann **Neu suchen**. |
| „Home Assistant hat die Anmeldung abgelehnt“ | Melde dich ab und wieder an. Mit Token: Erstelle in deinem Home-Assistant-Profil ein neues langlebiges Token. |
| Die Lichter bleiben so, wie das Spiel sie hinterlassen hat | Starte Vice Lights einmal: Es stellt sie zurück. |

## Dank und Lizenz

[MIT](../LICENSE). Entstanden aus [Keyboard RGB for GTA VI](https://github.com/KrcBulve/gta-vi-keyboard-rgb)
von KrcBulve; dessen Polizei-, Gesundheits- und Treffereffekte für Corsair-Tastaturen stecken weiter darin.

Keine Verbindung zu Corsair, OpenRGB, Home Assistant, VISE, Rockstar Games oder Take-Two Interactive.
Enthält keine Spieldateien.
