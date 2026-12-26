"""Refocusing search must not silently redirect Enter to the first result."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from fast_search import burst, expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}

    def change(sql):
        with sqlite3.connect(path) as db:
            db.execute(sql)
        time.sleep(1.5)

    for width in (1920, 1200):
        focus(windows[width])
        key("Home")
        key("Control_L", "c")
        expect(b"three")
        key("slash")
        burst("t", "e", "s", "t", "Down")
        time.sleep(0.6)
        key("Control_L", "f")
        key("Return")
        expect(b"two")

        # The same selected record moves down when another match arrives.
        key("Escape")
        key("End")
        key("slash")
        change("INSERT INTO clips(body,tags) VALUES('new head','test')")
        key("Return")
        expect(b"one")

        # A missing selection cannot fall back to the first remaining hit.
        change("UPDATE clips SET tags='' WHERE id=1")
        key("Return")
        expect(b"one")
        key("slash")
        key("Control_L", "a")
        burst("t", "Return")
        expect(b"new head")
        key("Escape")
        change("DELETE FROM clips WHERE body='new head'")
        change("UPDATE clips SET tags='test' WHERE id=1")
        print(f"{width}px: refocus, new arrival, missing selection and new query OK")


if __name__ == "__main__":
    run(check)
