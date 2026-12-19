"""OpenRGB over a stand-in server that speaks the documented protocol version 0."""
import socket
import struct
import threading
import unittest
import zlib

from vice_lights import devices
from vice_lights.effects import CLEAR


def text(s):
    return struct.pack("<H", len(s) + 1) + s.encode() + b"\0"


def description(name, zones, colors):
    """A device as OpenRGB describes it: zones are (leds, matrix or None)."""
    body = struct.pack("<i", 5) + text(name) + text("desc") + text("1.0") + text("serial") + text("HID: x")
    body += struct.pack("<Hi", 2, 0)
    for mode, mode_colors in (("Direct", []), ("Rainbow", [0x0000FF, 0x00FF00])):
        body += text(mode) + struct.pack("<iIIIIIIII", 0, 1, 0, 100, 0, 2, 50, 0, 1)
        body += struct.pack("<H", len(mode_colors)) + b"".join(struct.pack("<I", c) for c in mode_colors)
    body += struct.pack("<H", len(zones))
    total = 0
    for leds, matrix in zones:
        body += text("Zone") + struct.pack("<iIII", 1, leds, leds, leds)
        if matrix:
            height, width, cells = matrix
            body += struct.pack("<HII", 8 + 4 * len(cells), height, width) + b"".join(struct.pack("<I", c) for c in cells)
        else:
            body += struct.pack("<H", 0)
        total += leds
    body += struct.pack("<H", total) + b"".join(text(f"LED {i}") + struct.pack("<I", i) for i in range(total))
    body += struct.pack("<H", len(colors)) + b"".join(bytes(c) + b"\0" for c in colors)
    return struct.pack("<I", len(body) + 4) + body


class Server(threading.Thread):
    def __init__(self, controllers):
        super().__init__(daemon=True)
        self.controllers, self.got = controllers, []
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.start()

    def run(self):
        conn, _ = self.listener.accept()
        head = struct.Struct("<4sIII")
        with conn:
            while True:
                raw = b""
                while len(raw) < head.size:
                    part = conn.recv(head.size - len(raw))
                    if not part:
                        return
                    raw += part
                _magic, device, packet, size = head.unpack(raw)
                data = b""
                while len(data) < size:
                    data += conn.recv(size - len(data))
                self.got.append((device, packet, data))
                if packet == 0:
                    conn.sendall(head.pack(b"ORGB", 0, 100, 0))  # news nobody asked for comes first
                    conn.sendall(head.pack(b"ORGB", 0, 0, 4) + struct.pack("<I", len(self.controllers)))
                elif packet == 1:
                    body = self.controllers[device]
                    conn.sendall(head.pack(b"ORGB", device, 1, len(body)) + body)


