"""`python -m vice_lights --check`: plays the tour without any light and checks what would be sent."""
from . import audio, config, effects, ha
from .config import ROLES


def check():
    fx = dict(config.DEFAULTS["effects"])
    for minute in range(24 * 60):
        color, level = effects.sky(minute / 60)
        assert all(0 <= c <= 255 for c in color) and 0 < level <= 255
    leds = [effects.Led(i, i / 11) for i in range(12)]
    for calm in (False, True):
        fx["calm"] = calm
        alerts, director = effects.Alerts(), effects.Director()
        t, busiest, fastest = 0.0, 0.0, 99.0
        sent, changed_at = {}, {}
        for seconds, title, changes in effects.TOUR:
            changes = dict(changes)
            music = changes.pop("music", 0)
            state, count = effects.NOON._replace(**changes), 0
            for _ in range(int(seconds * effects.FPS)):
                t += 1 / effects.FPS
                alerts.update(state, t, fx)
                levels = audio.synthetic(t) if music else None
                looks = director.look(alerts, state, t, fx, levels)
                assert set(looks) == set(ROLES), title
                base = effects.pc_sound(levels, leds, state, t) if music and fx["sound_pc"] else effects.pc_base(looks, leds)
                colors = alerts.pc(t, leds, fx, base)
                assert len(colors) == len(leds) and all(len(c) == 4 and all(0 <= v <= 255 for v in c) for c in colors)
                for place, look in looks.items():
                    assert 0 <= look.level <= 255 and all(0 <= c <= 255 for c in look.color), (title, look)
                    if ha.differs(look, sent.get(place)):
                        if place in ("left", "right") and alerts.stars and sent.get(place):
                            fastest = min(fastest, t - changed_at.get(place, -99))
                        sent[place], changed_at[place] = look, t
                        count += 1
            if not music:  # with music every place wants a new look all the time; the sender itself holds the limit
                busiest = max(busiest, count / seconds)
            if not calm:
                print(f"{count / seconds:5.1f} commands/s  {title}")
        assert busiest <= ha.MAX_PER_SECOND, busiest
        assert fastest >= 0.39, fastest  # police in the room never swaps faster than this (seizure risk)
        print(f"{'calm' if calm else 'normal'}: at most {busiest:.1f} commands/s, police swaps every {fastest:.2f} s or slower")
    print("ok")
