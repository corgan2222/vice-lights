"""Home Assistant: signing in, choosing lights, and sending looks to them without flooding the bridge."""
import http.client
import json
import math
import secrets
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

from .config import ROLES
from .effects import Look

COLOR_MODES = {"rgb", "rgbw", "rgbww", "hs", "xy"}
MAX_PER_SECOND = 9      # light commands per second; a Hue bridge takes about 10
HOLD_SECONDS = 20.0     # no news from the game for this long (loading screens): keep the last look
GUESSES = ("http://homeassistant.local:8123", "http://homeassistant:8123", "http://localhost:8123")


class Problem(Exception):
    """Home Assistant could not be used; the text is for the settings page."""


def clean_url(url):
    url = url.strip().rstrip("/")
    if url and "://" not in url:
        url = "http://" + url
    parts = urllib.parse.urlsplit(url)
    if parts.scheme not in ("http", "https") or not parts.netloc:
        raise Problem("That is not a web address. Example: http://homeassistant.local:8123")
    return f"{parts.scheme}://{parts.netloc}"


def request(url, method="GET", body=None, token=None, form=False, timeout=6, plain=False):
    headers = {}
    data = None
    if token:
        headers["Authorization"] = "Bearer " + token
    if body is not None:
        data = (urllib.parse.urlencode(body) if form else json.dumps(body)).encode()
        headers["Content-Type"] = "application/x-www-form-urlencoded" if form else "application/json"
    try:
        with urllib.request.urlopen(urllib.request.Request(url, data, headers, method=method), timeout=timeout) as answer:
            text = answer.read()
    except urllib.error.HTTPError as error:
        if error.code in (400, 401, 403):
            raise Problem("Home Assistant refused the sign-in. Sign in again.") from None
        raise Problem(f"Home Assistant answered with error {error.code}.") from None
    except (OSError, http.client.HTTPException) as error:
        raise Problem(f"Home Assistant cannot be reached at {urllib.parse.urlsplit(url).netloc} ({error}).") from None
    if plain:
        return text.decode("utf-8", "replace")
    try:
        return json.loads(text) if text else None
    except ValueError:
        raise Problem("That address answers, but not as Home Assistant.") from None


def is_home_assistant(url):
    try:
        answer = request(url + "/auth/providers", timeout=2)
        # a list in older versions, {"providers": [...]} in newer ones
        return isinstance(answer, list) or isinstance(answer, dict) and "providers" in answer
    except Problem:
        return False


def discover():
    """The first usual address that answers as Home Assistant, or ''."""
    found = []

    def probe(url):
        if is_home_assistant(url):
            found.append(url)

    threads = [threading.Thread(target=probe, args=(url,), daemon=True) for url in GUESSES]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(3)
    return next((url for url in GUESSES if url in found), "")


