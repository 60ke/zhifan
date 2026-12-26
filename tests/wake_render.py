"""Measure shortcut-to-current-card latency on a private 1920x1080 Xvfb."""
import asyncio
import sqlite3
import statistics
import time

from Xlib import X, XK, display
from Xlib.ext import xtest

import background
from solid_png import png


async def exercise(bus, watcher, app, path):
    await asyncio.wait_for(watcher.service, 8)
    await asyncio.sleep(1.5)
    d = display.Display()
    root = d.screen().root
    panel = next(w for w in root.query_tree().children if w.get_geometry().width == 1920)
    target = root.create_window(10, 10, 200, 100, 0, X.CopyFromParent)
    target.map()
    panel.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    await asyncio.sleep(0.3)

    def keys(*names):
        codes = [d.keysym_to_keycode(XK.string_to_keysym(k)) for k in names]
        for code in codes:
            xtest.fake_input(d, X.KeyPress, code)
        for code in reversed(codes):
            xtest.fake_input(d, X.KeyRelease, code)
        d.sync()

    async def wait_for(condition, label):
        deadline = time.monotonic() + 3
        while not condition():
            assert time.monotonic() < deadline, label
            await asyncio.sleep(0.005)
        return time.monotonic()

    def pixels(x, y, width, height):
        return panel.get_image(x, y, width, height, X.ZPixmap, 0xffffffff).data

    # Record a reference for the active border on the default light theme.
    # The pointer stays outside the card, so hover cannot imitate selection.
    border = pixels(8, 95, 6, 36)
    assert any(b > 190 and r < 70 for b, r in zip(border[0::4], border[2::4]))

    def body():
        return pixels(18, 92, 228, 32)

    labels = ["MMM", "MMMMMMMMMMMM"]
    references = {}
    timings = {"text": [], "png": []}

    async def measure(label, color=None):
        keys("Escape")
        await wait_for(lambda: panel.get_attributes().map_state == X.IsUnmapped, "hide")
        target.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        with sqlite3.connect(path) as db:
            row = db.execute("INSERT INTO clips(body) VALUES(?)", (label,))
            if color:
                db.execute("INSERT INTO images(id,png) VALUES(?,?)", (row.lastrowid, png(color)))

        start = time.monotonic()
        keys("Control_L", "Alt_L", "v")
        focused = await wait_for(lambda: d.get_input_focus().focus == panel, "focus")
        if not color and label not in references:
            # Calibrate against this machine's font rendering, outside timed runs.
            await asyncio.sleep(0.65)
            references[label] = body()
            assert pixels(8, 95, 6, 36) == border
            return

        def ready():
            if pixels(8, 95, 6, 36) != border:
                return False
            if color:
                return pixels(90, 120, 80, 64).count(color[::-1]) > 3000
            return body() == references[label]

        visible = await wait_for(ready, f"missing current card: {label}")
        kind = "png" if color else "text"
        sample = ((focused - start) * 1000, (visible - start) * 1000)
        timings[kind].append(sample)
        print(f"{kind} focus {sample[0]:.1f}ms, current card {sample[1]:.1f}ms")
        await asyncio.sleep(0.15)

    for label in labels:
        await measure(label)
    assert references[labels[0]] != references[labels[1]]
    for i in range(10):
        await measure(labels[i % 2])
        await measure(f"photo {i}", bytes([31, 70 + i * 15, 177]))
    for kind, samples in timings.items():
        focus, visible = zip(*samples)
        print(f"{kind} n={len(samples)} median focus {statistics.median(focus):.1f}ms, "
              f"median visible {statistics.median(visible):.1f}ms, max visible {max(visible):.1f}ms")
    d.close()


if __name__ == "__main__":
    asyncio.run(background.main(exercise))
