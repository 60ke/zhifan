"""Verify compact settings change real wheel travel in both open windows."""
import sqlite3
import time

from batch import X, d, key, run, xtest
from edit import focus
from wheel import copy, wheel


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    dock = windows[1920]
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body,created) VALUES(?,?)",
                       [(f"card {i}", 3000000000-i) for i in range(1, 101)])
    time.sleep(1.5)

    for steps, setting, sizes in [(3, "fine", (2, 5)), (1, "fast", (5, 18)),
                                  (2, "normal", (3, 9))]:
        focus(dock)
        key("Control_L", "comma")
        for _ in range(steps):
            key("Shift_L", "Tab")
        key("Return")
        with sqlite3.connect(path) as db:
            value = db.execute("SELECT value FROM settings WHERE key='wheel_step'").fetchone()
            assert value == (setting,), value
        key("Escape")
        for width, first in zip((1920, 1200), sizes):
            window = windows[width]
            focus(window)
            g = window.get_geometry()
            xtest.fake_input(d, X.MotionNotify, x=g.x + 400, y=g.y + 160)
            d.sync()
            key("Home")
            wheel(5, 4)
            actual = copy("Alt_L", "1")
            assert actual == f"card {first}", (setting, width, first, actual)
            wheel(4, 4)
            assert copy("Alt_L", "1") == "card 1"
        print(f"{setting}: dock and history use the same wheel setting, reverse to start")


if __name__ == "__main__":
    run(check)