class Account:
    """The sign-in. Home Assistant's own login page does the work: this mod never sees the password.
    A long-lived token typed in by hand works too."""

    def __init__(self, config):
        self.config = config
        self.access, self.expires = None, 0.0
        self.state = None
        self.lock = threading.Lock()

    @property
    def url(self):
        return self.config["ha"]["url"]

    def signed_in(self):
        ha = self.config["ha"]
        return bool(ha["url"] and (ha["refresh_token"] or ha["token"]))

    def begin(self, url, origin):
        """The address of Home Assistant's login page for this mod; `origin` is our own settings page."""
        url = clean_url(url)
        if not is_home_assistant(url):
            raise Problem(f"No Home Assistant answers at {url}.")
        self.state = secrets.token_urlsafe(16)
        self.pending = (url, origin + "/")
        query = urllib.parse.urlencode({"client_id": origin + "/", "redirect_uri": origin + "/ha/callback",
                                        "state": self.state, "response_type": "code"})
        return f"{url}/auth/authorize?{query}"

    def finish(self, code, state):
        if not self.state or not secrets.compare_digest(state or "", self.state):
            raise Problem("That sign-in was not started here. Try again.")
        url, client_id = self.pending
        self.state = None
        answer = request(url + "/auth/token", "POST", {"grant_type": "authorization_code", "code": code,
                                                       "client_id": client_id}, form=True)
        self.access, self.expires = answer["access_token"], time.monotonic() + answer.get("expires_in", 1800) - 60
        self.config.update({"ha": {"url": url, "client_id": client_id, "refresh_token": answer["refresh_token"],
                                   "token": ""}})

    def use_token(self, url, token):
        url = clean_url(url)
        request(url + "/api/", token=token.strip())  # fails here, with a reason, when either is wrong
        self.access = None
        self.config.update({"ha": {"url": url, "client_id": "", "refresh_token": "", "token": token.strip()}})

    def sign_out(self):
        ha = self.config["ha"]
        if ha["refresh_token"]:
            try:  # tell Home Assistant to forget this sign-in
                request(ha["url"] + "/auth/token", "POST", {"token": ha["refresh_token"], "action": "revoke"}, form=True)
            except Problem:
                pass
        self.access = None
        self.config.update({"ha": {"client_id": "", "refresh_token": "", "token": ""}})

    def token(self):
        ha = self.config["ha"]
        if ha["token"]:
            return ha["token"]
        if not ha["refresh_token"]:
            raise Problem("Not signed in to Home Assistant.")
        with self.lock:
            if not self.access or time.monotonic() > self.expires:
                answer = request(ha["url"] + "/auth/token", "POST", {
                    "grant_type": "refresh_token", "refresh_token": ha["refresh_token"], "client_id": ha["client_id"]},
                    form=True)
                self.access, self.expires = answer["access_token"], time.monotonic() + answer.get("expires_in", 1800) - 60
            return self.access

    def call(self, method, path, body=None, plain=False):
        return request(self.url + path, method, body, self.token(), plain=plain)

    def lights(self):
        """Every light: [{id, name, area, color, effects, on}], the ones with colour first."""
        states = self.call("GET", "/api/states")
        try:  # the rooms, so that the list is easier to read; not every sign-in may ask this
            lines = self.call("POST", "/api/template", {"template": "{% for s in states.light %}{{ s.entity_id }}="
                              "{{ area_name(s.entity_id) or '' }}\n{% endfor %}"}, plain=True)  # answers in plain text
        except Problem:
            lines = ""
        areas = dict(line.strip().split("=", 1) for line in lines.splitlines() if "=" in line)
        out = []
        for state in states:
            entity = state["entity_id"]
            if not entity.startswith("light.") or state["state"] == "unavailable":
                continue
            attributes = state.get("attributes", {})
            out.append({
                "id": entity,
                "name": attributes.get("friendly_name") or entity,
                "area": areas.get(entity, ""),
                "color": bool(COLOR_MODES & set(attributes.get("supported_color_modes") or [])),
                "effects": [e for e in attributes.get("effect_list") or [] if isinstance(e, str)],
                "on": state["state"] == "on",
                "group": isinstance(attributes.get("entity_id"), list),  # a group of lights: its members are listed too
            })
        return sorted(out, key=lambda light: (not light["color"], light["area"], light["name"].lower()))


def differs(new, old):
    """Whether the eye would notice: small steps are saved for the moments that need the bridge."""
    if old is None or new.effect != old.effect:
        return True
    if new.effect:
        return False  # the lamp plays it by itself
    return max(abs(a - b) for a, b in zip(new.color, old.color)) > 10 or abs(new.level - old.level) > max(5, old.level * 0.08)


