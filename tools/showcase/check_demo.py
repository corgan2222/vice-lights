"""Tries the demo page: every scene from every camera, both languages, a phone. Fails on any error in the page.

python check_demo.py [folder for pictures] [desktop|phone]      (both without; run the two side by side to save time; needs node, and playwright with its Chromium)
"""
import subprocess
import sys
import time
from pathlib import Path

from playwright.sync_api import sync_playwright

only = sys.argv[2] if len(sys.argv) > 2 else None
PORT = 8130 if only == "phone" else 8129
FPS = "() => new Promise(r => { let n = 0, t0 = performance.now(); const f = t => { n++; t - t0 < 2000 ? requestAnimationFrame(f) : r(n / 2) }; requestAnimationFrame(f) })"
pictures = Path(sys.argv[1]) if len(sys.argv) > 1 else None
server = subprocess.Popen(["node", str(Path(__file__).with_name("serve.mjs")), str(PORT)])
wrong = []
try:
    with sync_playwright() as p:
        browser = p.chromium.launch(args=["--ignore-gpu-blocklist", "--enable-gpu", "--use-angle=d3d11"] if sys.platform == "win32" else [])
        for name, w, h, language in (("desktop", 1600, 900, "de-DE"), ("phone", 375, 812, "en-GB")):
            if only not in (None, name): continue
            page = browser.new_page(viewport={"width": w, "height": h}, locale=language)
            page.on("console", lambda m: m.type == "error" and wrong.append(m.text))
            page.on("pageerror", lambda e: wrong.append(str(e)))
            page.on("response", lambda r: r.status >= 400 and wrong.append(f"{r.status} {r.url}"))
            page.goto(f"http://127.0.0.1:{PORT}/", wait_until="networkidle")
            before, titles = page.evaluate(FPS), []
            for scene in range(1, 10):
                for camera in range(3):
                    page.locator("#scenes button").nth(scene).click()
                    page.locator("#views button").nth(camera).click()
                    time.sleep(0.7)
                    lit = page.evaluate("() => (document.querySelector('#strip').style.backgroundImage.match(/\\d+/g) ?? []).some(v => v > 20 && v != 90)")
                    if not lit: wrong.append(f"{name}: scene {scene} stays dark")
                    if pictures and camera == scene % 3: page.screenshot(path=pictures / f"{name}-{scene}.png")
                titles.append(page.inner_text("#title"))
            if pictures: page.screenshot(path=pictures / f"{name}-page.png", full_page=True)
            page.evaluate("() => Promise.all([...document.images].map(i => { i.loading = 'eager'; return i.decode().catch(() => 0) }))")  # those further down load late
            broken = page.evaluate("() => [...document.images].filter(i => !i.complete || !i.naturalWidth).map(i => i.src)")
            if broken: wrong.append(f"{name}: no picture for {broken}")
            wide = page.evaluate("() => document.documentElement.scrollWidth")
            if wide > w: wrong.append(f"{name}: {wide} px wide")
            if len(set(titles)) != 9: wrong.append(f"{name}: {titles}")
            print(name, titles, f"{before:.0f} pictures a second, {page.evaluate(FPS):.0f} after all changes")
        browser.close()
finally:
    server.kill()
print("\n".join(wrong) or "fine")
sys.exit(bool(wrong))
