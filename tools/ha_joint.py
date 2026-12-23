"""Vice Lights against a real Home Assistant with the integration PS Export Bridge, both on this computer only:
the settings page asks, "Yes" sets the integration up, and the sensors are there.

Runs inside the integration's own tests, from its folder:
    pytest -c pytest.ini -o python_files=ha_joint.py <this file>
SHARE is the built example engine/examples/share.rs, BROWSER a Python with playwright, SHOTS a folder for pictures.
"""

import asyncio
import os
import sys

import pytest

SHOTS = os.environ.get("SHOTS", ".")


async def page(address: str) -> None:
    """What the user does, in a browser nobody sees. Run by BROWSER."""
    from playwright.async_api import async_playwright

    async with async_playwright() as p:
        browser = await p.chromium.launch()
        tab = await browser.new_page(locale="de-DE", viewport={"width": 1000, "height": 900})
        errors = []
        tab.on("pageerror", lambda e: errors.append(str(e)))
        await tab.goto(address + "/#room")
        box = tab.locator("#values")
        try:
            await box.get_by_text("Sollen deine Spielwerte in Home Assistant erscheinen?").wait_for(timeout=8000)
        except Exception:
            print("the page:", await tab.evaluate("[S?.config.ha, S?.lights_error, $('#values').innerText]"), errors)
            raise
        await box.screenshot(path=f"{SHOTS}/values-question.png")
        await box.get_by_role("button", name="Ja", exact=True).click()
        await tab.locator("#values-on:checked").wait_for(timeout=15000)
        await box.screenshot(path=f"{SHOTS}/values-on.png")
        await tab.wait_for_timeout(1500)
        assert not errors, errors
        await browser.close()


if __name__ == "__main__":
    asyncio.run(page(sys.argv[1]))
    sys.exit()

from homeassistant.setup import async_setup_component  # noqa: E402

import custom_components.ps_export_bridge  # noqa: E402, F401  the tests of Home Assistant bring a folder of that name too


@pytest.fixture(autouse=True)
def custom(enable_custom_integrations, monkeypatch):
    """The integration out of the folder this runs in; its dashboard cards need the frontend, which is not here."""

    async def nothing(_hass) -> None:
        return None

    monkeypatch.setattr(custom_components.ps_export_bridge, "_serve_cards", nothing)


async def test_from_the_question_to_the_sensors(hass, hass_client, hass_access_token, tmp_path) -> None:
    hass.config.components.update({"ffmpeg", "frontend", "media_source"})
    for name in ("http", "api", "config"):
        assert await async_setup_component(hass, name, {})
    hass.http.app._router.freeze = lambda: None  # as Home Assistant's own server does it: integrations come later
    client = await hass_client()
    url = f"http://127.0.0.1:{client.server.port}"
    pipe = asyncio.subprocess.PIPE
    env = {**os.environ, "VICE_LIGHTS_HOME": str(tmp_path)}
    share = await asyncio.create_subprocess_exec(os.environ["SHARE"], url, hass_access_token, stdin=pipe, stdout=pipe, env=env)
    try:
        address = (await asyncio.wait_for(share.stdout.readline(), 20)).decode().strip()
        assert not hass.config_entries.async_entries("ps_export_bridge")
        env = {k: v for k, v in os.environ.items() if not k.startswith("PYTHON")}
        browser = await asyncio.create_subprocess_exec(os.environ["BROWSER"], __file__, address, env=env)
        assert await asyncio.wait_for(browser.wait(), 60) == 0
        [entry] = hass.config_entries.async_entries("ps_export_bridge")
        assert (entry.title, entry.options) == ("GTA VI", {"shared": True})

        def state(name: str, domain: str = "sensor") -> str:
            return hass.states.get(f"{domain}.ps_export_bridge_gta6_{name}").state

        def pc(name: str, domain: str = "sensor") -> str:
            return hass.states.get(f"{domain}.ps_export_bridge_pc_{name}").state

        assert (pc("game_running", "binary_sensor"), pc("game")) == ("on", "Grand Theft Auto VI")  # what the cards look for
        assert float(pc("uptime")) > 0 and float(pc("free_space")) > 0  # load and frame rate come with the second word

        assert (state("overall"), state("weapons"), state("stunts")) == ("12.12", "14.0", "36.0")
        assert (state("playing_on"), state("wanted"), state("character"), state("speed")) == ("pc", "3", "lucia", "120")
        assert (state("in_vehicle", "binary_sensor"), state("paused", "binary_sensor")) == ("on", "off")
        progress = [s for s in hass.states.async_entity_ids("sensor") if "gta6" in s]
        print(len(progress), "sensors")
        share.stdin.close()
        await asyncio.wait_for(share.wait(), 20)
        await hass.async_block_till_done()
        assert (state("overall"), state("playing_on"), state("wanted")) == ("12.12", "none", "unavailable")
    finally:
        if share.returncode is None:
            share.kill()
            await share.wait()
