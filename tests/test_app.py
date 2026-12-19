"""The whole mod against a stand-in Home Assistant and a stand-in game folder. Touches no real light."""
import json
import os
import socket
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from vice_lights import app, config, game, web


class FakeHA(ThreadingHTTPServer):
    """Signs in with code "good", hands out tokens, lists three lights and notes every service call."""

    def __init__(self):
        self.calls, self.refreshed, self.revoked, self.client_ids = [], 0, [], []
        super().__init__(("127.0.0.1", 0), FakeHandler)
        self.url = f"http://127.0.0.1:{self.server_address[1]}"
        threading.Thread(target=self.serve_forever, daemon=True).start()


class FakeHandler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        return self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode()

    def do_GET(self):
        if self.path == "/auth/providers":
            return self.reply(200, {"providers": [{"type": "homeassistant"}], "preselect_remember_me": True})
        if self.headers.get("Authorization") not in ("Bearer access-1", "Bearer access-2", "Bearer long-lived"):
            return self.reply(401, {})
        if self.path == "/api/states":
            return self.reply(200, [
                {"entity_id": "light.go_left", "state": "on", "attributes": {"friendly_name": "Hue Go", "supported_color_modes": ["xy"], "effect_list": ["candle", "fire"]}},
                {"entity_id": "light.ceiling", "state": "off", "attributes": {"friendly_name": "Ceiling", "supported_color_modes": ["rgb"]}},
                {"entity_id": "light.white", "state": "on", "attributes": {"supported_color_modes": ["brightness"]}},
                {"entity_id": "light.gone", "state": "unavailable", "attributes": {}},
                {"entity_id": "switch.fan", "state": "on", "attributes": {}}])
        if self.path.startswith("/api/states/"):
            return self.reply(200, {"state": "on"})
        self.reply(200, {})

    def do_POST(self):
        text = self.body()
        if self.path == "/auth/token":
            form = dict(urllib.parse.parse_qsl(text))
            if form.get("action") == "revoke":
                self.server.revoked.append(form["token"])
                return self.reply(200, {})
            self.server.client_ids.append(form.get("client_id"))
            if form.get("grant_type") == "authorization_code" and form.get("code") == "good":
                return self.reply(200, {"access_token": "access-1", "refresh_token": "refresh-1", "expires_in": 1800})
            if form.get("grant_type") == "refresh_token" and form.get("refresh_token") == "refresh-1":
                self.server.refreshed += 1
                return self.reply(200, {"access_token": "access-2", "expires_in": 1800})
            return self.reply(400, {"error": "invalid_request"})
        if self.headers.get("Authorization") not in ("Bearer access-1", "Bearer access-2", "Bearer long-lived"):
            return self.reply(401, {})
        if self.path == "/api/template":
            data = b"light.go_left=Office\nlight.ceiling=Office\nlight.white=\n"
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            return self.wfile.write(data)
        self.server.calls.append((self.path.replace("/api/services/", ""), json.loads(text)))
        self.reply(200, [])


class AppTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.home = Path(self.tmp.name)
        os.environ["VICE_LIGHTS_AUTOSTART"] = str(self.home / "autostart")
        self.runner = self.home / "runner"
        (self.runner / "scripts").mkdir(parents=True)
        (self.runner / "vise_core.dll").write_bytes(b"MZ")
        (self.runner / "vodka.exe").write_bytes(b"MZ")
        (self.runner / "scripts" / "keyboard-rgb.luau").write_text("-- old")
        self.ha = FakeHA()
        self.config = config.Config(self.home / "settings")
        self.config.update({"game_folders": [str(self.runner)]})
        self.engine = app.Engine(self.config, pc_lights=False)
        free = socket.create_server(("127.0.0.1", 0))
        port = free.getsockname()[1]
        free.close()
        self.server = web.Server(self.engine, port)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.engine.start()

    def tearDown(self):
        self.engine.close()
        self.server.shutdown()
        self.server.server_close()
        self.ha.shutdown()
        self.ha.server_close()
        self.tmp.cleanup()

    def ask(self, path, body=None, key=True, host=None):
        headers = {"X-Vice-Lights-Key": self.server.key} if key else {}
        if host:
            headers["Host"] = host
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(self.server.origin + path, data, headers)
        try:
            with urllib.request.urlopen(request, timeout=5) as answer:
                return answer.status, json.loads(answer.read() or b"{}")
        except urllib.error.HTTPError as error:
            return error.code, json.loads(error.read() or b"{}")

    def wait_for(self, what, seconds=6):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if what():
                return True
            time.sleep(0.05)
        return False

    def sign_in(self):
        _, answer = self.ask("/api/ha_begin", {"url": self.ha.url + "/lovelace"})
        query = dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(answer["go"]).query))
        with urllib.request.urlopen(f"{self.server.origin}/ha/callback?code=good&state={query['state']}", timeout=5):
            pass
        return query

    def test_only_this_page_may_change_anything(self):
        self.assertEqual(self.ask("/api/config", {"effects": {"enabled": False}}, key=False)[0], 403)
        self.assertEqual(self.ask("/api/state", key=False)[0], 404)
        self.assertEqual(self.ask("/api/config", {"effects": {"enabled": False}}, host="evil.example")[0], 403)
        self.assertTrue(self.config["effects"]["enabled"])
        with urllib.request.urlopen(self.server.origin + "/", timeout=5) as page:
            self.assertIn(self.server.key, page.read().decode())

    def test_settings_are_kept_within_safe_limits(self):
        code, state = self.ask("/api/config", {"effects": {"police_seconds": 0.05, "calm": True, "unknown": 1},
                                               "port": 1, "ha": {"token": "x"}, "lights": ["light.a"], "roles": {"sky": ["switch.fan", "light.a"]}})
        self.assertEqual(code, 200)
        fx = state["config"]["effects"]
        self.assertEqual((fx["police_seconds"], fx["calm"], "unknown" in fx), (0.4, True, False))
        self.assertEqual(state["config"]["roles"]["sky"], ["light.a"])
        self.assertNotIn("token", state["config"]["ha"])
        self.assertEqual(config.Config(self.home / "settings")["effects"]["calm"], True)  # saved

    def test_installs_the_game_script_and_keeps_what_it_replaces(self):
        _, state = self.ask("/api/state")
        runner = state["runners"][0]
        self.assertEqual((runner["name"], runner["installed"], runner["former"]), ("VODKA", False, ["keyboard-rgb.luau"]))
        _, state = self.ask("/api/install", {"folder": runner["folder"]})
        scripts = self.runner / "scripts"
        self.assertTrue(state["runners"][0]["current"] and not state["runners"][0]["former"])
        self.assertEqual((scripts / ".vice-lights-backup" / "keyboard-rgb.luau").read_text(), "-- old")
        self.assertEqual(self.ask("/api/add_folder", {"folder": str(self.home)})[0], 400)
        self.ask("/api/uninstall", {"folder": runner["folder"]})
        self.assertFalse((scripts / game.SCRIPT).exists())

    def test_sign_in_choose_lights_play_and_put_back(self):
        query = self.sign_in()
        self.assertEqual(query["redirect_uri"], self.server.origin + "/ha/callback")
        self.assertEqual(self.ha.client_ids, [self.server.origin + "/"])
        _, state = self.ask("/api/state")
        self.assertTrue(state["config"]["ha"]["signed_in"])
        _, picker = self.ask("/api/lights", {})
        self.assertEqual(state["lights"], [])  # nothing is listed before the user chose
        self.assertEqual([(l["id"], l["area"], l["color"]) for l in picker["all_lights"]],
                         [("light.ceiling", "Office", True), ("light.go_left", "Office", True), ("light.white", "", False)])
        self.ask("/api/config", {"lights": ["light.ceiling", "light.go_left"]})
        _, state = self.ask("/api/config", {"roles": {"sky": ["light.ceiling"], "left": ["light.go_left"], "floor": ["light.white"]}})
        self.assertEqual(state["config"]["roles"]["floor"], [])  # a light that was not chosen gets no place
        self.assertEqual([l["id"] for l in state["lights"]], ["light.ceiling", "light.go_left"])
        self.ask("/api/tour", {})
        self.assertTrue(self.wait_for(lambda: sum(c[0] == "scene/create" for c in self.ha.calls) == 2))
        self.assertTrue(self.wait_for(lambda: sum(c[0] == "light/turn_on" for c in self.ha.calls) >= 2))
        kinds = [c[0] for c in self.ha.calls]
        self.assertEqual(kinds[0], "scene/create")  # the lights are remembered before they are touched
        self.assertLess(kinds.index("scene/create"), kinds.index("light/turn_on"))
        lit = {light for c in self.ha.calls if c[0] == "light/turn_on" for light in c[1]["entity_id"]}
        self.assertLessEqual(lit, {"light.ceiling", "light.go_left"})  # never a light that has no place
        self.assertTrue((self.home / "settings" / "room-active").is_file())
        self.ask("/api/tour", {"on": False})
        self.assertTrue(self.wait_for(lambda: sum(c[0] == "scene/turn_on" for c in self.ha.calls) == 2))
        self.assertFalse((self.home / "settings" / "room-active").exists())

    def test_wrong_sign_in_is_refused_and_sign_out_forgets(self):
        self.ask("/api/ha_begin", {"url": self.ha.url})
        request = urllib.request.Request(f"{self.server.origin}/ha/callback?code=good&state=forged")
        with urllib.request.urlopen(request, timeout=5) as page:
            self.assertIn("problem=", page.url)
        self.assertFalse(self.engine.account.signed_in())
        self.assertEqual(self.ask("/api/ha_begin", {"url": "http://127.0.0.1:9"})[0], 400)
        self.sign_in()
        self.engine.account.access = None  # as after a restart: only the refresh token is kept
        self.assertEqual(self.ask("/api/lights", {})[0], 200)
        self.assertEqual(self.ha.refreshed, 1)
        self.ask("/api/ha_sign_out", {})
        self.assertEqual(self.ha.revoked, ["refresh-1"])
        self.assertEqual(self.config["ha"]["refresh_token"], "")
        self.assertEqual(self.ask("/api/ha_token", {"url": self.ha.url, "token": "wrong"})[0], 400)
        self.assertEqual(self.ask("/api/ha_token", {"url": self.ha.url, "token": "long-lived"})[0], 200)

    def test_follows_the_game_and_notices_when_it_closes(self):
        data = self.runner / "scripts" / ".data"
        data.mkdir()
        record = "VL1|%d|0|3|150|200|23|5|0|0|-1|0|0|0|0|0|0|0|500|END"
        (data / "vice-lights.json").write_text(json.dumps({"state": record % 1}))
        self.ask("/api/install", {"folder": str(self.runner)})
        self.engine.look_for_game()  # a record from before the mod started does not count
        time.sleep(0.4)
        self.assertFalse(self.engine.status["alive"])
        (data / "vice-lights.json").write_text(json.dumps({"state": record % 2}))
        self.assertTrue(self.wait_for(lambda: self.engine.status["effect"] == "police x3"))
        (data / "vice-lights.json").write_text(json.dumps({"state": (record % 3).replace("|0|3|", "|1|3|", 1)}))
        self.assertTrue(self.wait_for(lambda: self.engine.status["paused"] and self.engine.status["effect"] == "off"))

    def test_music_reaches_every_place_and_never_floods_the_bridge(self):
        self.sign_in()
        self.ask("/api/config", {"lights": ["light.ceiling", "light.go_left"]})
        self.ask("/api/config", {"roles": {"left": ["light.ceiling"], "right": ["light.go_left"]}})
        self.engine.tour_from = time.monotonic() - 22  # straight into the tour's sound scene
        self.assertTrue(self.wait_for(lambda: self.engine.status["effect"] == "music"))
        start, since = time.monotonic(), len(self.ha.calls)
        time.sleep(3)
        sent = [c[1]["entity_id"][0] for c in self.ha.calls[since:] if c[0] == "light/turn_on"]
        self.assertLessEqual(len(sent) / (time.monotonic() - start), 9.5)
        self.assertGreaterEqual(min(sent.count("light.ceiling"), sent.count("light.go_left")), 3, sent)

    def test_lights_keep_their_spot_in_the_picture_of_the_room(self):
        self.sign_in()
        _, state = self.ask("/api/config", {"lights": ["light.ceiling"], "roles": {"sky": ["light.ceiling"]},
                                            "positions": [["light.ceiling", 0.5, 7], ["light.other", 0.1, 0.1], ["light.ceiling"]]})
        self.assertEqual(state["config"]["positions"], [["light.ceiling", 0.5, 1.0]])

    def test_ambilight_can_be_tried_without_the_game(self):
        red, blue = (250, 10, 10), (10, 10, 250)
        self.engine.watcher.grab = lambda screen: [[red] * 8 + [blue] * 8 for _ in range(9)]  # red left, blue right
        self.ask("/api/try", {"kind": "screen"})
        left = lambda: self.engine.status.get("looks", {}).get("left") or [0, 0, 255]
        self.assertTrue(self.wait_for(lambda: self.engine.status["trial"] == "screen" and left()[0] > 200 and left()[2] < 60))
        self.assertGreater(self.engine.status["looks"]["right"][2], 200)
        self.ask("/api/try", {"kind": ""})
        self.assertTrue(self.wait_for(lambda: not self.engine.status["alive"]))

    def test_start_with_the_computer(self):
        _, state = self.ask("/api/autostart", {"on": True})
        self.assertTrue(state["autostart"])
        self.assertIn("-m vice_lights --quiet", app.autostart_file().read_text())
        self.assertFalse(self.ask("/api/autostart", {"on": False})[1]["autostart"])


if __name__ == "__main__":
    unittest.main()
