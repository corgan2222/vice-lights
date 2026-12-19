"""The PC's own lights. Two ways in: Corsair's iCUE (Windows, Corsair devices) and OpenRGB (Windows and
Linux, most other brands). `usb_devices` only looks: it names RGB hardware that neither can reach yet."""
import socket
import struct
import subprocess
import sys
import time
from pathlib import Path

from .effects import CLEAR, Led

# USB vendors whose devices usually have lights. The name is all this is used for.
VENDORS = {
    "1B1C": "Corsair", "1532": "Razer", "046D": "Logitech", "1038": "SteelSeries", "0B05": "ASUS",
    "1462": "MSI", "1044": "Gigabyte", "26CE": "ASRock", "1E71": "NZXT", "2516": "Cooler Master",
    "0951": "HyperX", "1E7D": "Roccat", "31E3": "Wooting", "0CF2": "Lian Li", "264A": "Thermaltake",
    "3842": "EVGA", "3434": "Keychron",
}


class Unavailable(Exception):
    """This way in cannot be used right now; the text says why, for the settings page."""


class ICue:
    """Corsair devices through iCUE's SDK. Transparent colours let iCUE's own lighting show through."""

    name = "iCUE"

    def __init__(self, skip=(), timeout=4.0):
        if sys.platform != "win32":
            raise Unavailable("iCUE is for Windows only.")
        try:
            import cuesdk
            from cuesdk import enums
        except ImportError:
            raise Unavailable("Corsair's Python package is missing (cuesdk).")
        self.api, self.enums, self.skip = cuesdk, enums, [s.lower() for s in skip]
        self.sdk = cuesdk.CueSdk()
        self.session = None
        self.sdk.connect(self._on_state)
        # cuesdk 4.0.84 drops its native callback before disconnecting, while the SDK still
        # calls it, which crashes Python. Holding our own reference keeps it alive.
        self._native_callback = self.sdk.session_state_changed_event_handler
        deadline = time.monotonic() + timeout
        while self.session != enums.CorsairSessionState.CSS_Connected:
            if time.monotonic() > deadline:
                self.sdk.disconnect()
                raise Unavailable("iCUE does not answer. Open iCUE and allow SDK control in its settings.")
            time.sleep(0.1)
        self.parts, self.leds = [], []
        self.find()

    def _on_state(self, event):
        self.session = event.state

    def find(self):
        ok = self.enums.CorsairError.CE_Success
        wanted = self.api.CorsairDeviceFilter(device_type_mask=self.enums.CorsairDeviceType.CDT_All)
        devices, err = self.sdk.get_devices(wanted)
        parts, leds = [], []
        for device in devices if err == ok and devices else []:
            if any(s in device.model.lower() for s in self.skip):
                continue
            positions, err = self.sdk.get_led_positions(device.device_id)
            if err != ok or not positions:
                continue
            left = min(p.cx for p in positions)
            width = (max(p.cx for p in positions) - left) or 1
            parts.append((device.device_id, device.model, len(leds), len(positions)))
            leds += [Led(p.id, (p.cx - left) / width) for p in positions]
        self.parts, self.leds = parts, leds

    def describe(self):
        return [{"name": model, "leds": count, "via": self.name} for _, model, _, count in self.parts]

    def show(self, colors):
        failed = False
        for device_id, _model, start, count in self.parts:
            err = self.sdk.set_led_colors(device_id, [
                self.api.CorsairLedColor(id=led.id, r=c[0], g=c[1], b=c[2], a=c[3])
                for led, c in zip(self.leds[start:start + count], colors[start:start + count])])
            failed = failed or err != self.enums.CorsairError.CE_Success
        if failed:  # a device was unplugged, or iCUE restarted
            time.sleep(1)
            self.find()

    def close(self):
        try:
            self.show([CLEAR] * len(self.leds))
            self.sdk.disconnect()
        except Exception:  # iCUE already gone
            pass


