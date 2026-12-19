"""Looks at the screen for the ambilight: a few coarse cells of colour, a few times a second. Nothing is
kept and nothing leaves this file but those cells. Windows only for now."""
import struct
import sys
import threading

WIDTH, HEIGHT = 16, 9


def screens():
    """Every screen as (left, top, width, height), the main one first, the others from left to right."""
    if sys.platform != "win32":
        return []
    import ctypes
    from ctypes import wintypes
    found = []

    def one(_monitor, _dc, rect, _data):
        r = rect.contents
        found.append((r.left, r.top, r.right - r.left, r.bottom - r.top))
        return 1

    kind = ctypes.WINFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p, ctypes.POINTER(wintypes.RECT), ctypes.c_void_p)
    ctypes.windll.user32.EnumDisplayMonitors(None, None, kind(one), None)
    return sorted(found, key=lambda s: ((s[0], s[1]) != (0, 0), s[0], s[1]))


def grab(screen=0, width=WIDTH, height=HEIGHT):
    """Screen number `screen` of `screens()` as `height` rows of `width` colours (r, g, b)."""
    if sys.platform != "win32":
        raise OSError("The ambilight needs Windows for now.")
    import ctypes
    known = screens()
    left, top, wide, high = known[screen] if screen < len(known) else known[0]
    user, gdi = ctypes.windll.user32, ctypes.windll.gdi32
    P, I = ctypes.c_void_p, ctypes.c_int
    user.GetDC.restype = gdi.CreateCompatibleDC.restype = gdi.CreateCompatibleBitmap.restype = gdi.SelectObject.restype = P
    user.GetDC.argtypes, user.ReleaseDC.argtypes = [P], [P, P]
    gdi.CreateCompatibleDC.argtypes, gdi.CreateCompatibleBitmap.argtypes = [P], [P, I, I]
    gdi.SelectObject.argtypes, gdi.SetStretchBltMode.argtypes = [P, P], [P, I]
    gdi.StretchBlt.argtypes = [P, I, I, I, I, P, I, I, I, I, ctypes.c_uint32]
    gdi.GetDIBits.argtypes = [P, P, ctypes.c_uint, ctypes.c_uint, P, P, ctypes.c_uint]
    gdi.DeleteObject.argtypes = gdi.DeleteDC.argtypes = [P]
    desktop = user.GetDC(None)
    memory = gdi.CreateCompatibleDC(desktop)
    bitmap = gdi.CreateCompatibleBitmap(desktop, width, height)
    try:
        before = gdi.SelectObject(memory, bitmap)
        gdi.SetStretchBltMode(memory, 4)  # HALFTONE: every cell is the average of its part of the screen
        done = gdi.StretchBlt(memory, 0, 0, width, height, desktop, left, top, wide, high, 0x00CC0020)
        gdi.SelectObject(memory, before)
        header = ctypes.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0), 64)
        pixels = ctypes.create_string_buffer(width * height * 4)
        if not done or gdi.GetDIBits(memory, bitmap, 0, height, pixels, header, 0) != height:
            raise OSError("The screen cannot be read.")
    finally:
        gdi.DeleteObject(bitmap)
        gdi.DeleteDC(memory)
        user.ReleaseDC(None, desktop)
    raw = pixels.raw
    return [[(raw[i + 2], raw[i + 1], raw[i]) for i in range(row * width * 4, (row + 1) * width * 4, 4)]
            for row in range(height)]


class Watcher(threading.Thread):
    """Reads the screen only while `wanted` is set. `grid` is the latest picture, or None."""

    def __init__(self, grab=grab):
        super().__init__(daemon=True)
        self.grab, self.grid, self.problem, self.screen = grab, None, "", 0
        self.wanted, self.stopping = threading.Event(), threading.Event()

    def run(self):
        while not self.stopping.is_set():
            if not self.wanted.wait(0.5):
                self.grid = None
                continue
            try:
                self.grid, self.problem = self.grab(self.screen), ""
                self.stopping.wait(0.17)  # about five pictures a second: reading the screen is the costly part
            except OSError as why:
                self.grid, self.problem = None, str(why)
                self.stopping.wait(5)

    def close(self):
        self.stopping.set()
