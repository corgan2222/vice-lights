"""Pictures of the game's values in Home Assistant: a real one with its own pages and the integration PS Export
Bridge, on this computer only, with made-up values. Nobody's home is in them.

Runs inside the integration's own tests, from its folder:
    pytest -c pytest.ini -o python_files=ha_pictures.py <this file>
PYTHONPATH needs home-assistant-frontend, BROWSER is a Python with playwright, SHOTS the folder for the pictures.
"""

import asyncio
import json
import os
import sys
import time

GTA = "sensor.ps_export_bridge_gta6_"
IS = "binary_sensor.ps_export_bridge_gta6_"
TEXTS = {
    "en": {
        "live": "GTA VI now", "progress": "GTA VI to 100 %", "playing_on": "Playing on", "character": "Character", "wanted": "Wanted level",
        "health": "Health", "speed": "Speed", "engine": "Engine", "cash": "Cash", "time": "Time of day", "rain": "Rain", "in_vehicle": "In a vehicle",
        "overall": "Overall", "story": "Story", "activities": "Activities", "discovery": "Discovery",
        "vehicles": "Vehicles, of 200", "weapons": "Weapons, of 50", "animals": "Animals, of 100", "optional_tasks": "Optional tasks, of 100",
    },
    "de": {
        "live": "GTA VI gerade", "progress": "GTA VI bis 100 %", "playing_on": "Läuft auf", "character": "Figur", "wanted": "Fahndungslevel",
        "health": "Gesundheit", "speed": "Tempo", "engine": "Motor", "cash": "Bargeld", "time": "Uhrzeit im Spiel", "rain": "Regen", "in_vehicle": "Im Fahrzeug",
        "overall": "Gesamt", "story": "Story", "activities": "Aktivitäten", "discovery": "Entdeckungen",
        "vehicles": "Fahrzeuge, von 200", "weapons": "Waffen, von 50", "animals": "Tiere, von 100", "optional_tasks": "Aufgaben, von 100",
    },
}
LIVE = {
    "wanted": 3, "health": 76, "character": "lucia", "cash": 8450, "speed": 142, "engine": 88, "height": 1, "rain": 35, "snow": 0,
    "time": "21:40", "in_vehicle": True, "swimming": False, "parachute": False, "on_fire": False, "dead": False,
}
PROGRESS = {
    "overall": 41.3, "story": 58, "optional_tasks": 46, "gang_operations": 17, "robberies": 22, "activities": 31, "discovery": 37,
    "vehicles": 84, "weapons": 32, "animals": 41, "play_time": 47.5, "money_earned": 186400,
}


def tile(text: dict, key: str, color: str, **more) -> dict:
    kind = IS if key == "in_vehicle" else GTA
    return {"type": "tile", "entity": kind + key, "name": text[key], "color": color, **more}


def bar(text: dict, key: str, color: str) -> dict:
    return tile(text, key, color, features=[{"type": "bar-gauge", "min": 0, "max": 100}], features_position="bottom")


def dashboard(language: str) -> dict:
    t = TEXTS[language]
    live = [tile(t, "playing_on", "purple"), tile(t, "character", "pink"), bar(t, "health", "red"), bar(t, "engine", "orange")]
    live += [tile(t, "wanted", "amber"), tile(t, "speed", "cyan"), tile(t, "cash", "green"), tile(t, "in_vehicle", "blue")]
    live += [tile(t, "time", "indigo"), tile(t, "rain", "light-blue")]
    progress = [bar(t, "overall", "pink"), bar(t, "story", "purple"), bar(t, "activities", "cyan"), bar(t, "discovery", "teal")]
    progress += [tile(t, "optional_tasks", "amber"), tile(t, "vehicles", "blue"), tile(t, "weapons", "red"), tile(t, "animals", "green")]
    views = []
    for name, cards in (("live", live), ("progress", progress)):
        heading = {"type": "heading", "heading": t[name], "icon": "mdi:palm-tree"}
        views.append({"path": name, "title": t[name], "type": "sections", "max_columns": 1, "sections": [{"type": "grid", "cards": [heading, *cards]}]})
    return {"views": views}