class OpenRGB:
    """Every device of an OpenRGB SDK server, over its protocol version 0, which every release speaks.
    OpenRGB has no "transparent": a clear colour shows what the light had when we connected."""

    name = "OpenRGB"
    HEADER = struct.Struct("<4sIII")
    COUNT, DATA, CLIENT_NAME, UPDATE_LEDS, CUSTOM_MODE = 0, 1, 50, 1050, 1100

    def __init__(self, host="127.0.0.1", port=6742, skip=(), timeout=1.5):
        try:
            self.sock = socket.create_connection((host, port), timeout=timeout)
        except OSError:
            raise Unavailable("No OpenRGB SDK server. Start OpenRGB and switch on its SDK server.")
        self.skip = [s.lower() for s in skip]
        self.parts, self.leds, self.before = [], [], []
        try:
            self.send(0, self.CLIENT_NAME, b"Vice Lights\0")
            self.find()
        except (OSError, struct.error, IndexError) as error:
            self.sock.close()
            raise Unavailable(f"OpenRGB answered in a way this mod does not understand ({error}).")

    def send(self, device, packet, data=b""):
        self.sock.sendall(self.HEADER.pack(b"ORGB", device, packet, len(data)) + data)

    def receive(self, packet):
        """The data of the next answer to `packet`; news the server sends by itself is skipped."""
        while True:
            magic, _device, got, size = self.HEADER.unpack(self.exactly(self.HEADER.size))
            if magic != b"ORGB" or size > 8 << 20:
                raise OSError("not an OpenRGB answer")
            data = self.exactly(size)
            if got == packet:
                return data

    def exactly(self, size):
        data = b""
        while len(data) < size:
            part = self.sock.recv(size - len(data))
            if not part:
                raise OSError("OpenRGB closed the connection")
            data += part
        return data

    def find(self):
        self.send(0, self.COUNT)
        count = struct.unpack("<I", self.receive(self.COUNT)[:4])[0]
        parts, leds, before = [], [], []
        for index in range(min(count, 64)):
            self.send(index, self.DATA)
            name, xs, colors = controller(self.receive(self.DATA))
            if not xs or any(s in name.lower() for s in self.skip):
                continue
            self.send(index, self.CUSTOM_MODE)  # the mode in which single lights can be set
            parts.append((index, name, len(leds), len(xs)))
            leds += [Led(i, x) for i, x in enumerate(xs)]
            before += colors
        self.parts, self.leds, self.before = parts, leds, before

    def describe(self):
        return [{"name": name, "leds": count, "via": self.name} for _, name, _, count in self.parts]

    def show(self, colors):
        for index, _name, start, count in self.parts:
            body = struct.pack("<H", count)
            for (r, g, b, a), (r0, g0, b0) in zip(colors[start:start + count], self.before[start:start + count]):
                k = a / 255
                body += bytes((round(r0 + (r - r0) * k), round(g0 + (g - g0) * k), round(b0 + (b - b0) * k), 0))
            self.send(index, self.UPDATE_LEDS, struct.pack("<I", len(body) + 4) + body)

    def close(self):
        try:
            self.show([CLEAR] * len(self.leds))
            self.sock.close()
        except OSError:
            pass


def controller(data):
    """(name, x of every light from 0.0 to 1.0, the colours they have now) from a device's description."""
    at = 4  # data_size

    def number(fmt):
        nonlocal at
        value = struct.unpack_from("<" + fmt, data, at)[0]
        at += struct.calcsize(fmt)
        return value

    def text():
        nonlocal at
        size = number("H")
        value = data[at:at + size].split(b"\0")[0].decode("utf-8", "replace")
        at += size
        return value

    number("i")  # type
    name = text()
    for _ in range(4):  # description, version, serial, location
        text()
    modes = number("H")
    number("i")  # active mode
    for _ in range(modes):
        text()
        at += 9 * 4  # value, flags, speed min and max, colours min and max, speed, direction, colour mode
        colors = number("H")  # read first: number() moves `at` itself
        at += 4 * colors
    xs = []
    for _ in range(number("H")):  # zones
        text()
        number("i")
        at += 8  # leds min and max
        count = number("I")
        size = number("H")
        columns = {}
        if size:
            height, width = struct.unpack_from("<II", data, at)
            cells = struct.unpack_from(f"<{height * width}I", data, at + 8)
            for i, led in enumerate(cells):
                if led < count:
                    columns[led] = (i % width) / max(1, width - 1)
            at += size
        xs += [columns.get(i, i / max(1, count - 1)) for i in range(count)]  # a keyboard's map, else along the strip
    for _ in range(number("H")):  # the lights' names
        text()
        number("I")
    colors = [tuple(data[at + 4 * i:at + 4 * i + 3]) for i in range(number("H"))]
    colors += [(0, 0, 0)] * (len(xs) - len(colors))
    return name, xs, colors[:len(xs)]


