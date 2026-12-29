"""Jump within a filtered month without copying, on isolated 1920x1080 Xvfb."""
import sqlite3
import time

from batch import X, click, d, key, run
from reader import expect


def check(path):
    time.sleep(1.5)
    dock = next(w for w in d.screen().root.query_tree().children
                if w.get_geometry().width == 1920)
    dock.configure(stack_mode=X.Above)
    dock.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body,created) VALUES(?,unixepoch(?,'utc'))", [
            ("needle first", "2024-03-01 08:00:00"),
            ("other", "2024-02-29 17:00:00"),
            ("needle newer", "2024-02-29 13:00:00"),
            ("needle older", "2024-02-29 09:00:00"),
            ("needle monday", "2024-02-26 12:00:00"),
        ])
    time.sleep(1.4)
    key("slash")
    for c in "needle":
        key(c)
    key("Escape")
    time.sleep(.6)
    key("Control_L", "c")
    expect("needle first")
    click(dock, 510, 24)
    key("Left")
    key("Return")
    expect("needle first")
    key("Control_L", "c")
    expect("needle newer")
    click(dock, 510, 24)
    # Monday 26 and Wednesday 28 are in the fifth row. Empty days stay inert.
    click(dock, 477, 174)
    click(dock, 409, 174)
    expect("needle newer")
    key("Control_L", "c")
    expect("needle monday")
    click(dock, 510, 24)
    key("Page_Up")
    key("Escape")
    key("Control_L", "c")
    expect("needle monday")
    print("Filtered leap day, empty date, mouse jump and cancellation preserved clipboard")


if __name__ == "__main__":
    run(check)
