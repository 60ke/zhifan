"""Open history from a rapid search or dock preview on batch.py's private Xvfb."""
import sqlite3
import time
from pathlib import Path

from batch import click, d, key, run
from edit import focus
from fast_search import burst
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    dock, history = windows[1920], windows[1200]
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)",
                       [(f"row {i}",) for i in reversed(range(20))])
        db.execute("INSERT INTO images(id,png) SELECT id,? FROM clips WHERE body='row 4'",
                   ((Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes(),))
    time.sleep(1.5)
    focus(dock)
    key("End")
    key("Control_L", "c")
    expect("one")
    key("slash")
    burst("r", "o", "w", "Escape", "Down", "Right")
    key("Control_L", "h")
    time.sleep(0.55)
    focus(history)
    expect("one")
    key("Control_L", "c")
    expect("row 2")
    print("Queued search moves reach history without copying")
    focus(dock)
    key("space")
    key("Alt_L", "Right")
    key("Control_L", "h")
    focus(history)
    expect("row 2")
    key("Control_L", "c")
    expect("row 3")
    print("Text preview opens the current row in history")
    focus(dock)
    key("Alt_L", "Right")
    time.sleep(0.65)
    click(dock, 432, 22)  # All history in the image preview
    focus(history)
    expect("row 3")
    key("Down")
    key("Control_L", "c")
    expect("row 5")
    key("End")
    key("Control_L", "c")
    expect("row 19")
    print("Image preview opens the matching row and retains the search")
    focus(dock)
    key("Escape")
    key("slash")
    key("Control_L", "a")
    burst("z", "z", "Escape", "Down")
    key("Control_L", "h")
    time.sleep(0.55)
    focus(history)
    key("Home")
    key("Control_L", "c")
    expect("row 19")
    print("Empty results clear stale history rows without copying")
    focus(dock)
    key("slash")
    key("Control_L", "a")
    burst("r", "o", "w", "Escape", "Next", "Down", "Return")
    key("Control_L", "h")
    time.sleep(0.55)
    focus(history)
    expect("row 19")
    key("Control_L", "c")
    expect("row 7")
    print("Dock page size is preserved and pending Enter is canceled")


if __name__ == "__main__":
    run(check)
