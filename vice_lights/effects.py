"""Turns the state of the game into light: a colour for each light of the PC, a look for each place in the room.
Knows nothing of iCUE, OpenRGB or Home Assistant. Every effect can be switched off in the settings (`fx`)."""
import colorsys
import math
import random
from collections import namedtuple

from .game import NO_GAME

FPS = 20
HEALTH_FLOOR = 0        # raw health value that means "dead"
HIT_FRACTION = 0.03     # losing this much health in one sample counts as a hit
POLICE_MAX_HZ = 2.0     # red/blue cycles per second on the PC at 6 stars; never 3 or more (seizure risk)

RED, BLUE, GOLD, GREEN, AMBER = (255, 0, 0), (0, 0, 255), (255, 170, 20), (0, 255, 60), (255, 110, 0)
CLEAR = (0, 0, 0, 0)    # transparent: the device's own lighting shows through

# x is 0.0 (left edge) to 1.0 (right edge) and y 0.0 (top) to 1.0 (bottom) of its device, `dev`
Led = namedtuple("Led", "id x y dev", defaults=(0.5, 0))
# What a room light should show. `effect` names one the lamp plays by itself, where it has it.
Look = namedtuple("Look", "color level seconds effect", defaults=(None,))

# hour, colour and brightness of the sky; the hours between are blended
DAY = [(0, (10, 20, 110), 45), (5, (40, 30, 140), 55), (6.5, (255, 110, 60), 130), (8, (255, 200, 150), 190),
       (12, (200, 225, 255), 235), (17, (255, 205, 140), 205), (19, (255, 85, 40), 180), (20, (255, 25, 130), 150),
       (21, (120, 20, 210), 100), (22.5, (20, 20, 130), 55), (24, (10, 20, 110), 45)]


def mix(a, b, k):
    return tuple(round(x + (y - x) * k) for x, y in zip(a, b))


def hue(h, s=1.0):
    return tuple(round(255 * c) for c in colorsys.hsv_to_rgb(h % 1.0, s, 1.0))


def sky(hour):
    for (h0, c0, b0), (h1, c1, b1) in zip(DAY, DAY[1:]):
        if h0 <= hour <= h1:
            k = (hour - h0) / (h1 - h0)
            return mix(c0, c1, k), round(b0 + (b1 - b0) * k)
    return DAY[0][1], DAY[0][2]