def framed(file: str) -> None:
    """With a margin, or the cards touch the edge."""
    from PIL import Image

    shot = Image.open(file).convert("RGB")
    out = Image.new("RGB", (shot.width + 64, shot.height + 64), shot.getpixel((shot.width // 2, 4)))
    out.paste(shot, (32, 32))
    out.save(file, optimize=True)
    out.save(file.replace("-en.png", ".webp").replace(".png", ".webp"), quality=90, method=6)


async def pictures(url: str, token: str) -> None:
    from playwright.async_api import async_playwright

    async with async_playwright() as p:
        browser = await p.chromium.launch()
        for language in TEXTS:
            context = await browser.new_context(locale=language, color_scheme="dark", viewport={"width": 1000, "height": 1100}, device_scale_factor=2)
            signed_in = {
                "access_token": token, "token_type": "Bearer", "expires_in": 1800, "hassUrl": url, "clientId": url + "/",
                "expires": int(time.time() * 1000) + 1_700_000, "refresh_token": "none",
            }
            await context.add_init_script(f"localStorage.hassTokens = {json.dumps(json.dumps(signed_in))}; localStorage.selectedLanguage = {json.dumps(json.dumps(language))}")
            tab = await context.new_page()
            for name in ("live", "progress"):
                await tab.goto(f"{url}/gta-{language}/{name}")
                try:
                    await tab.locator("hui-tile-card").nth(7).wait_for(timeout=20000)
                except Exception:
                    await tab.screenshot(path=f"{os.environ['SHOTS']}/ha-problem.png")
                    raise
                await tab.wait_for_timeout(2500)
                file = f"{os.environ['SHOTS']}/ha-{name}-{language}.png"
                await tab.locator("hui-grid-section").first.screenshot(path=file)
                framed(file)
        await browser.close()


if __name__ == "__main__":
    asyncio.run(pictures(*sys.argv[1:]))
    sys.exit()

import pytest  # noqa: E402
from homeassistant.helpers import entity_registry as er  # noqa: E402
from homeassistant.setup import async_setup_component  # noqa: E402

import custom_components.ps_export_bridge  # noqa: E402
from pytest_homeassistant_custom_component.common import MockConfigEntry  # noqa: E402


@pytest.fixture(autouse=True)
def custom(enable_custom_integrations, monkeypatch, socket_enabled, hass_storage):
    async def nothing(_hass) -> None:
        return None

    monkeypatch.setattr(custom_components.ps_export_bridge, "_serve_cards", nothing)
    hass_storage["onboarding"] = {"version": 4, "minor_version": 1, "key": "onboarding", "data": {"done": ["user", "core_config", "analytics", "integration"]}}
    items = [
        {"id": f"gta_{x}", "url_path": f"gta-{x}", "mode": "storage", "title": "GTA VI", "icon": "mdi:palm-tree", "show_in_sidebar": True, "require_admin": False}
        for x in TEXTS
    ]
    hass_storage["lovelace_dashboards"] = {"version": 1, "minor_version": 1, "key": "lovelace_dashboards", "data": {"items": items}}
    for x in TEXTS:
        hass_storage[f"lovelace.gta_{x}"] = {"version": 1, "minor_version": 1, "key": f"lovelace.gta_{x}", "data": {"config": dashboard(x)}}


async def test_pictures(hass, hass_client, hass_access_token) -> None:
    hass.config.components.update({"ffmpeg", "media_source"})
    assert await async_setup_component(hass, "http", {})
    hass.http.app._router.freeze = lambda: None  # as Home Assistant's own server does it: integrations come later
    client = await hass_client()
    for name in ("api", "config", "frontend", "lovelace"):
        assert await async_setup_component(hass, name, {}), name
    entry = MockConfigEntry(domain="ps_export_bridge", version=2, title="GTA VI", data={"kind": "game"}, options={"shared": True}, unique_id="gta6")
    entry.add_to_hass(hass)
    assert await hass.config_entries.async_setup(entry.entry_id)
    await hass.async_block_till_done()
    values = lambda d: {f"gta6_{k}": v for k, v in d.items()}  # noqa: E731
    sent = {"state": "playing", "progress": values(PROGRESS), "live": values(LIVE)}
    assert (await client.post("/api/ps_export_bridge/game", json=sent)).status == 200
    await hass.async_block_till_done()
    er.async_get(hass).async_update_entity_options(GTA + "speed", "sensor", {"display_precision": 0})  # as in its settings
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTHON")}
    url = f"http://127.0.0.1:{client.server.port}"
    browser = await asyncio.create_subprocess_exec(os.environ["BROWSER"], __file__, url, hass_access_token, env=env)
    while browser.returncode is None:  # as the mod does it: without a word for 45 seconds the game has ended
        answer = await client.post("/api/ps_export_bridge/game", json=sent)
        assert answer.status == 200
        try:
            await asyncio.wait_for(browser.wait(), 5)
        except TimeoutError:
            pass
    assert browser.returncode == 0
