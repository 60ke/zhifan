"""Clickable labels use rendered order and never copy their card."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus
from reader import expect


def check(path):
    time.sleep(1.7)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executescript("""
        UPDATE clips SET tags='设计 blue' WHERE id=3;
        UPDATE clips SET tags='blueprint' WHERE id=2;
        UPDATE clips SET tags='blue red' WHERE id=1;
        """)
    time.sleep(1.4)
    for width, x, y in [(1920, 68, 253), (1200, 730, 109)]:
        w = windows[width]
        focus(w)
        key("Down")
        key("Control_L", "c")
        expect("two")
        click(w, x, y)
        expect("two")
        key("Down")
        key("Control_L", "c")
        expect("one")
        key("l")
        time.sleep(0.4)
        key("Up")
        key("Control_L", "c")
        expect("two")
        key("Escape")
        time.sleep(0.45)
        key("Control_L", "c")
        expect("one")
        key("Escape")
        time.sleep(0.45)
        key("Control_L", "c")
        expect("three")
        key("Down")
        key("Control_L", "c")
        expect("two")
        click(w, x - 34, y)
        expect("two")
        key("End")
        key("Control_L", "c")
        expect("three")
        key("Escape")
        time.sleep(0.4)
        if width == 1200:
            click(w, 28, 61)
            click(w, x, y)
            key("f")
            time.sleep(0.7)
            with sqlite3.connect(path) as db:
                assert db.execute("SELECT id FROM clips WHERE favorite").fetchall() == [(3,)]
            print("Multi-select still picks the row when clicking a tag")
        print(f"{width}px: exact tag, Unicode, no copy and nested return OK")


if __name__ == "__main__":
    run(check)