class Alerts:
    """What happens to the player, the same for the PC and the room: police, health, hits, escapes, death."""

    def __init__(self):
        self.prev = NO_GAME
        self.peak = 0
        self.hit_at = self.escaped_at = self.dead_at = self.cash_at = -math.inf
        self.cash = None
        self.phase = 0.0
        self.last_t = None

    def health_ratio(self, g):
        """0.0 to 1.0, or None if health is unknown."""
        if g.health < 0:
            return None
        self.peak = max(self.peak, g.health)
        full = g.max_health if g.max_health > HEALTH_FLOOR else self.peak
        if full <= HEALTH_FLOOR:
            return None
        return max(0.0, min(1.0, (g.health - HEALTH_FLOOR) / (full - HEALTH_FLOOR)))

    def update(self, g, t, fx):
        """The name of what is going on, for the status line. Call once a frame."""
        dt = 0.0 if self.last_t is None else t - self.last_t
        self.last_t = t
        before, ratio = self.health_ratio(self.prev), self.health_ratio(g)
        if before is not None and ratio is not None and before - ratio >= HIT_FRACTION and t - self.hit_at > 0.6:
            self.hit_at = t  # at most one flash in 0.6 s, also under automatic fire
        if self.prev.wanted > 0 and g.wanted == 0 and ratio:
            self.escaped_at = t
        if ratio == 0.0 and self.health_ratio(self.prev) != 0.0:
            self.dead_at = t
        if g.cash >= 0:
            if self.cash is not None and g.cash > self.cash:
                self.cash_at = t
            self.cash = g.cash
        self.prev = g
        self.ratio = ratio
        self.dead = fx["dead"] and ratio == 0.0
        self.low = fx["low_health"] and ratio is not None and 0.0 < ratio < fx["low_health_percent"] / 100
        self.stars = g.wanted if fx["police"] else 0
        self.hit = fx["hit"] and not fx["calm"] and t - self.hit_at < 0.3
        self.escaped = fx["escaped"] and t - self.escaped_at < 3.0
        self.got_cash = fx["cash"] and t - self.cash_at < 1.5
        if self.stars:
            # Accumulate phase so a star change alters speed without a jump.
            self.phase += dt * min(POLICE_MAX_HZ, 0.8 + 0.2 * self.stars) * (0.4 if fx["calm"] else 1.0)
        if self.dead:
            return "dead"
        if self.hit:
            return "hit"
        if self.stars:
            return f"police x{self.stars}" + (" + low health" if self.low else "")
        return "low health" if self.low else "escaped" if self.escaped else "money" if self.got_cash else "normal"

    def pc(self, t, leds, fx, base=None):
        """A colour (r, g, b, a) for each light of the PC. `base` is what shows when nothing happens."""
        n = len(leds)
        quiet = base or [CLEAR] * n
        if self.dead:
            return [(120, 0, 0, 255)] * n
        if self.hit:
            alpha = int(255 * (1 - (t - self.hit_at) / 0.3))
            return [(*AMBER, alpha)] * n if not base else [(*mix(b[:3], AMBER, alpha / 255), 255) for b in base]
        rate = 0.5 if fx["calm"] else 1.1
        pulse = (int(60 + 195 * (0.5 + 0.5 * math.sin(2 * math.pi * rate * t))), 0, 0, 255)
        if self.stars:
            if fx["calm"]:  # a slow fade between the two colours instead of a hard swap
                k = 0.5 + 0.5 * math.sin(2 * math.pi * self.phase)
                return [pulse if self.low and 1 / 3 < led.x < 2 / 3 else
                        (*mix(RED, BLUE, k if led.x < 0.5 else 1 - k), 255) for led in leds]
            swap = self.phase % 1.0 >= 0.5
            return [pulse if self.low and 1 / 3 < led.x < 2 / 3 else  # centre shows health, sides show police
                    (*(RED if (led.x < 0.5) != swap else BLUE), 255) for led in leds]
        if self.low:
            return [pulse] * n
        if self.escaped and t - self.escaped_at < 1.5:
            alpha = int(255 * (1 - (t - self.escaped_at) / 1.5))
            return [(*GREEN, alpha)] * n if not base else [(*mix(b[:3], GREEN, alpha / 255), 255) for b in base]
        return quiet


def sound_wanted(g, fx):
    """Whether it is worth listening: the radio is on in a vehicle, or the player is indoors."""
    return fx["sound"] and (fx["sound_pc"] or fx["sound_room"]) and ((fx["sound_radio"] and g.vehicle == 1 and g.radio > 0) or (fx["sound_indoors"] and g.interior > 0))


def sound_on(g, fx, levels, t):
    """Whether the lights dance right now. Indoors only a steady bass counts: a shop's hum is not a club."""
    if not levels or not sound_wanted(g, fx):
        return False
    if fx["sound_radio"] and g.vehicle == 1 and g.radio > 0:
        return levels.music_for(t) > 0.3
    return levels.music_for(t) > 3.0 and levels.thump > 0.3


def sound_hue(g, t):
    """The colour the equalizer starts from: the station's own, or one that wanders slowly in a club."""
    return (g.radio % 360) / 360 if g.vehicle == 1 and g.radio > 0 else (t / 40) % 1.0


_tall = (None, 0, frozenset())


def tall(leds):
    """The devices whose lights lie in rows above each other, like a keyboard: they can show a picture."""
    global _tall
    if _tall[0] is not leds or _tall[1] != len(leds):
        rows = {}
        for led in leds:
            rows.setdefault(led.dev, set()).add(round(led.y, 1))
        _tall = (leds, len(leds), frozenset(dev for dev, ys in rows.items() if len(ys) >= 4))
    return _tall[2]


def pc_sound(levels, leds, g, t):
    """A graphic equalizer on each device: bass on the left, treble on the right. A device with rows, like
    a keyboard, shows bars that rise from its bottom edge; a strip shows each band by its brightness."""
    h = sound_hue(g, t)
    bars = tall(leds)
    out = []
    for led in leds:
        band = min(len(levels.bands) - 1, int(led.x * len(levels.bands)))
        level = levels.bands[band]
        if led.dev in bars:
            strength = 1.0 if (1 - led.y) * 0.9 < level else 0.06
        else:
            strength = 0.12 + 0.88 * level
        out.append((*mix((0, 0, 0), hue(h + band * 0.09), strength), 255))
    return out