class Rig:
    """Every light of the PC that can be reached, as one row of lights."""

    def __init__(self, settings):
        self.backends, self.problems = [], {}
        ways = []
        if settings["icue"]:
            ways.append(("iCUE", lambda: ICue(settings["skip"])))
        if settings["openrgb"]:
            ways.append(("OpenRGB", lambda: OpenRGB(settings["openrgb_host"], settings["openrgb_port"], settings["skip"])))
        for name, connect in ways:
            try:
                self.backends.append(connect())
            except Unavailable as why:
                self.problems[name] = str(why)
        self.leds = [led for backend in self.backends for led in backend.leds]

    def describe(self):
        return [d for backend in self.backends for d in backend.describe()]

    def show(self, colors):
        if len(colors) != len(self.leds):
            return
        start = 0
        for backend in self.backends:
            count = len(backend.leds)
            try:
                backend.show(colors[start:start + count])
            except OSError:
                pass  # OpenRGB was closed; the next rescan finds out
            start += count
        leds = [led for backend in self.backends for led in backend.leds]
        if len(leds) != len(self.leds):
            self.leds = leds  # a device came or went

    def close(self):
        for backend in self.backends:
            backend.close()
        self.backends, self.leds = [], []


def usb_devices():
    """RGB hardware on USB, by its vendor: [{name, vendor}]. Says nothing about whether it can be controlled."""
    found = []
    if sys.platform == "win32":
        # The name the device gives itself ("K95 RGB PLATINUM"); Windows' own is only "USB Composite Device".
        command = ("[Console]::OutputEncoding = [Text.Encoding]::UTF8; "
                   "Get-PnpDevice -PresentOnly -InstanceId 'USB\\VID_*' -ErrorAction SilentlyContinue | "
                   "Where-Object { $_.InstanceId -notmatch '&MI_' } | ForEach-Object { $_.InstanceId + '|' + "
                   "(Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName DEVPKEY_Device_BusReportedDeviceDesc "
                   "-ErrorAction SilentlyContinue).Data + '|' + $_.FriendlyName }")
        try:
            out = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", command], timeout=20,
                                 capture_output=True, creationflags=0x08000000).stdout  # no window
            out = out.decode("utf-8", "replace")  # only the vendor is read, so a name's umlaut may break
        except (OSError, subprocess.SubprocessError):
            return []
        for line in out.splitlines():
            device, own, windows = (line.split("|") + ["", ""])[:3]
            if device.upper().startswith("USB\\VID_"):
                found.append((device[8:12].upper(), (own or windows).strip()))
    else:
        for folder in Path("/sys/bus/usb/devices").glob("*"):
            try:
                vendor = (folder / "idVendor").read_text().strip().upper()
                found.append((vendor, (folder / "product").read_text().strip()))
            except OSError:
                continue
    out, seen = [], set()
    for vendor, name in found:
        plain = any(word in name.lower() for word in ("webcam", "camera", "receiver", "audio", "hub", "bluetooth"))
        if vendor in VENDORS and not plain and (vendor, name) not in seen:
            seen.add((vendor, name))
            out.append({"vendor": VENDORS[vendor], "name": name})
    return out


def report(rig, usb):
    """What the settings page shows: what is controlled, and what was found but cannot be reached yet."""
    controlled = rig.describe() if rig else []
    names = " ".join(d["name"] for d in controlled).lower()
    ways = {b.name for b in rig.backends} if rig else set()
    rest = []
    for device in usb:
        vendor = device["vendor"]
        if "OpenRGB" in ways or (vendor == "Corsair" and "iCUE" in ways) or vendor.lower() in names:
            continue  # reached, or OpenRGB has seen it and decided
        rest.append({**device, "hint": "icue" if vendor == "Corsair" and sys.platform == "win32" else "openrgb"})
    return {"controlled": controlled, "found": rest, "problems": rig.problems if rig else {}}
