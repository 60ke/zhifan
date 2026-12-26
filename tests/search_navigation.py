"""Keyboard bursts before SQLite responds, on batch.py's private Xvfb."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from fast_search import burst, expect


def check(path):
    time.sleep(1.7)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)",
                       [(f"row {i:02}",) for i in reversed(range(40))])
    time.sleep(1.45)

    for width, page in [(1200, 12), (1920, 6)]:
        window = windows[width]
        focus(window)

        def search(phrase, *moves):
            key("slash")
            key("Control_L", "a")
            burst(*phrase, "Escape", *moves)

        search("row", "Right", "Down", "Return")
        expect(b"row 02")
        search("ow", "End", "Down", "Left", "Return")
        expect(b"row 38")
        search("row", "Next", "Down", "Return")
        expect(f"row {page + 1:02}".encode())
        search("ow", "Next", "Prior", "Up", "Right", "Return")
        expect(b"row 01")
        search("row", "Down", "Down", "space")
        time.sleep(0.65)
        expect(b"row 01")
        key("Control_L", "Shift_L", "c")
        expect(b"row 02")
        key("Escape")
        search("ow", "Down", "Return", "Down", "Down")
        expect(b"row 02")
        key("Return")
        expect(b"row 03")
        search("row", "Down", "l")
        time.sleep(0.65)
        key("Return")
        expect(b"row 01")
        key("Escape")
        time.sleep(0.4)
        key("Down")
        key("Return")
        expect(b"row 02")
        print(f"{width}px: rapid arrows, paging, preview, cancellation and location OK")


if __name__ == "__main__":
    run(check)
