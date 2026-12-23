"""Pictures of PS Export Bridge's own cards with the values of a PC: a real Home Assistant with
its pages, on this computer only, with made-up values. Nobody's home is in them.

Runs inside the integration's own tests, from its folder:
    pytest -c pytest.ini -o python_files=ha_pictures.py <this file>
PYTHONPATH needs home-assistant-frontend, BROWSER is a Python with playwright, SHOTS the folder for the pictures.
"""

import asyncio
import json
import math
import os
import sys
import time
from datetime import timedelta

LANGUAGES = ("en", "de")
PC = "ps_export_bridge_pc"
# The cards of PS Export Bridge as they are: only the device is chosen
CARDS = tuple(f"ps-export-bridge-{x}-card" for x in ("now-playing", "dashboard"))
LIVE = {
    "wanted": 3, "health": 76, "character": "lucia", "cash": 8450, "speed": 142, "engine": 88, "height": 1, "rain": 35, "snow": 0,
    "time": "21:40", "in_vehicle": True, "swimming": False, "parachute": False, "on_fire": False, "dead": False,
}
PROGRESS = {
    "overall": 41.3, "story": 58, "optional_tasks": 46, "gang_operations": 17, "robberies": 22, "activities": 31, "discovery": 37,
    "vehicles": 84, "weapons": 32, "animals": 41, "play_time": 47.5, "money_earned": 186400,
}
MACHINE = {
    "model": "AMD Ryzen 7 9800X3D · NVIDIA GeForce RTX 5070 Ti", "fps": 97, "cpu_load": 38, "temperature": 63, "gpu_clock": 2475,
    "gpu_power": 187.4, "fan": 46, "uptime": 11520, "free_space": 372, "size_space": 2000,
}


def dashboard(device: str) -> dict:
    # Without what only a PS5 has: more temperatures, more drives, trophies
    more = lambda card: {"sections": ["now", "live", "games"], "columns": ["platform", "played", "sessions", "lastp"]} if "dashboard" in card else {}  # noqa: E731
    return {"views": [{"path": card, "title": card, "type": "panel", "cards": [{"type": f"custom:{card}", "device": device, **more(card)}]} for card in CARDS]}


