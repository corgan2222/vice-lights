"""Real screenshots of the settings page and of the menu, with example lamps, for the README and the release pages.

python screens.py <out> <host.exe> <folder with ViceLights.asi> [folder with the SVG files of the menu]

The page comes out of the built plugin in the stand-in game, with a Home Assistant that exists only here and a
settings folder of its own: no real lamp, nothing of this computer. Needs playwright and Pillow.
host.exe: cargo build --release -p vice-lights-plugin --example host. The menu: VICE_LIGHTS_MENU=<folder> cargo test
-p vice-lights-plugin writes what the plugin draws; it is laid over a picture of game.py.
"""
import http.server, io, json, os, re, subprocess, sys, tempfile, threading, time
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

out, host, plugin = Path(sys.argv[1]), str(Path(sys.argv[2]).resolve()), str(Path(sys.argv[3]).resolve())
menu = Path(sys.argv[4]) if len(sys.argv) > 4 else None
root = Path(__file__).parents[2]
# The owner's own lamps and devices, by his wish. id: name, where it is in the room
LAMPS = {"ceiling": ("Büro stripe oben", "sky", 0.5, 0.1), "window": ("Büro stripe fenster", "left", 0.09, 0.56), "go_1": ("Hue go 1", "left", 0.23, 0.53),
         "go_2": ("Hue go 2", "right", 0.78, 0.51), "lamp": ("Büro lampe", "right", 0.92, 0.67), "desk": ("Büro Stripe Schreibtisch", "floor", 0.47, 0.87)}
DEVICES = [("K95 RGB PLATINUM", 135, "iCUE"), ("MM800 RGB POLARIS", 15, "iCUE"), ("VENGEANCE RGB PRO", 40, "iCUE"), ("LIGHTING NODE CORE", 204, "iCUE"), ("Commander PRO", 30, "iCUE"),
           ("GALAX GeForce RTX 5070 Ti EX Gamer 1-Click OC", 1, "OpenRGB"), ("LG 27GN950-B Monitor", 48, "OpenRGB"), ("Roccat Kone Aimo", 11, "OpenRGB"), ("DualSense", 6, "USB")]
german = False


class Home(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        states = [{"entity_id": f"light.{k}", "state": "on", "attributes": {"friendly_name": v[0], "supported_color_modes": ["rgb"]}} for k, v in LAMPS.items()]
        one = next((s for s in states if self.path.endswith("/" + s["entity_id"])), None)
        text = json.dumps(states if self.path == "/api/states" else one or []).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(text)))
        self.end_headers()
        self.wfile.write(text)
    do_POST = do_GET


def save(png, name):
    img = Image.open(io.BytesIO(png)).convert("RGB")
    img.save(out / name, quality=88, method=6)
    print(name, img.size, round((out / name).stat().st_size / 1e3), "KB")


