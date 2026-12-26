"""Keyboard bursts before SQLite responds, on batch.py's private Xvfb."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from fast_search import burst, expect
from wheel import clipboard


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

        search("row", "Down", "Down")
        key("Control_L", "c")
        expect(b"row 02")
        search("ow")
        key("Alt_L", "4")
        expect(b"row 03")
        search("row", "End")
        key("Alt_L", "1")
        time.sleep(.6)
        first_visible = clipboard()
        assert first_visible.startswith("row ") and 20 < int(first_visible[4:]) < 39, first_visible
        key("Alt_L", "1")
        expect(first_visible.encode())
        search("39")
        key("Alt_L", "2")
        expect(first_visible.encode())  # no second visible row
        print(f"{width}px: pending Ctrl+C and Alt slots match settled viewport")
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
        # Return to a non-first hit and navigate before the query settles.
        burst("l", "Down", "Return")
        expect(b"row 03")
        burst("Escape", "Up", "Return")
        expect(b"row 01")
        burst("l", "Down", "space")
        time.sleep(0.65)
        key("Control_L", "Shift_L", "c")
        expect(b"row 02")
        key("Escape")
        burst("Escape", "Return")
        expect(b"row 01")
        key("l")
        time.sleep(0.45)
        with sqlite3.connect(path) as db:
            db.execute("UPDATE clips SET body='missing' WHERE body='row 01'")
        time.sleep(1.5)
        burst("Escape", "Down", "Return")
        expect(b"row 01")  # no action may land on a different matching row
        with sqlite3.connect(path) as db:
            db.execute("UPDATE clips SET body='row 01' WHERE body='missing'")
        time.sleep(1.5)
        print(f"{width}px: missing return target cancels queued actions")
        print(f"{width}px: immediate navigation from located and restored rows OK")
        print(f"{width}px: rapid arrows, paging, preview, cancellation and location OK")


if __name__ == "__main__":
    run(check)
