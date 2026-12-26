"""Preserve the viewport across Locate and filtered edits on batch.py's Xvfb."""
import sqlite3
import time

from batch import X, d, key, run, xtest
from edit import focus, replace
from wheel import copy, wheel


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)",
                       [(f"row {i}",) for i in range(200)])
    time.sleep(1.6)
    for width in (1920, 1200):
        window = windows[width]
        focus(window)
        g = window.get_geometry()
        xtest.fake_input(d, X.MotionNotify, x=g.x + 420, y=g.y + 180)
        d.sync()
        key("slash")
        replace("row")
        key("Escape")
        time.sleep(0.5)
        wheel(5, 35)
        leading = copy("Alt_L", "1")
        assert leading == copy("Control_L", "c")
        assert leading.startswith("row ")
        key("l")
        time.sleep(0.55)
        assert copy("Alt_L", "1") != leading
        assert copy("Control_L", "c") == leading
        with sqlite3.connect(path) as db:
            db.execute("INSERT INTO clips(body) VALUES(?)", (f"row new {width}",))
        time.sleep(1.5)
        key("Escape")
        time.sleep(0.5)
        assert copy("Control_L", "c") == leading
        restored = copy("Alt_L", "1")
        assert restored == leading, (leading, restored)
        key("Down")
        chosen = copy("Control_L", "c")
        key("t")
        replace("project")
        key("Control_L", "s")
        time.sleep(0.6)
        assert copy("Control_L", "c") == chosen
        assert copy("Alt_L", "1") == leading
        if width == 1200:
            # The second visible row now fits near the top of a shorter window.
            key("l")
            time.sleep(0.5)
            window.configure(height=400)
            d.sync()
            time.sleep(0.5)
            key("Escape")
            time.sleep(0.5)
            assert copy("Control_L", "c") == chosen
            assert copy("Alt_L", "1") == chosen
            print("History resize preserves relative position")
        print(f"{width}px: locate, live insertion, return and filtered tag save keep position")


if __name__ == "__main__":
    run(check)
