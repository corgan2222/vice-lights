"""Vice Lights.

    python -m vice_lights             start, and open the settings page
    python -m vice_lights --quiet     start without opening the page (start with the computer)
    python -m vice_lights --install   put the game script into every runner with VISE, then stop
    python -m vice_lights --check     check the maths and the sending rules; touches no light
"""
import argparse
import json
import sys
import threading
import urllib.request
import webbrowser

from . import __version__, app, config, game, web


def running(port):
    """Whether a copy of this mod already answers on `port`."""
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/api/ping", timeout=1) as answer:
            return json.loads(answer.read()).get("app") == "vice-lights"
    except (OSError, ValueError):
        return False


def main():
    parser = argparse.ArgumentParser(prog="vice_lights", description="Room and PC lights that follow GTA VI")
    parser.add_argument("--quiet", action="store_true", help="do not open the settings page")
    parser.add_argument("--install", action="store_true", help="install the game script and stop")
    parser.add_argument("--check", action="store_true", help="check the effects; touches no light")
    parser.add_argument("--port", type=int, default=0, help="port of the settings page")
    parser.add_argument("--no-pc-lights", action="store_true", help="leave the PC's own lights alone")
    args = parser.parse_args()

    if args.check:
        from .check import check
        return check()
    settings = config.Config()
    if args.install:
        found = game.find(settings["game_folders"])
        for runner in found:
            print(f"{runner['name']}: {game.install(runner['folder'])}")
        if not found:
            sys.exit("No runner with VISE found. Install VISE first, or add the folder on the settings page.")
        return
    port = args.port or settings["port"]
    if port and running(port):
        if not args.quiet:
            webbrowser.open(f"http://127.0.0.1:{port}/")
        return
    engine = app.Engine(settings, pc_lights=not args.no_pc_lights)
    server = web.Server(engine, args.port)
    engine.start()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    print(f"Vice Lights {__version__}: {server.origin}/", flush=True)
    if not args.quiet:
        webbrowser.open(server.origin + "/")
    try:
        server.done.wait()
    except KeyboardInterrupt:
        pass
    finally:
        engine.close()
        server.shutdown()


if __name__ == "__main__":
    main()
