"""The sound of the films: a tune of our own and a few noises, all made here."""
import numpy as np

RATE = 48000
BEAT = 0.5  # seconds: 120 beats a minute, ten frames


def _low(x, hz, order=2):
    """Without what lies above `hz`."""
    f = np.fft.rfftfreq(x.shape[0], 1 / RATE)
    return np.fft.irfft(np.fft.rfft(x, axis=0) / (1 + (f / hz) ** (2 * order))[:, None] ** 0.5, x.shape[0], axis=0)


def _high(x, hz):
    f = np.fft.rfftfreq(x.shape[0], 1 / RATE)
    k = (f / hz) ** 2
    return np.fft.irfft(np.fft.rfft(x, axis=0) * (k / (1 + k))[:, None], x.shape[0], axis=0)


def _bright(x, slope):
    f = np.fft.rfftfreq(x.shape[0], 1 / RATE)
    return np.fft.irfft(np.fft.rfft(x, axis=0) * (np.clip(f / 110, 1, 70) ** slope)[:, None], x.shape[0], axis=0)


def _put(out, at, sound, gain=1.0, pan=0.0):
    i = int(at * RATE)
    if i >= len(out) or i < 0:
        return
    part = sound[: len(out) - i]
    out[i:i + len(part), 0] += part * gain * (1 - max(0, pan))
    out[i:i + len(part), 1] += part * gain * (1 + min(0, pan))


def _saw(hz, n, voices=5, spread=0.006, seed=0):
    t, r = np.arange(n) / RATE, np.random.default_rng(seed)
    return sum(2 * ((t * hz * (1 + spread * (k - (voices - 1) / 2) / voices) + r.random()) % 1) - 1 for k in range(voices)) / voices


def _note(n):
    return 440 * 2 ** ((n - 69) / 12)


CHORDS = [(57, 60, 64, 67), (53, 57, 60, 64), (48, 55, 60, 64), (55, 59, 62, 66)]  # a bar each


