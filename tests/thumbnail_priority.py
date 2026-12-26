"""Measure the selected end card against six adjacent images on private Xvfb."""
import sqlite3
import time
from statistics import median

from batch import X, d, key, run
from edit import focus
from fast_search import burst
from solid_png import png


def check(path):
    time.sleep(1.8)
    dock = next(w for w in d.screen().root.query_tree().children
                if w.get_geometry().width == 1920)
    focus(dock)
    colors = [bytes([36, 80 + 20 * i, 176]) for i in range(7)]
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body, created) VALUES(?, 100)",
                       [(f"row {i}",) for i in range(40)])
        for i, color in enumerate(colors):
            row = db.execute("INSERT INTO clips(body,created) VALUES(?,?)", (f"image {i}", i+1))
            db.execute("INSERT INTO images(id,png) VALUES(?,?)", (row.lastrowid, png(color)))
    time.sleep(1.6)

    def visible():
        # Sample one narrow strip through the centers of all seven thumbnails.
        pixels = dock.get_image(0, 140, 1920, 6, X.ZPixmap, 0xffffffff).data
        return [pixels.count(color[::-1]) > 300 for color in colors]

    samples = []
    for _ in range(5):
        key("Home")
        time.sleep(0.35)
        assert not any(visible())
        start = time.monotonic()
        burst("End")
        shown = [None] * len(colors)
        while None in shown:
            flags = visible()
            elapsed = (time.monotonic() - start) * 1000
            assert elapsed < 5000, shown
            for i, present in enumerate(flags):
                if present and shown[i] is None:
                    shown[i] = elapsed
            time.sleep(.005)
        print("ms from End, selected first:", [round(v) for v in shown])
        samples.append((shown[0], min(shown), max(shown)))
    print("median selected and all visible (ms):", median(s[0] for s in samples),
          median(s[2] for s in samples))
    assert all(selected == first for selected, first, _ in samples), samples


if __name__ == "__main__":
    run(check)