class OpenRGBTest(unittest.TestCase):
    def test_reads_devices_and_sets_colours(self):
        keyboard = description("Keyboard", [(4, (2, 3, [0, 1, 2, 3, 0xFFFFFFFF, 0xFFFFFFFF]))], [(9, 9, 9)] * 4)
        strip = description("Strip", [(3, None), (2, None)], [(10, 20, 30)] * 5)
        empty = description("No lights", [], [])
        server = Server([keyboard, strip, empty])
        rgb = devices.OpenRGB(port=server.port)
        self.assertEqual(rgb.describe(), [{"name": "Keyboard", "leds": 4, "via": "OpenRGB"},
                                          {"name": "Strip", "leds": 5, "via": "OpenRGB"}])
        self.assertEqual([led.x for led in rgb.leds], [0.0, 0.5, 1.0, 0.0, 0.0, 0.5, 1.0, 0.0, 1.0])
        rgb.show([(255, 0, 0, 255)] * 4 + [(0, 0, 255, 255), CLEAR, (200, 0, 0, 128), CLEAR, CLEAR])
        rgb.close()
        server.join(2)
        server.listener.close()
        updates = [(d, data) for d, packet, data in server.got if packet == 1050]
        self.assertEqual(updates[0][1][4:], struct.pack("<H", 4) + bytes((255, 0, 0, 0)) * 4)
        strip_colors = updates[1][1][6:]
        self.assertEqual(strip_colors[:4], bytes((0, 0, 255, 0)))
        self.assertEqual(strip_colors[4:8], bytes((10, 20, 30, 0)))  # clear: what the light had before
        self.assertEqual(strip_colors[8:12], bytes((105, 10, 15, 0)))  # half-way between the two
        self.assertEqual([d for d, packet, _ in server.got if packet == 1100], [0, 1])  # custom mode on both
        self.assertEqual(updates[-1][1][6:10], bytes((10, 20, 30, 0)))  # closing puts the colours back

    def test_no_server_is_said_plainly(self):
        free = socket.create_server(("127.0.0.1", 0))
        port = free.getsockname()[1]
        free.close()
        with self.assertRaises(devices.Unavailable):
            devices.OpenRGB(port=port, timeout=0.5)

    def test_controller_gets_its_lights_and_nothing_else(self):
        usb = devices.pad_report((1, 2, 3), 0b00101, False)
        self.assertEqual((len(usb), usb[0], usb[1], usb[2], usb[44], usb[45:48]), (48, 2, 0, 0x14, 0x25, bytes((1, 2, 3))))
        air = devices.pad_report((1, 2, 3), 0, True, sequence=3)
        self.assertEqual((len(air), air[0], air[1], air[3], air[47:50]), (78, 0x31, 0x30, 0, bytes((1, 2, 3))))
        self.assertEqual(zlib.crc32(bytes([0xA2]) + air[:74]), int.from_bytes(air[74:], "little"))

        sent = []
        pads = [None, (sent.append, lambda: None, False, 48)]
        pad = devices.DualSense(opener=lambda models: pads.pop(0))
        self.assertEqual(pad.describe(), [])                      # none plugged in yet
        pad.show([(255, 0, 0, 255)] * 6)
        self.assertTrue(pad.refresh() and not sent)
        loud, quiet = (255, 0, 0, 255), (20, 0, 0, 255)
        pad.show([loud, loud, quiet, loud, quiet, quiet])         # bass on the bar, bands on the small lights
        self.assertEqual((sent[-1][45:48], sent[-1][44] & 0x1F), (bytes((255, 0, 0)), 0b00101))
        pad.close()                                               # back to its own blue, player 1
        self.assertEqual((sent[-1][45:48], sent[-1][44] & 0x1F, pad.pad), (bytes(pad.REST), 0b00100, None))

    def test_every_device_gets_one_colour_for_the_page(self):
        class Two:
            leds = [None] * 4

            def describe(self):
                return [{"name": "a", "leds": 3}, {"name": "b", "leds": 1}]

        class Unplugged(Two):  # a controller that is not there keeps its lights in the row
            def describe(self):
                return []

        rig = devices.Rig.__new__(devices.Rig)
        rig.backends = [Unplugged(), Two()]
        red, clear = (200, 0, 0, 255), CLEAR
        self.assertEqual(rig.swatches([red] * 4 + [red, clear, red, clear]), [[200, 0, 0], None])

    def test_a_keyboard_shows_bars_and_a_strip_brightness(self):
        from vice_lights import audio, effects
        from vice_lights.effects import Led
        keys = [Led(i, column / 7, row / 4, "keyboard") for i, (row, column) in enumerate((r, c) for r in range(5) for c in range(8))]
        strip = [Led(i, i / 7, 0.5, "strip") for i in range(8)]
        levels = audio.Levels()
        levels.bands = [1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        colors = effects.pc_sound(levels, keys + strip, effects.NOON, 0.0)
        lit = lambda color: max(color[:3]) > 128
        column = lambda c: [lit(colors[row * 8 + c]) for row in range(5)]  # from the top row down
        self.assertEqual(column(0), [True] * 5)                         # full bass: the whole column
        self.assertEqual(column(1), [False, False, True, True, True])   # half: the lower rows
        self.assertEqual(column(7), [False] * 5)
        self.assertEqual([lit(c) for c in colors[40:]], [True, True] + [False] * 6)

    def test_report_names_what_cannot_be_reached(self):
        class Fake:
            backends, problems = [type("B", (), {"name": "iCUE"})()], {"OpenRGB": "no server"}

            def describe(self):
                return [{"name": "K100 RGB", "leds": 190, "via": "iCUE"}]

        usb = [{"vendor": "Corsair", "name": "K100"}, {"vendor": "Razer", "name": "Viper"}]
        out = devices.report(Fake(), usb)
        self.assertEqual([d["name"] for d in out["found"]], ["Viper"])
        self.assertEqual(out["found"][0]["hint"], "openrgb")


if __name__ == "__main__":
    unittest.main()