def tune(seconds):
    """Its parts, so that every scene can have its own mix: drums, bass, chords, melody."""
    n = int(seconds * RATE) + RATE
    drums, bass, chords, melody = (np.zeros((n, 2)) for _ in range(4))
    t = np.arange(int(0.34 * RATE)) / RATE
    kick = np.sin(2 * np.pi * (48 * t + 34 * (1 - np.exp(-t * 32)) / 8)) * np.exp(-t * 9.5) + 0.35 * np.exp(-t * 300)
    r = np.random.default_rng(1)
    noise = r.standard_normal((RATE, 1))
    clap = (_low(_high(noise, 900), 7000)[:, 0] * (np.exp(-np.arange(RATE) / RATE * 16) + 0.6 * np.exp(-(((np.arange(RATE) / RATE) % 0.012) * 260)) * (np.arange(RATE) < 0.036 * RATE)))[: int(0.4 * RATE)]
    hat = _high(noise, 7500)[:, 0][: int(0.09 * RATE)] * np.exp(-np.arange(int(0.09 * RATE)) / RATE * 60)
    duck = np.ones(n)
    for b in range(int(seconds / BEAT) + 1):
        at = b * BEAT
        _put(drums, at, kick, 0.95)
        i = int(at * RATE)
        m = min(n - i, int(BEAT * RATE))
        duck[i:i + m] = 1 - 0.75 * np.exp(-np.arange(m) / RATE * 9)
        if b % 2:
            _put(drums, at, clap, 0.42)
        for h in range(4):
            _put(drums, at + h * BEAT / 4, hat, 0.20 if h == 2 else 0.09, 0.3 if h % 2 else -0.3)
        chord = CHORDS[b // 4 % 4]
        for h in range(4):
            m = int(BEAT / 4 * RATE)
            env = np.exp(-np.arange(m) / RATE * 10)
            _put(bass, at + h * BEAT / 4, _saw(_note(chord[0] - 24 + (12 if h == 3 else 0)), m, 3, 0.004, b) * env, 0.5)
            high = chord[(b * 4 + h) * 3 % 4] + (12 if h % 2 else 24)
            m2 = int(0.32 * RATE)
            pluck = _saw(_note(high), m2, 2, 0.003, h) * np.exp(-np.arange(m2) / RATE * 13)
            for echo in range(3):
                _put(melody, at + h * BEAT / 4 + echo * BEAT * 0.75, pluck, 0.22 * 0.42 ** echo, 0.55 * (-1) ** (h + echo))
        if b % 4 == 0:
            m = min(int(4 * BEAT * RATE) + 4000, n - i)
            env = np.minimum(1, np.arange(m) / 6000) * np.minimum(1, (m - np.arange(m)) / 4000)
            for k, note in enumerate(chord):
                _put(chords, at, _saw(_note(note), m, 6, 0.012, k) * env, 0.16, (-0.7, 0.3, -0.2, 0.7)[k])
    # bright like a finished record: without this the bass alone would move the lights
    return {"drums": _bright(drums, 0.72) * 0.62, "bass": _bright(_low(bass, 1400), 0.5) * 0.30 * duck[:, None], "chords": _bright(_low(chords, 5200), 0.78) * 1.0 * (0.35 + 0.65 * duck)[:, None],
            "melody": _bright(_low(melody, 9000), 0.85) * 1.9}


MIX = {  # how loud each part is, how muffled all of it, and the noises
    "sunset": dict(drums=0.35, bass=0.6, chords=1.2, melody=0.8),
    "music": dict(drums=1.0, bass=1.1, chords=0.9, melody=1.1),
    "blast": dict(drums=0.8, bass=0.9, chords=0.6, melody=0.6),
    "shots": dict(drums=0.7, bass=1.0, chords=0.35, melody=0.2),
    "fire": dict(drums=0.35, bass=0.6, chords=0.7, melody=0.2, muffled=2200, flames=0.5),
    "police": dict(drums=0.9, bass=1.2, chords=0.4, melody=0.3, siren=0.30),
    "low": dict(drums=0.25, bass=0.25, chords=0.6, melody=0.15, muffled=380, heart=1.3),
    "storm": dict(drums=0.25, bass=0.35, chords=0.8, melody=0.25, muffled=1600, rain=0.30),
    "water": dict(drums=0.35, bass=0.5, chords=1.1, melody=0.6, muffled=520, bubbles=0.35),
}


def boom(seconds=2.6):
    n = int(seconds * RATE)
    t = np.arange(n) / RATE
    noise = np.random.default_rng(3).standard_normal((n, 1))
    body = _low(noise, 320)[:, 0] * np.exp(-t * 2.4) * 5
    crack = _low(noise, 5000)[:, 0] * np.exp(-t * 26) * 0.9
    return np.tanh(1.6 * (body + crack + 1.2 * np.sin(2 * np.pi * (38 * t + 6 * (1 - np.exp(-t * 9)))) * np.exp(-t * 2.6))) * 0.8


def shot(seconds=0.7):
    n = int(seconds * RATE)
    t = np.arange(n) / RATE
    noise = np.random.default_rng(12).standard_normal((n, 1))
    crack = _low(noise, 7000)[:, 0] * np.exp(-t * 55) * 2.2
    body = _low(noise, 900)[:, 0] * np.exp(-t * 16) * 2.4
    return np.tanh(1.5 * (crack + body + np.sin(2 * np.pi * (70 * t + 3 * (1 - np.exp(-t * 40)))) * np.exp(-t * 20))) * 0.62


def thunder():
    n = int(3.0 * RATE)
    t = np.arange(n) / RATE
    r = np.random.default_rng(8)
    noise = r.standard_normal((n, 1))
    roll = np.interp(t, np.linspace(0, 3, 22), r.uniform(0.25, 1.0, 22))
    return np.tanh(1.4 * (_low(noise, 170)[:, 0] * 7 * np.exp(-t * 1.3) * roll + _low(noise, 3500)[:, 0] * np.exp(-t * 14) * 0.6)) * 0.62


def score(scenes, seconds):
    """`scenes`: [(from, to, name, moments of the blast or of the shots)]. Samples from -1 to 1, two sides."""
    parts = tune(seconds)
    n = len(parts["drums"])
    out, t = np.zeros((n, 2)), np.arange(n) / RATE
    r = np.random.default_rng(5)
    for start, end, name, _ in scenes:
        m = MIX[name]
        a, b = max(0, int((start - 0.05) * RATE)), min(n, int((end + 0.05) * RATE))
        part = sum(parts[k][a:b] * m.get(k, 0) for k in parts)
        if "muffled" in m:
            part = _low(part, m["muffled"])
        time = t[a:b]
        if "siren" in m:
            wail = 2 * np.pi * np.cumsum(780 + 420 * np.sin(2 * np.pi * 0.33 * (time - start) - 1.2)) / RATE
            part += (_low(np.sign(np.sin(wail))[:, None], 2300) * m["siren"] * 0.6) * np.array([[0.8, 1.0]])
        if "heart" in m:
            beat = (time * 1.1 + 0.25) % 1.0  # together with the light
            for shift, loud in ((0.80, 1.0), (0.05, 0.65)):
                q = (beat - shift) % 1.0 / 1.1
                part += (np.sin(2 * np.pi * (46 * q + 3 * (1 - np.exp(-q * 40)))) * np.exp(-q * 14) * m["heart"] * loud)[:, None]
        if "rain" in m:
            part += _low(_high(r.standard_normal((b - a, 2)), 700), 7000) * m["rain"] * 0.5
        if "flames" in m:
            part += _low(r.standard_normal((b - a, 2)), 260) * m["flames"] * 1.6 * (0.8 + 0.2 * np.sin(time * 5) * np.sin(time * 1.7))[:, None]
            for _ in range(int((end - start) * 14)):
                q = np.arange(int(0.02 * RATE)) / RATE
                _put(part, r.uniform(0, max(0.01, end - start - 0.05)), _high(r.standard_normal((len(q), 1)), 1500)[:, 0] * np.exp(-q * 380), m["flames"] * r.uniform(0.3, 1.6), r.uniform(-0.8, 0.8))
        if "bubbles" in m:
            for _ in range(int((end - start) * 7)):
                q = np.arange(int(0.09 * RATE)) / RATE
                _put(part, r.uniform(0, max(0.01, end - start - 0.1)), np.sin(2 * np.pi * (r.uniform(300, 700) * q + 2600 * q * q)) * np.sin(np.pi * q / 0.09) ** 2, m["bubbles"] * r.uniform(0.2, 0.7), r.uniform(-0.8, 0.8))
        fade = np.clip(np.minimum((time - start + 0.05) / 0.1, (end + 0.05 - time) / 0.1), 0, 1)
        out[a:b] += part * fade[:, None]
    for _, _, name, moments in scenes:
        deep, long, noise, loud = (0.35, 0.12, shot(), 0.9) if name == "shots" else (0.75, 0.8, boom(), 1.1)
        for at in moments:
            i = int(at * RATE)
            out[i:] *= 1 - deep * np.exp(-np.arange(n - i) / RATE / long)[:, None]
            _put(out, at, noise, loud)
    return np.tanh(out[: int(seconds * RATE)] * 0.36)


def save(samples, file, header=True):
    data = (np.clip(samples, -1, 1) * 32000).astype("<i2")
    if not header:
        data.tofile(file)
        return
    import wave
    with wave.open(str(file), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(data.tobytes())
