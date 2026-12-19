"""The settings page: a small web server on this computer only. Every change needs the page's own key,
so that no other web page open in the browser can reach it."""
import json
import secrets
import threading
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from . import __version__, app, game, ha, screen
from .config import DEFAULTS

PAGE = Path(__file__).resolve().parent / "ui" / "index.html"
PORTS = range(47813, 47823)


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, engine, port=0):
        self.engine, self.config = engine, engine.config
        self.key = secrets.token_urlsafe(24)
        self.all_lights, self.lights_error = [], ""
        self.done = threading.Event()
        last = None
        for candidate in ([port] if port else [self.config["port"], *PORTS, 0]):
            if candidate == 0 and last is None and not port and self.config["port"] == 0:
                continue  # try the usual ports before any free one
            try:
                super().__init__(("127.0.0.1", candidate), Handler)
                break
            except OSError as error:  # in use, or reserved by Windows
                last = error
        else:
            raise last
        if engine.account.signed_in():  # the names of the chosen lights, without holding up the start
            threading.Thread(target=self.load_lights, daemon=True).start()
        self.port = self.server_address[1]
        self.origin = f"http://127.0.0.1:{self.port}"
        if self.config["port"] != self.port and not port:
            self.config.update({"port": self.port})

    def state(self):
        engine, config = self.engine, self.config
        shown = json.loads(json.dumps(config.data))
        shown["ha"] = {"url": config["ha"]["url"], "signed_in": engine.account.signed_in(),
                       "by_token": bool(config["ha"]["token"])}
        return {"version": __version__, "config": shown, "runners": engine.runners, "devices": engine.devices(),
                "status": engine.status, "lights_error": self.lights_error,
                # Only the chosen lights are passed on; the full list is read for the picker alone.
                "lights": [light for light in self.all_lights if light["id"] in config["lights"]],
                "autostart": app.autostart_file().is_file(), "tour": engine.tour_from is not None,
                "guess": getattr(self, "guess", ""), "screens": screen.screens()}

    def load_lights(self):
        try:
            self.all_lights, self.lights_error = self.engine.account.lights(), ""
        except ha.Problem as problem:
            self.all_lights, self.lights_error = [], str(problem)

    # every action of the page: name -> function(body) -> answer
    def act(self, name, body):
        engine, config = self.engine, self.config
        if name == "config":
            before = json.dumps(config["devices"])
            config.update({k: v for k, v in body.items() if k in DEFAULTS and k not in ("ha", "port")})
            if json.dumps(config["devices"]) != before:
                engine.scan(usb=False)
            engine.look_for_game()
        elif name == "install":
            game.install(body["folder"])
            engine.look_for_game()
        elif name == "uninstall":
            game.uninstall(body["folder"])
            engine.look_for_game()
        elif name == "add_folder":
            folder = game.vise_folder(Path(str(body["folder"]).strip().strip('"')))
            if not folder:
                raise ValueError("VISE is not installed there (no vise_core.dll). Choose the folder with the runner's .exe.")
            config.update({"game_folders": sorted({*config["game_folders"], str(folder)})})
            engine.look_for_game()
        elif name == "scan":
            engine.look_for_game()
            engine.scan()
        elif name == "ha_find":
            self.guess = ha.discover()
        elif name == "ha_begin":
            return {"go": engine.account.begin(body["url"], self.origin)}
        elif name == "ha_token":
            engine.account.use_token(body["url"], body["token"])
            self.load_lights()
        elif name == "ha_sign_out":
            engine.account.sign_out()
            self.all_lights = []
        elif name == "lights":
            self.load_lights()
            return {**self.state(), "all_lights": self.all_lights}
        elif name == "blink":
            if not any(light["id"] == body["light"] for light in self.all_lights):
                raise ValueError("Unknown light.")
            threading.Thread(target=engine.room.blink, args=(body["light"],), daemon=True).start()
        elif name == "tour":
            engine.start_tour() if body.get("on", True) else engine.stop_tour()
        elif name == "try":
            engine.try_out(body.get("kind"))
        elif name == "autostart":
            app.set_autostart(bool(body.get("on")))
        elif name == "quit":
            self.done.set()
        else:
            raise ValueError("Unknown action.")
        return self.state()


class Handler(BaseHTTPRequestHandler):
    server_version = "ViceLights"

    def log_message(self, *args):
        pass

    def answer(self, code, body, kind="application/json", headers=()):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def ours(self):
        """Only this computer's own address: a web page elsewhere cannot make the browser pass this."""
        return self.headers.get("Host") in (f"127.0.0.1:{self.server.port}", f"localhost:{self.server.port}")

    def keyed(self):
        return secrets.compare_digest(self.headers.get("X-Vice-Lights-Key", ""), self.server.key)

    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        if not self.ours():
            return self.answer(403, {"error": "Not this computer."})
        if url.path == "/api/ping":
            return self.answer(200, {"app": "vice-lights", "version": __version__})
        if url.path == "/":
            page = PAGE.read_text(encoding="utf-8").replace("__KEY__", self.server.key)
            return self.answer(200, page.encode(), "text/html; charset=utf-8",
                               [("Content-Security-Policy", "default-src 'self' 'unsafe-inline'; img-src 'self' data:")])
        if url.path == "/ha/callback":
            query = urllib.parse.parse_qs(url.query)
            try:
                self.server.engine.account.finish(query.get("code", [""])[0], query.get("state", [""])[0])
                self.server.load_lights()
                where = "/#room"
            except (ha.Problem, KeyError) as problem:
                where = "/?" + urllib.parse.urlencode({"problem": str(problem)}) + "#room"
            return self.answer(303, b"", "text/plain", [("Location", where)])
        if url.path == "/api/state" and self.keyed():
            return self.answer(200, self.server.state())
        self.answer(404, {"error": "Not found."})

    def do_POST(self):
        if not self.ours() or not self.keyed():
            return self.answer(403, {"error": "Open the settings page again."})
        try:
            size = int(self.headers.get("Content-Length") or 0)
            body = json.loads(self.rfile.read(size) or b"{}") if size < 1 << 20 else {}
            self.answer(200, self.server.act(self.path.rsplit("/", 1)[-1], body))
        except (ha.Problem, ValueError, KeyError, OSError) as problem:
            self.answer(400, {"error": str(problem) or type(problem).__name__})
