"""Verify rapid editing and tagging in both windows on batch.py's private Xvfb."""
import sqlite3
import time

from batch import d, key, run
from edit import focus, replace
from fast_search import burst


def check(path):
    def rows():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT body,tags FROM clips ORDER BY id").fetchall()

    def search(phrase, *keys):
        key("slash")
        key("Control_L", "a")
        burst(*phrase, "Escape", *keys)
        time.sleep(0.65)

    def save(text):
        replace(text)
        key("Control_L", "s")
        time.sleep(0.4)

    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    expected = rows()
    for width, suffix in [(1200, "a"), (1920, "b")]:
        focus(windows[width])
        search("o", "Down", "e")
        save("one" + suffix)
        expected[0] = ("one" + suffix, expected[0][1])
        assert rows() == expected, rows()
        search("e", "End", "t")
        save("tag" + suffix)
        expected[0] = (expected[0][0], "tag" + suffix)
        assert rows() == expected, rows()
        search("tw", "space")
        key("t")
        save("blue" + suffix)
        expected[1] = ("two", "blue" + suffix)
        assert rows() == expected, rows()
        print(f"{width}px: rapid body edit, tag edit and preview tagging OK")


if __name__ == "__main__":
    run(check)