def vivid(cells):
    """(colour at full strength, brightness 0.0 to 1.0) of a part of the screen."""
    n = len(cells) or 1
    r, g, b = (sum(c[i] for c in cells) / n for i in range(3))
    top, grey = max(r, g, b), (r + g + b) / 3
    if top < 8:
        return (20, 20, 40), 0.0
    strong = [max(0.0, grey + (c - grey) * 1.5) for c in (r, g, b)]  # a screen's average is paler than it looks
    scale = 255 / max(strong)
    return tuple(min(255, round(c * scale)) for c in strong), top / 255


def screen_looks(grid):
    """The room as an ambilight: each place shows the edge of the screen it sits at."""
    rows, columns = len(grid), len(grid[0])
    edge_rows, edge_columns = max(1, rows // 3), max(1, columns // 3)
    parts = {"sky": [c for row in grid[:edge_rows] for c in row], "floor": [c for row in grid[-edge_rows:] for c in row],
             "left": [c for row in grid for c in row[:edge_columns]], "right": [c for row in grid for c in row[-edge_columns:]]}
    looks = {}
    for place, cells in parts.items():
        color, strength = vivid(cells)
        looks[place] = Look(color, 12 + 43 * round(5 * strength), 0.4)  # in steps: a still picture sends nothing
    return looks


def pc_screen(grid, leds):
    """The screen on the PC's lights: a device with rows, like a keyboard, shows the whole picture, a strip
    the lower half of the screen from left to right."""
    rows, columns = len(grid), len(grid[0])
    lower = grid[rows // 2:]
    shade = lambda cells: mix((0, 0, 0), *vivid(cells))
    strip = [shade([row[x] for row in lower]) for x in range(columns)]
    picture = [[shade([cell]) for cell in row] for row in grid]
    whole = tall(leds)
    out = []
    for led in leds:
        x = min(columns - 1, int(led.x * columns))
        out.append((*(picture[min(rows - 1, int(led.y * rows))][x] if led.dev in whole else strip[x]), 255))
    return out


class Director:
    """A look for each place in the room: sky (ceiling), left, right, floor. A place that is missing from the
    answer is not ours right now and gets its own light back."""

    def __init__(self):
        self.bolt_at = -math.inf
        self.next_bolt = 0.0

    def look(self, alerts, g, t, fx, levels=None, screen=None):
        if alerts.dead:  # WASTED: the room goes out, only the ceiling is left and sinks away
            faded = t - alerts.dead_at > 2.5
            dark = Look(RED, 1, 1.0)
            return {"sky": Look((150, 0, 0), 20 if faded else 160, 2.5 if faded else 0.2),
                    "left": dark, "right": dark, "floor": dark}
        if fx["sound_room"] and sound_on(g, fx, levels, t):
            looks = self.sound(levels, g, t, fx)
        elif screen and fx["ambilight"] and fx["ambilight_room"]:
            looks = screen_looks(screen)
        else:
            looks = self.surroundings(g, t, fx)
        if fx["fire"] and g.fire == 1:
            flicker = Look(mix((255, 60, 0), (255, 150, 20), 0.5 + 0.5 * math.sin(int(t / 0.6) * 2.4)), 220, 0.5, "fire")
            looks.update({"sky": Look((255, 70, 0), 200, 0.4), "floor": Look((255, 30, 0), 200, 0.4),
                          "left": flicker, "right": flicker})
        if alerts.stars or (fx["police"] and g.siren == 1):
            looks.update(self.police(alerts.stars, t, fx))
        if alerts.low:  # a heartbeat: the lamps beat, the rest of the room goes dark red
            beat = t % (2.4 if fx["calm"] else 1.2) < (1.2 if fx["calm"] else 0.5)
            lamp = Look(RED, 230 if beat else 40, 1.0 if fx["calm"] else 0.3)
            looks.update({"left": lamp, "right": lamp})
            if not alerts.stars:
                looks.update({"sky": Look((120, 0, 0), 50, 1.0), "floor": Look((120, 0, 0), 60, 1.0)})
        if alerts.hit:
            looks.update({"left": Look(AMBER, 255, 0.0), "right": Look(AMBER, 255, 0.0)})
        elif alerts.got_cash and not alerts.stars:
            looks.update({place: Look(GOLD, 255, 0.2) for place in ("left", "right", "floor")})
        wave = t - alerts.escaped_at  # cops lost: a green wave from the floor to the ceiling
        if alerts.escaped:
            for place, start in (("floor", 0.0), ("left", 0.5), ("right", 0.5), ("sky", 1.0)):
                if start <= wave < start + 1.8:
                    looks[place] = Look(GREEN, 220, 0.4)
        return looks

    def sound(self, levels, g, t, fx):
        """The room as an equalizer: bass on the floor, the two stereo sides on the lamps, treble on the ceiling."""
        h = sound_hue(g, t)
        fade = 0.6 if fx["calm"] else 0.1
        step = lambda level: 40 + 43 * round(5 * min(1.0, level))  # six steps: small changes send nothing
        bass, treble = max(levels.bands[:2]), sum(levels.bands[5:]) / 3
        return {"floor": Look(hue(h), step(bass), fade),
                "left": Look(hue(h + 0.3), step(max(levels.left, levels.bands[3])), fade),
                "right": Look(hue(h + 0.6), step(max(levels.right, levels.bands[4])), fade),
                "sky": Look(hue(h + 0.45), step(treble) * 0.8, fade * 2)}

    def police(self, stars, t, fx):
        # 1-2 stars: the two lamps; 3-4: the ceiling joins in; 5-6: the floor as well. Slower with few stars.
        step = fx["police_seconds"] * (1.6 if stars < 3 else 1.0) * (3.0 if fx["calm"] else 1.0)
        a, b = (RED, BLUE) if int(t / step) % 2 else (BLUE, RED)
        fade = step * 0.8 if fx["calm"] else 0.0
        looks = {"left": Look(a, 255, fade), "right": Look(b, 255, fade)}
        if stars >= 3:
            looks["sky"] = Look(b, 200, fade or 0.1)
        if stars >= 5:
            looks["floor"] = Look(a, 220, fade or 0.1)
        return looks

    def surroundings(self, g, t, fx):
        hour = max(0, g.hour) + max(0, g.minute) / 60
        color, level = sky(hour)
        night = not 6.5 <= hour < 19.5
        rain = max(0, min(100, g.rain)) / 100 if fx["rain"] else 0.0
        color, level = mix(color, (50, 80, 170), 0.8 * rain), level * (1 - 0.5 * rain)
        if fx["water"] and (g.under == 1 or g.swim == 1):  # slow waves, darker and deeper below the surface
            base = (0, 40, 255) if g.under == 1 else (0, 190, 220)
            top = 110 if g.under == 1 else 190
            looks = {}
            for i, place in enumerate(("floor", "left", "right", "sky")):
                wave = 0.5 + 0.5 * math.sin(int(t / 2) * 1.6 + i * 1.6)
                looks[place] = Look(mix(base, (0, 255, 200), 0.35 * wave), top * (0.5 + 0.5 * wave), 2.0)
            return looks
        if fx["focus"] and g.focus == 1:  # time slows down
            return {"sky": Look((90, 0, 255), 120, 0.4), "floor": Look((90, 0, 255), 80, 0.4),
                    "left": Look(GOLD, 200, 0.4), "right": Look(GOLD, 200, 0.4)}

        looks = {}
        indoors = fx["interior"] and g.interior > 0
        if indoors:
            color, level = (255, 170, 90), 130  # warm lamps instead of the sky
        if fx["sky"]:
            looks["sky"] = Look(color, level, 3.0)
            looks["floor"] = Look(color, 60 if indoors else level * 0.4, 2.0 if indoors else 3.0)
        drift = int(t / 6) % 4  # a new shade every six seconds, blended by the lamp itself
        if fx["radio"] and g.vehicle == 1 and g.radio > 0:  # every station has its own pair of colours
            h = (g.radio % 360) / 360
            looks["left"], looks["right"] = (Look(hue(h + drift * 0.02), 190, 4.0),
                                             Look(hue(h + 0.35 + drift * 0.02), 190, 4.0))
        elif fx["neon"] and night:  # pink on the left, cyan on the right
            looks["left"] = Look(hue((0.90, 0.87, 0.83, 0.87)[drift]), 170, 4.0)
            looks["right"] = Look(hue((0.50, 0.53, 0.58, 0.53)[drift]), 170, 4.0)
        elif fx["sky"]:
            looks["left"] = Look(mix(color, (255, 120, 180), 0.35), level * 0.8, 4.0)
            looks["right"] = Look(mix(color, (80, 210, 255), 0.35), level * 0.8, 4.0)
        if fx["speed"] and g.vehicle == 1 and g.speed >= 0:  # teal, yellow, red at top speed
            k = min(1.0, g.speed / fx["top_speed"])
            k = round(k * 12) / 12  # in steps, so that a steady pace sends nothing
            looks["floor"] = Look(hue(0.5 - 0.5 * k), 50 + 205 * k, 0.4)
        if fx["lightning"] and not fx["calm"] and rain > 0.6 and g.interior <= 0 and "sky" in looks:
            if t >= self.next_bolt:
                self.bolt_at = t if self.next_bolt else -math.inf
                self.next_bolt = t + random.uniform(9, 25)
            if t - self.bolt_at < 0.35:
                looks["sky"] = Look((255, 255, 255), 255, 0.0)
        return looks


def pc_base(looks, leds):
    """The room's colours on the PC's lights: the left lamp's colour on the left, the right one's on the right."""
    left, right = looks.get("left"), looks.get("right")
    if not left or not right:
        return None
    a = mix((0, 0, 0), left.color, min(255, left.level) / 255)
    b = mix((0, 0, 0), right.color, min(255, right.level) / 255)
    return [(*mix(a, b, led.x), 255) for led in leds]


# What the tour plays: seconds, title, changes to a quiet noon
NOON = NO_GAME._replace(health=100, max_health=100, cash=100)
TOUR = [
    (5, "Midday", {}),
    (5, "Sunset in Vice City", {"hour": 19, "minute": 45}),
    (7, "Neon night", {"hour": 23}),
    (4, "Driving, radio on", {"hour": 23, "vehicle": 1, "speed": 40, "radio": 305}),
    (4, "Faster", {"hour": 23, "vehicle": 1, "speed": 120, "radio": 305}),
    (8, "Sound mode: the lights dance to the radio", {"hour": 23, "vehicle": 1, "speed": 80, "radio": 305, "music": 1}),
    (4, "Top speed, another station", {"hour": 23, "vehicle": 1, "speed": 200, "radio": 130}),
    (5, "One star", {"hour": 23, "vehicle": 1, "speed": 150, "wanted": 1}),
    (5, "Three stars: the ceiling joins in", {"hour": 23, "wanted": 3}),
    (5, "Five stars: the whole room", {"hour": 23, "wanted": 5}),
    (4, "Cops lost: green wave", {"hour": 23}),
    (3, "Taking a hit", {"hour": 23, "health": 70}),
    (6, "Low health: heartbeat", {"hour": 23, "health": 20}),
    (3, "Better again", {"hour": 10}),
    (3, "Money", {"hour": 10, "cash": 5100}),
    (7, "Swimming", {"hour": 14, "swim": 1, "cash": 5100}),
    (6, "Under water", {"hour": 14, "swim": 1, "under": 1, "cash": 5100}),
    (4, "Focus", {"hour": 14, "focus": 1, "cash": 5100}),
    (6, "On fire", {"hour": 14, "fire": 1, "cash": 5100}),
    (6, "Rain", {"hour": 15, "rain": 100, "cash": 5100}),
    (4, "Indoors", {"hour": 15, "interior": 1, "cash": 5100}),
    (6, "WASTED", {"hour": 15, "health": 0, "cash": 5100}),
]


def tour_state(elapsed):
    """(title, Game, whether music plays) at this moment of the tour, or None when it is over."""
    for seconds, title, changes in TOUR:
        if elapsed < seconds:
            changes = dict(changes)
            music = bool(changes.pop("music", 0))
            return title, NOON._replace(**changes), music
        elapsed -= seconds
    return None
