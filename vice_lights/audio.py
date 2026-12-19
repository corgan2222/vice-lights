"""Listens to what the computer plays, for the sound mode: the game's radio and club music become levels
for the lights. Nothing is recorded or kept: each short piece of sound is turned into a few numbers and dropped.
Windows: the output device's loopback (WASAPI). Linux: the monitor of the default output (`parec`)."""
import array
import cmath
import math
import struct
import subprocess
import sys
import threading
import time

BANDS = 8
EDGES = [40, 90, 180, 350, 700, 1400, 2800, 5600, 12000]   # Hz; the bands are the gaps between them
WINDOW = 1024           # samples per look: 21 ms at 48 kHz, enough for a 47 Hz bass line
SILENT = 0.0008         # below this, a level is noise, not music


class Unavailable(Exception):
    """Sound cannot be heard on this computer; the text says why."""


def fft(values):
    """The spectrum of 2**n real samples, plain radix-2: small and quick enough for 1024 samples 20 times a second."""
    n = len(values)
    out = [values[int(format(i, f"0{n.bit_length() - 1}b")[::-1], 2)] for i in range(n)] if n > 1 else list(values)
    size = 2
    while size <= n:
        step = cmath.exp(-2j * math.pi / size)
        for start in range(0, n, size):
            w = 1 + 0j
            for k in range(start, start + size // 2):
                a, b = out[k], out[k + size // 2] * w
                out[k], out[k + size // 2] = a + b, a - b
                w *= step
        size *= 2
    return out


HANN = [0.5 - 0.5 * math.cos(2 * math.pi * i / (WINDOW - 1)) for i in range(WINDOW)]


def bands(mono, rate):
    """Loudness of each band of one window of samples (-1..1), not yet scaled to 0..1."""
    spectrum = fft([s * w for s, w in zip(mono, HANN)])
    out = []
    for low, high in zip(EDGES, EDGES[1:]):
        first = max(1, round(low * WINDOW / rate))
        last = max(first + 1, min(WINDOW // 2, round(high * WINDOW / rate)))
        out.append(math.sqrt(sum(abs(c) ** 2 for c in spectrum[first:last]) / (last - first)) / (WINDOW / 4))
    return out


class Levels:
    """Smoothed levels from 0 to 1. The loudest moments of the last half minute count as 1, so quiet and loud
    music both move the lights; a rising band is followed at once, a falling one sinks slowly."""

    def __init__(self):
        self.bands = [0.0] * BANDS
        self.left = self.right = 0.0
        self.peak = SILENT * 4
        self.thump = 0.0                # how steady the bass is: high in a club, low for talk and street noise
        self.heard_at = -math.inf       # the last moment with music
        self.since = None               # since when there has been music without a break

    def feed(self, left, right, rate, now, calm=False):
        raw = bands([(a + b) / 2 for a, b in zip(left, right)], rate)
        loudest = max(raw)
        self.peak = max(self.peak * 0.998, loudest, SILENT * 4)
        fall = 0.93 if calm else 0.75
        for i, value in enumerate(raw):
            level = min(1.0, value / self.peak) if value > SILENT else 0.0
            self.bands[i] = level if level > self.bands[i] and not calm else self.bands[i] * fall + level * (1 - fall)
        self.thump = self.thump * 0.97 + self.bands[0] * 0.03
        for side, samples in (("left", left), ("right", right)):
            level = min(1.0, math.sqrt(sum(s * s for s in samples) / len(samples)) / (self.peak * 3))
            setattr(self, side, max(level, getattr(self, side) * fall))
        if loudest > SILENT:
            self.heard_at = now
            self.since = self.since if self.since is not None else now
        elif now - self.heard_at > 1.5:
            self.since = None

    def quiet(self, now):
        """No sound arrived: everything sinks."""
        self.bands = [b * 0.8 for b in self.bands]
        self.left, self.right = self.left * 0.8, self.right * 0.8
        self.thump *= 0.97
        if now - self.heard_at > 1.5:
            self.since = None

    def music_for(self, now):
        """Seconds of music without a break, 0 when there is none."""
        return now - self.since if self.since is not None and now - self.heard_at < 1.5 else 0.0


def synthetic(t):
    """Levels of a made-up tune, for the tour: a bass drum, a wandering melody, hi-hats."""
    levels = Levels()
    beat = (t * 2) % 1.0
    levels.bands = [max(0.0, 1 - beat * 3), max(0.0, 0.9 - beat * 2)] + [
        0.25 + 0.75 * max(0.0, math.sin(t * (1.3 + i * 0.37) + i)) ** 2 for i in range(4)] + [
        0.8 if (t * 4) % 1.0 < 0.25 else 0.2, 0.6 if (t * 8) % 1.0 < 0.3 else 0.1]
    levels.left = 0.4 + 0.5 * max(0.0, math.sin(t * 1.7))
    levels.right = 0.4 + 0.5 * max(0.0, math.sin(t * 1.7 + 2))
    levels.since, levels.heard_at, levels.thump = t - 60, t, 0.6
    return levels


class Listener(threading.Thread):
    """Hears the computer's output while `wanted` is set, and keeps `levels` up to date."""

    def __init__(self):
        super().__init__(daemon=True)
        self.levels = Levels()
        self.calm = False
        self.wanted = threading.Event()
        self.stopping = threading.Event()
        self.problem = ""

    def run(self):
        while not self.stopping.is_set():
            if not self.wanted.wait(0.5):
                continue
            try:
                source = Loopback() if sys.platform == "win32" else Monitor()
            except Unavailable as why:
                self.problem = str(why)
                self.stopping.wait(30)  # an output device may be plugged in later
                continue
            self.problem = ""
            left, right = array.array("f"), array.array("f")
            every = max(1, source.rate // 44100)  # a studio device at 192 kHz: every fourth sample is enough
            try:
                while self.wanted.is_set() and not self.stopping.is_set():
                    a, b = source.read()
                    left.extend(a[::every])
                    right.extend(b[::every])
                    now = time.monotonic()
                    if len(left) >= WINDOW:
                        self.levels.feed(left[-WINDOW:], right[-WINDOW:], source.rate / every, now, self.calm)
                        del left[:], right[:]
                    elif not a:
                        self.levels.quiet(now)
                        time.sleep(0.02)
            except (OSError, Unavailable) as error:  # the device was unplugged or changed
                self.problem = str(error)
                self.stopping.wait(2)
            finally:
                source.close()
                self.levels = Levels()

    def close(self):
        self.stopping.set()
        self.wanted.set()
        self.join(3)


class Monitor:
    """Linux: PulseAudio's or PipeWire's monitor of the default output, read through `parec`."""

    rate = 44100

    def __init__(self):
        try:
            self.process = subprocess.Popen(
                ["parec", "--format=float32le", f"--rate={self.rate}", "--channels=2", "--latency-msec=20",
                 "--device=@DEFAULT_MONITOR@"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        except OSError:
            raise Unavailable("Sound mode needs `parec` (PulseAudio or pipewire-pulse) on Linux.")

    def read(self):
        data = self.process.stdout.read(8 * 882)  # 20 ms
        if not data:
            raise Unavailable("parec stopped.")
        samples = array.array("f")
        samples.frombytes(data[:len(data) - len(data) % 8])
        return samples[0::2], samples[1::2]

    def close(self):
        self.process.kill()


class Loopback:
    """Windows: what the default output device plays, through WASAPI's loopback. Plain COM calls by their
    place in each interface's table, so that no extra package is needed."""

    def __init__(self):
        import ctypes
        from ctypes import POINTER, byref, c_int64, c_uint32, c_void_p

        self.ctypes = ctypes
        ole = ctypes.OleDLL("ole32")
        ole.CoInitializeEx(None, 0)

        def guid(text):
            raw = (ctypes.c_byte * 16)()
            ole.CLSIDFromString(ctypes.c_wchar_p(text), byref(raw))
            return raw

        def call(pointer, index, *args):
            """Method number `index` of a COM object; raises when it reports a failure."""
            table = ctypes.cast(pointer, POINTER(POINTER(c_void_p))).contents
            kinds = [type(a) if isinstance(a, ctypes._SimpleCData) else c_void_p for a in args]  # byref() goes as a pointer
            function = ctypes.WINFUNCTYPE(ctypes.c_long, c_void_p, *kinds)(table[index])
            result = function(pointer, *args)
            if result < 0:
                raise Unavailable(f"The sound device refused (0x{result & 0xFFFFFFFF:08X}).")
            return result

        self.call = call
        enumerator, device, client, capture, fmt = c_void_p(), c_void_p(), c_void_p(), c_void_p(), c_void_p()
        try:
            ole.CoCreateInstance(byref(guid("{BCDE0395-E52F-467C-8E3D-C4579291692E}")), None, c_uint32(23),
                                 byref(guid("{A95664D2-9614-4F35-A746-DE8DB63617E6}")), byref(enumerator))
            call(enumerator, 4, c_uint32(0), c_uint32(0), byref(device))            # the default output
            call(device, 3, byref(guid("{1CB9AD4C-DBFA-4C32-B178-C2F568A703B2}")), c_uint32(23), c_void_p(), byref(client))
            call(client, 8, byref(fmt))                                              # the format it mixes in
            _tag, channels, rate, _bytes, _align, bits = struct.unpack_from("<HHIIHH", ctypes.string_at(fmt, 16))
            if bits != 32 or channels < 1:
                raise Unavailable("The sound device mixes in a format this mod does not read.")
            call(client, 3, c_uint32(0), c_uint32(0x00020000), c_int64(2_000_000), c_int64(0), fmt, c_void_p())  # shared, loopback, 200 ms
            call(client, 14, byref(guid("{C8ADBD64-E71E-48A0-A4DE-185C395CD317}")), byref(capture))
            call(client, 10)                                                         # start
        except OSError as error:
            raise Unavailable(f"No sound output to listen to ({error}).")
        finally:
            if fmt:
                ole.CoTaskMemFree(fmt)
        self.keep = (enumerator, device)
        self.client, self.capture, self.channels, self.rate = client, capture, channels, rate

    def read(self):
        """The next piece of sound as (left, right); two empty lists when nothing is being played."""
        ctypes = self.ctypes
        frames, flags, data = ctypes.c_uint32(), ctypes.c_uint32(), ctypes.c_void_p()
        self.call(self.capture, 5, ctypes.byref(frames))
        if not frames.value:
            return [], []
        self.call(self.capture, 3, ctypes.byref(data), ctypes.byref(frames), ctypes.byref(flags), ctypes.c_void_p(), ctypes.c_void_p())
        samples = array.array("f")
        if not flags.value & 2:  # 2: the device says this piece is silence
            samples.frombytes(ctypes.string_at(data, frames.value * self.channels * 4))
        self.call(self.capture, 4, frames)
        if not samples:
            return [], []
        return samples[0::self.channels], samples[1::self.channels] if self.channels > 1 else samples[0::self.channels]

    def close(self):
        try:
            self.call(self.client, 11)
        except Unavailable:
            pass
        for pointer in (self.capture, self.client, *self.keep):
            self.call(pointer, 2)  # Release
