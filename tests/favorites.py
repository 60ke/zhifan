"""Favorite shortcuts, filtering and selection on a private 1920x1080 Xvfb."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}

    def favorites():
        with sqlite3.connect(path) as db:
            return [r[0] for r in db.execute("SELECT id FROM clips WHERE favorite=1 ORDER BY id")]

    def toggle():
        key("Control_L", "Shift_L", "f")
        time.sleep(0.3)

    for width in (1920, 1200):
        focus(windows[width])
        key("Home")
        key("Control_L", "c")
        expect("three")
        key("space")
        click(windows[width], 320, 22)
        assert favorites() == [3], favorites()
        with sqlite3.connect(path) as db:
            db.execute("UPDATE clips SET favorite=0 WHERE id=3")
        time.sleep(1.6)
        click(windows[width], 320, 22)  # refresh reflected the external removal
        assert favorites() == [3], favorites()
        key("Alt_L", "Right")
        click(windows[width], 320, 22)
        assert favorites() == [2, 3], favorites()
        key("Shift_L", "f")
        key("Alt_L", "Left")
        click(windows[width], 320, 22)
        assert favorites() == [], favorites()
        key("Escape")
        expect("three")
        key("f")
        key("f")  # an explicit add cannot accidentally unstar
        key("Down")
        key("space")
        key("f")
        key("Escape")
        key("Down")
        key("f")
        assert favorites() == [1, 2, 3], favorites()
        expect("three")
        toggle()
        key("Down")
        key("space")
        key("Shift_L", "f")
        key("Control_L", "c")
        expect("one")
        assert favorites() == [1, 3], favorites()
        key("Shift_L", "f")
        key("Control_L", "c")
        expect("three")
        key("Shift_L", "f")
        assert favorites() == []
        key("Return")
        expect("three")
        toggle()
        key("Control_L", "f")
        replace("tw")
        key("Escape")
        time.sleep(0.3)
        key("f")
        toggle()
        key("Control_L", "c")
        expect("two")
        key("Shift_L", "f")
        toggle()
        key("Control_L", "c")
        expect("two")
        assert favorites() == []
        print(f"{width}px: favorite add, preview removal, adjacent row, empty state and retained query OK")


if __name__ == "__main__":
    run(check)