class Room(threading.Thread):
    """Sends looks to Home Assistant on its own thread; a slow network never holds up the PC's lights.
    Before it touches a place in the room it has Home Assistant remember that place's lights, and puts
    them back when the place is no longer wanted, the game closes or the mod stops."""

    def __init__(self, account, config, marker):
        super().__init__(daemon=True)
        self.account, self.config, self.marker = account, config, marker
        self.want = None            # {place: Look}; None: the room gets its own light back
        self.sent, self.held, self.away = {}, set(), set()
        self.sent_at = {}           # place -> when it last got a look: nobody waits forever while music plays
        self.fire = {}              # light -> the name of its own fire effect, where it has one
        self.stopping = threading.Event()
        self.quiet = False
        self.status = "idle"

    def lights(self, place):
        return [e for e in self.config["roles"][place] if e not in self.away]

    def scene(self, place):
        return f"vice_lights_before_{place}"

    def take(self, place):
        lights = self.config["roles"][place]
        self.account.call("POST", "/api/services/scene/create", {"scene_id": self.scene(place), "snapshot_entities": lights})
        self.held.add(place)
        self.marker.parent.mkdir(parents=True, exist_ok=True)
        self.marker.write_text("\n".join(sorted(self.held)), encoding="utf-8")

    def release(self, place):
        try:
            self.account.call("POST", "/api/services/scene/turn_on", {"entity_id": "scene." + self.scene(place), "transition": 2})
        finally:
            self.held.discard(place)
            self.sent.pop(place, None)
            if self.held:
                self.marker.write_text("\n".join(sorted(self.held)), encoding="utf-8")
            else:
                self.marker.unlink(missing_ok=True)

    def recover(self):
        """The last run ended without putting the lights back: do it now."""
        try:
            places = [p for p in self.marker.read_text(encoding="utf-8").split() if p in ROLES]
        except OSError:
            return
        for place in places:
            self.held.add(place)
            try:
                self.release(place)
            except Problem:
                pass
        self.marker.unlink(missing_ok=True)

    def learn_effects(self):
        try:
            for light in self.account.lights():
                fire = next((e for e in light["effects"] if e.lower() in ("fire", "fireplace", "candle")), None)
                if fire:
                    self.fire[light["id"]] = fire
        except Problem:
            pass

    def data(self, look, lights):
        if look.effect == "fire" and all(light in self.fire for light in lights):
            return {"effect": self.fire[lights[0]]}
        level = look.level * self.config["effects"]["room_brightness"] / 100
        return {"rgb_color": [int(c) for c in look.color], "brightness": max(1, min(255, round(level))),
                "transition": look.seconds}

    def step(self, now):
        """One thing per call, the quickest first. Returns the seconds to wait before the next."""
        want = self.want
        for place in sorted(self.held):
            if want is None or place not in want or not self.config["roles"][place]:
                self.release(place)
                return 0.2
        if not want:
            self.status = "idle"
            return 0.0
        due = []
        for place in ROLES:
            look, lights = want.get(place), self.lights(place)
            if look and lights and differs(look, self.sent.get(place)):
                due.append((place, look, lights))
        if not due:
            return 0.0
        # What is quick goes first; among equals the place that has waited longest.
        place, look, lights = min(due, key=lambda d: (d[1].seconds, self.sent_at.get(d[0], 0.0)))
        if place not in self.held:
            self.take(place)
        data = self.data(look, lights)
        before = self.sent.get(place)
        if before and before.effect and "effect" not in data:
            self.account.call("POST", "/api/services/light/turn_on", {"entity_id": lights, "effect": "off"})
        self.account.call("POST", "/api/services/light/turn_on", {"entity_id": lights, **data})
        self.sent[place] = look if "effect" in data or not look.effect else look._replace(effect=None)
        self.sent_at[place] = now
        self.status = "on"
        return len(lights) / MAX_PER_SECOND

    def look_around(self):
        """A light somebody switched off in the meantime stays off until the next game."""
        for place in list(self.held):
            for light in self.lights(place):
                if self.account.call("GET", "/api/states/" + light)["state"] == "off":
                    self.away.add(light)

    def run(self):
        self.recover()
        self.learn_effects()
        free_at, next_check = 0.0, time.monotonic() + 10
        while not self.stopping.wait(0.02):
            now = time.monotonic()
            if now < free_at:
                continue
            try:
                if not self.account.signed_in():
                    self.status = "signed out"
                    free_at = now + 1
                    continue
                pause = self.step(now)
                free_at = now + pause
                if not pause and self.held and now > next_check:
                    next_check = now + 10
                    self.look_around()
                if not self.held:
                    self.away.clear()
                self.quiet = False
            except (Problem, KeyError, TypeError) as error:
                self.status = str(error)
                self.quiet = True
                free_at = now + 3

    def close(self):
        self.stopping.set()
        self.join(5)
        for place in sorted(self.held):
            try:
                self.release(place)
            except Problem:
                pass

    def blink(self, light):
        """Show which light this is: white for a moment, then as it was."""
        scene = "vice_lights_test"
        self.account.call("POST", "/api/services/scene/create", {"scene_id": scene, "snapshot_entities": [light]})
        self.account.call("POST", "/api/services/light/turn_on", {"entity_id": light, "rgb_color": [255, 60, 160], "brightness": 255})
        time.sleep(1.2)
        self.account.call("POST", "/api/services/scene/turn_on", {"entity_id": "scene." + scene, "transition": 0.5})
