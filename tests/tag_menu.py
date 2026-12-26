"""Exercise the selected card's keyboard tag menu on a private display."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from fast_search import burst
from reader import expect


def check(path):
    time.sleep(1.7)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executescript("""
        UPDATE clips SET tags='设计 ux project feature ui github blue' WHERE id=3;
        UPDATE clips SET tags='' WHERE id=2;
        UPDATE clips SET tags='blue red' WHERE id=1;
        """)
    time.sleep(1.4)
    for width in (1920, 1200):
        focus(windows[width])
        key("Home")
        key("Control_L", "c")
        expect("three")
        key("Down")
        key("g")
        key("Return")
        expect("three")
        key("g")
        key("t")
        key("a")
        key("Control_L", "s")
        time.sleep(0.65)
        with sqlite3.connect(path) as db:
            assert db.execute("SELECT tags FROM clips WHERE id=2").fetchone() == ("a",)
            db.execute("UPDATE clips SET tags='' WHERE id=2")
        time.sleep(1.4)
        key("Home")
        key("Down")
        key("Control_L", "c")
        expect("two")
        key("Home")
        key("g")
        key("Right")
        key("Escape")
        expect("two")
        key("g")
        key("End")
        key("Return")
        time.sleep(0.45)
        expect("two")
        key("Down")
        key("Control_L", "c")
        expect("one")
        key("Escape")
        time.sleep(0.4)
        key("Control_L", "c")
        expect("three")
        key("slash")
        burst("t", "h", "r", "Escape", "g", "Right", "Return")
        time.sleep(0.65)
        expect("three")
        key("End")
        key("space")
        time.sleep(0.5)
        key("End")
        key("Control_L", "c")
        expect("one")
        print(f"{width}px: empty menu, cancel, last label and rapid search OK")


if __name__ == "__main__":
    run(check)
