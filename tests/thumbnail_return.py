"""Measure reverse scrolling and verify replaced pixels on an isolated Xvfb."""
import sqlite3
import time
from pathlib import Path

from batch import X, d, key, run, xtest
from edit import focus
from thumbnails import red
from wheel import wheel


def wait_red(dock, expected):
    start = time.monotonic()
    while time.monotonic() - start < 8:
        if red(dock, 0) == expected:
            return time.monotonic() - start
        time.sleep(.01)
    raise AssertionError(f"expected red={expected}")


def check(path):
    time.sleep(1.8)
    dock = next(w for w in d.screen().root.query_tree().children
                if w.get_geometry().width == 1920)
    focus(dock)
    g = dock.get_geometry()
    xtest.fake_input(d, X.MotionNotify, x=g.x + 800, y=g.y + 165)
    d.sync()
    design = Path(__file__).resolve().parents[1] / "design"
    icon = (design / "B0.png").read_bytes()
    other = (design / "runtime-settings.png").read_bytes()
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)", [(f"row {i}",) for i in range(20)])
        row = db.execute("INSERT INTO clips(body) VALUES('image')").lastrowid
        db.execute("INSERT INTO images(id,png) VALUES(?,?)", (row, icon))
    key("Home")
    wait_red(dock, True)
    for _ in range(3):
        wheel(5, 3, .45)
        assert not red(dock, 0)
        wheel(4, 3, 0)
        print(f"wheel reversal to visible icon: {wait_red(dock, True)*1000:.0f} ms")
        time.sleep(.35)
    wheel(5, 3, .45)
    with sqlite3.connect(path) as db:
        db.execute("UPDATE images SET png=? WHERE id=?", (other, row))
    time.sleep(1.6)
    wheel(4, 3, .8)
    assert not red(dock, 0), "offscreen thumbnail showed obsolete pixels"
    with sqlite3.connect(path) as db:
        db.execute("UPDATE images SET png=? WHERE id=?", (icon, row))
    wait_red(dock, True)
    print("Offscreen and visible PNG replacement refreshed the thumbnail")


if __name__ == "__main__":
    run(check)