ha = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Home)
threading.Thread(target=ha.serve_forever, daemon=True).start()
with sync_playwright() as p, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
    browser = p.chromium.launch()
    for german, end in ((False, ""), (True, "-de")):
        home = Path(tmp, "home" + end)
        home.mkdir()
        roles = {r: [f"light.{k}" for k, v in LAMPS.items() if v[1] == r] for r in ("sky", "left", "right", "floor")}
        home.joinpath("config.json").write_text(json.dumps({"language": "de" if german else "en", "room_source": "ha", "ha": {"url": f"http://127.0.0.1:{ha.server_port}", "token": "example"}, "lights": [f"light.{k}" for k in LAMPS],
            "roles": roles, "positions": [[f"light.{k}", *v[2:]] for k, v in LAMPS.items()], "devices": {"icue": False, "openrgb": False, "dualsense": False, "chroma": False}}), encoding="utf-8")
        game = subprocess.Popen([host, plugin, "--page"], env={**os.environ, "VICE_LIGHTS_HOME": str(home), "VICE_LIGHTS_NO_PC_LIGHTS": "1"}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        try:
            at = next(m[1] for line in game.stdout if (m := re.search(r"the settings are at (127\.0\.0\.1:\d+)", line)))
            threading.Thread(target=game.stdout.read, daemon=True).start()
            page = browser.new_page(viewport={"width": 1040, "height": 900}, device_scale_factor=1.5)
            page.goto(f"http://{at}/")
            page.wait_for_selector("#plan > *")
            time.sleep(1.5)
            # nothing of the page's own address, which carries a port of this moment
            page.add_style_tag(content="#ha-url { visibility: hidden } header { position: static !important }")
            page.set_viewport_size({"width": 1040, "height": 4000})
            for part, last in (("room", page.locator("#plan")), ("effects", page.locator("#fx-alerts > *").nth(5))):
                # alone, or what goes on in the game moves it while the picture is taken
                page.evaluate("part => document.querySelectorAll('section').forEach(s => { s.style.display = s.id === part ? 'block' : 'none' })", part)
                time.sleep(0.3)
                box, to = page.locator(f"#{part}").bounding_box(), last.bounding_box()
                save(page.screenshot(clip={**box, "height": to["y"] + to["height"] + 12 - box["y"]}), f"settings-{part}{end}.webp")
            # the PC's devices
            page.evaluate("""list => { const had = S; S = { ...S, config: { ...S.config, devices: { ...S.config.devices, icue: true, openrgb: true, dualsense: true } }, devices: { ...S.devices, problems: {}, tools: [], found: [], scanning: false,
                  controlled: list.map(([name, leds, via]) => ({ name, leds, via, id: `${via}: ${name}`, on: true, twin: false, sockets: [] })) } }
                document.querySelectorAll("section").forEach(s => { s.style.display = s.id === "pc" ? "block" : "none" })
                for (const e of document.querySelectorAll("#openrgb-row, #dark-row, #tools, [data-dev=chroma]")) (e.dataset.dev ? e.closest(".row") : e).style.display = "none"
                draw(); window.drawn ??= draw; draw = () => {}; S = had }""", DEVICES)
            time.sleep(0.2)
            box, to = page.locator("#pc").bounding_box(), page.locator("#devices").bounding_box()
            save(page.screenshot(clip={**box, "height": to["y"] + to["height"] + 12 - box["y"]}), f"connect-pc{end}.webp")
            page.evaluate("() => { draw = window.drawn }")
            # how the room is connected: the page as it is before that, with a bridge that is only an example
            for way in ("ha", "hue"):
                page.evaluate("""way => { const had = [S, bridges, pairing]; S = { ...S, room_ready: false, lights_error: "", config: { ...S.config, room_source: way, ha: { url: "" } } }
                    if (way === "hue") { bridges = [{ name: "Hue Bridge", ip: "192.168.1.20" }]; pairing = { until: Date.now() + 25000 } }
                    document.querySelector("#ha-form").url.value = way === "ha" ? "http://homeassistant.local:8123" : ""
                    document.querySelectorAll("section").forEach(s => { s.style.display = s.id === "room" ? "block" : "none" })
                    draw(); draw = () => {}; [S, bridges, pairing] = had }""", way)
                time.sleep(0.2)
                box, to = page.locator("#room").bounding_box(), page.locator("#hue-out" if way == "hue" else "#ha-out").bounding_box()
                save(page.screenshot(clip={**box, "height": to["y"] + to["height"] + 12 - box["y"]}), f"connect-{way}{end}.webp")
                page.evaluate("() => { draw = window.drawn }")
            page.close()
        finally:
            game.stdin.close()
            game.wait(20)
        if menu:
            svg = (menu / f"menu-readme{end}.svg").read_text(encoding="utf-8")
            back = (root / "target/showcase/game/police/020.png").as_uri()
            svg = re.sub(r'<rect width="1920" height="1080" fill="#5b6a70"/>', f'<image href="{back}" width="1920" height="1080" preserveAspectRatio="xMidYMid slice"/>', svg)
            Path(tmp, "menu.html").write_text(f'<meta charset="utf-8"><style>body{{margin:0}}svg{{display:block}}</style>{svg}', encoding="utf-8")
            page = browser.new_page(viewport={"width": 1920, "height": 1080})
            page.goto(Path(tmp, "menu.html").as_uri())
            time.sleep(0.5)
            save(page.screenshot(), f"menu{end}.webp")
            page.close()
    browser.close()
