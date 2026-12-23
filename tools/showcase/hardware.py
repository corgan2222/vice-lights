"""The picture of all supported hardware for the README, in English and German: hardware.webp, hardware-de.webp.

python hardware.py <out>     needs playwright and Pillow

One picture, because the pages that show a README treat the sizes of single icons differently.
"""
import io, sys, tempfile
from pathlib import Path

from PIL import Image
from playwright.sync_api import sync_playwright

out, docs = Path(sys.argv[1]), Path(__file__).resolve().parents[2] / "docs"
# picture, name, what is written under it
PC = [("logos/icue.png", "Corsair iCUE", ("Corsair devices", "Geräte von Corsair")), ("logos/openrgb-bulb.png", "OpenRGB", ("nearly every other brand", "fast alle anderen Marken"))]
ROOM = [("logos/homeassistant.png", "Home Assistant", ("any colour light in it", "jede Farblampe darin")), ("logos/philipshue.png", "Philips Hue", ("the bridge, no cloud", "die Bridge, ohne Cloud"))]
VIA = ("via OpenRGB", "über OpenRGB")
MORE = [("icons/corsair.svg", "Corsair", ("via iCUE", "über iCUE")), ("icons/playstation.svg", "DualSense", ("USB, Bluetooth",) * 2), ("icons/razer.svg", "Razer", VIA), ("icons/logitech.svg", "Logitech", VIA),
        ("icons/keyboard.svg", "ROCCAT", VIA), ("icons/asus.svg", "ASUS", VIA), ("icons/msi.svg", "MSI", VIA), ("icons/steelseries.svg", "SteelSeries", VIA),
        ("icons/hyperx.svg", "HyperX", VIA), ("icons/nzxt.svg", "NZXT", VIA), ("icons/coolermaster.svg", "Cooler Master", VIA), ("", "Gigabyte, EVGA, …", ("and many more", "und viele mehr"))]
WORDS = {"your pc": ("Your PC", "Dein PC"), "your room": ("Your room", "Dein Raum"), "all": ("All supported hardware", "Unterstützte Hardware")}
STYLE = """@font-face { font-family: M; font-weight: 900; src: url(%s/montserrat-black.woff) } @font-face { font-family: M; font-weight: 600; src: url(%s/montserrat-semibold.woff) }
body { margin: 0; width: 960px; background: #100a18; color: #fff; font: 600 15px/1.35 M } main { padding: 34px 32px 36px; display: grid; grid-template-columns: repeat(4, 1fr); gap: 0 16px }
h2 { font: 900 24px/1 M; margin: 0 0 22px; grid-column: span 2; text-align: center } h2.all { grid-column: 1 / -1; margin: 44px 0 22px; padding-top: 38px; border-top: 1px solid #ffffff24 }
div { text-align: center; padding-bottom: 26px } div:nth-last-child(-n+4) { padding-bottom: 0 } i { display: grid; place-items: center; width: 92px; height: 92px; margin: 0 auto 12px; border-radius: 20px; background: #231830; font: 900 34px/1 M }
img { width: 60px; height: 60px; object-fit: contain } img[src*="icue"], img[src*="hue"] { width: 74px; height: 74px } .grey { filter: brightness(0) invert(1) } b { display: block; font-size: 17px } span { color: #b9aec6; font-size: 14px }"""

with sync_playwright() as p, tempfile.TemporaryDirectory() as tmp:
    browser = p.chromium.launch()
    fonts = (docs.parent / "demo/page/fonts").as_uri()
    for k, end in enumerate(("", "-de")):
        def cells(rows):
            return "".join(f'<div><i>{f"<img src={(docs / f).as_uri()}{GREY if f.startswith("icons") and "#8B949E" in (docs / f).read_text() else ""}>" if f else "+"}</i><b>{name}</b><span>{under[k]}</span></div>' for f, name, under in rows)
        GREY = " class=grey"
        page = browser.new_page(viewport={"width": 960, "height": 700}, device_scale_factor=2)
        Path(tmp, "h.html").write_text(f'<meta charset="utf-8"><style>{STYLE % (fonts, fonts)}</style><main><h2>{WORDS["your pc"][k]}</h2><h2>{WORDS["your room"][k]}</h2>{cells(PC + ROOM)}<h2 class="all">{WORDS["all"][k]}</h2>{cells(MORE)}</main>', encoding="utf-8")
        page.goto(Path(tmp, "h.html").as_uri(), wait_until="networkidle")
        broken = page.evaluate("[...document.images].filter(i => !i.naturalWidth).map(i => i.src)")
        sizes = page.evaluate("[...new Set([...document.querySelectorAll('i')].map(e => { const b = e.getBoundingClientRect(); return b.width + 'x' + b.height }))]")
        assert not broken and sizes == ["92x92"], (broken, sizes)
        Image.open(io.BytesIO(page.locator("main").screenshot())).convert("RGB").save(out / f"hardware{end}.webp", quality=92, method=6)
    browser.close()
