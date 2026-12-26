"""Navigate straight from the single-line search input on batch.py's Xvfb."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from fast_search import burst, expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)",
                       [(f"row {i:02}",) for i in reversed(range(40))])
    time.sleep(1.5)

    def search(*keys):
        key("slash")
        key("Control_L", "a")
        burst(*keys)

    for width, page in [(1920, 6), (1200, 12)]:
        focus(windows[width])
        key("End")
        key("Control_L", "c")
        expect(b"one")
        search("r", "o", "w", "Down", "Return")
        expect(b"row 01")
        search("o", "w", "Next", "Down", "Return")
        expect(f"row {page + 1:02}".encode())
        search("r", "o", "w", "Up", "Return")
        expect(b"row 00")
        search("o", "w", "Prior", "Down", "Return")
        expect(b"row 01")
        # Let the query settle. Arrow keys don't change the clipboard.
        search("r", "w", "Left", "o", "Right")
        time.sleep(0.55)
        key("Down")
        key("Down")
        expect(b"row 01")
        key("Control_L", "c")
        expect(b"row 02")
        # Returning to an unchanged query continues from the selected row.
        key("slash")
        key("Up")
        key("Control_L", "c")
        expect(b"row 01")
        # Changing direction after an early submit cancels the pending copy.
        search("o", "w", "Return", "Down", "Down")
        expect(b"row 01")
        key("Control_L", "c")
        expect(b"row 02")
        search("z", "z", "Down", "Return")
        expect(b"row 02")
        print(f"{width}px: search arrows, paging, caret editing and no hits OK")


if __name__ == "__main__":
    run(check)