def framed(file: str, name: str, language: str) -> None:
    """For the README: both of one size, whatever the card's height, with round corners."""
    from PIL import Image, ImageDraw

    shot = Image.open(file).convert("RGB")
    size = (1200, 650)
    shot = shot.resize((size[0], round(shot.height * size[0] / shot.width)), Image.LANCZOS)
    out = Image.new("RGB", size, shot.getpixel((4, shot.height - 4)))
    out.paste(shot, (0, (size[1] - shot.height) // 2))
    mask = Image.new("L", (size[0] * 2, size[1] * 2), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, size[0] * 2 - 1, size[1] * 2 - 1), 56, fill=255)
    out.putalpha(mask.resize(size, Image.LANCZOS))
    out.save(f"{os.environ['SHOTS']}/ha-{name}{'-de' if language == 'de' else ''}.webp", quality=90, method=6)
    print(name, language, "height for 1200 wide:", shot.height)


async def pictures(url: str, token: str) -> None:
    from playwright.async_api import async_playwright

    async with async_playwright() as p:
        browser = await p.chromium.launch()

        async def one(language: str, card: str) -> None:
            wide = 1306 if "dashboard" in card else 540
            context = await browser.new_context(locale=language, color_scheme="dark", viewport={"width": wide, "height": 1100}, device_scale_factor=2)
            signed_in = {
                "access_token": token, "token_type": "Bearer", "expires_in": 1800, "hassUrl": url, "clientId": url + "/",
                "expires": int(time.time() * 1000) + 1_700_000, "refresh_token": "none",
            }
            texts = {"hassTokens": json.dumps(signed_in), "selectedLanguage": json.dumps(language), "dockedSidebar": '"always_hidden"'}
            await context.add_init_script(f"Object.assign(localStorage, {json.dumps(texts)})")
            tab = await context.new_page()
            await tab.goto(f"{url}/gta-vi/{card}")
            try:
                await tab.locator(card).first.wait_for(timeout=20000)
            except Exception:
                await tab.screenshot(path=f"{os.environ['SHOTS']}/ha-problem.png")
                raise
            await tab.wait_for_timeout(4000)
            file = f"{os.environ['SHOTS']}/{card}-{language}.png"
            await tab.locator(card).first.screenshot(path=file)
            framed(file, card.removeprefix("ps-export-bridge-").removesuffix("-card"), language)

        await asyncio.gather(*(one(language, card) for language in LANGUAGES for card in CARDS))
        await browser.close()


if __name__ == "__main__":
    asyncio.run(pictures(*sys.argv[1:]))
    sys.exit()

import pytest  # noqa: E402
import voluptuous as vol  # noqa: E402
from homeassistant.components import websocket_api  # noqa: E402
from homeassistant.core import callback  # noqa: E402
from homeassistant.helpers import entity_registry as er  # noqa: E402
from homeassistant.setup import async_setup_component  # noqa: E402

import custom_components.ps_export_bridge  # noqa: E402, F401  so that Home Assistant finds it
from pytest_homeassistant_custom_component.common import MockConfigEntry  # noqa: E402


@pytest.fixture(autouse=True)
def custom(enable_custom_integrations, socket_enabled, hass_storage):
    hass_storage["onboarding"] = {"version": 4, "minor_version": 1, "key": "onboarding", "data": {"done": ["user", "core_config", "analytics", "integration"]}}
    item = {"id": "gta_vi", "url_path": "gta-vi", "mode": "storage", "title": "GTA VI", "icon": "mdi:palm-tree", "show_in_sidebar": True, "require_admin": False}
    hass_storage["lovelace_dashboards"] = {"version": 1, "minor_version": 1, "key": "lovelace_dashboards", "data": {"items": [item]}}


@websocket_api.websocket_command({"type": "history/history_during_period", "entity_ids": list, vol.Extra: object})
@callback
def history(hass, connection, msg) -> None:
    """Half an hour that never was, around the value of now: there is no recorder here."""
    out = {}
    for entity_id in msg["entity_ids"]:
        now = MACHINE.get(entity_id.removeprefix(f"sensor.{PC}_"))
        if now is None:
            continue
        wave = [now * (1 + 0.07 * math.sin(i / 3.1) + 0.05 * math.sin(i / 1.3 + len(entity_id))) for i in range(60)]
        out[entity_id] = [{"s": str(round(v, 1)), "lu": time.time() - 30 * (60 - i)} for i, v in enumerate([*wave, now])]
    connection.send_result(msg["id"], out)


async def test_pictures(hass, hass_client, hass_ws_client, hass_access_token) -> None:
    hass.config.components.update({"ffmpeg", "media_source"})
    assert await async_setup_component(hass, "http", {})
    hass.http.app._router.freeze = lambda: None  # as Home Assistant's own server does it: integrations come later
    client = await hass_client()
    for name in ("api", "config", "frontend", "lovelace"):
        assert await async_setup_component(hass, name, {}), name
    websocket_api.async_register_command(hass, history)
    entry = MockConfigEntry(domain="ps_export_bridge", version=2, title="GTA VI", data={"kind": "game"}, options={"shared": True}, unique_id="gta6")
    entry.add_to_hass(hass)
    assert await hass.config_entries.async_setup(entry.entry_id)
    await hass.async_block_till_done()
    values = lambda d: {f"gta6_{k}": v for k, v in d.items()}  # noqa: E731
    sent = {"state": "playing", "progress": values(PROGRESS), "live": values(LIVE), "machine": MACHINE}
    assert (await client.post("/api/ps_export_bridge/game", json=sent)).status == 200
    pc = hass.data["ps_export_bridge_game"].pc  # playing for a while
    pc.started, pc._today, pc.sessions = pc.started - timedelta(minutes=83), 107 * 60, 24
    assert (await client.post("/api/ps_export_bridge/game", json=sent)).status == 200
    await hass.async_block_till_done()
    device = er.async_get(hass).async_get(f"binary_sensor.{PC}_game_running").device_id
    ws = await hass_ws_client()
    await ws.send_json({"id": 1, "type": "lovelace/config/save", "url_path": "gta-vi", "config": dashboard(device)})
    assert (await ws.receive_json())["success"]
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTHON")}
    url = f"http://127.0.0.1:{client.server.port}"
    browser = await asyncio.create_subprocess_exec(os.environ["BROWSER"], __file__, url, hass_access_token, env=env)
    while browser.returncode is None:  # as the mod does it: without a word for 45 seconds the game has ended
        assert (await client.post("/api/ps_export_bridge/game", json=sent)).status == 200
        try:
            await asyncio.wait_for(browser.wait(), 5)
        except TimeoutError:
            pass
    assert browser.returncode == 0
