"""Exercise reversible Shift navigation in filtered history on private Xvfb."""
import sqlite3
import time

from batch import d, key, run
from edit import focus
from fast_search import burst


def check(path):
    time.sleep(1.7)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)",
                       [(f"{prefix} {i:02}",) for i in reversed(range(40))
                        for prefix in ("row", "other")])
    time.sleep(1.45)
    focus(history)
    key("slash")
    burst("r", "o", "w", "Escape")
    time.sleep(0.7)

    def apply(expected):
        key("f")
        time.sleep(0.7)
        with sqlite3.connect(path) as db:
            found = {r[0] for r in db.execute("SELECT body FROM clips WHERE favorite=1")}
            assert found == {f"row {i:02}" for i in expected}, found
            db.execute("UPDATE clips SET favorite=0")
        time.sleep(1.4)

    key("Home")
    key("Shift_L", "End")
    key("Shift_L", "Up")
    apply(range(39))
    print("Shift+End and reversal exclude hidden rows")

    key("Home")
    key("Down")
    key("Down")
    key("Shift_L", "Next")
    key("Shift_L", "Home")
    key("Shift_L", "Right")
    apply([1, 2])
    print("Page extension reverses across the anchor")

    key("End")
    key("Shift_L", "Up")
    key("Home")
    key("Shift_L", "Down")
    key("Shift_L", "Down")
    key("Shift_L", "Up")
    apply([0, 1, 38, 39])
    print("Independent ranges survive contraction")


if __name__ == "__main__":
    run(check)
